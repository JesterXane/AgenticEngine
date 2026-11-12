//! Ground option B1 (M5-Q7): a projective ground draw, this crate's own pipeline (the engine has
//! none). One full-screen pass under the engine's image: each pixel's ray from the eye (the same
//! pinhole and y-shear as `View::ray`) meets the ground plane y = 0, and the hit's floor position
//! samples a large-scale ground map (a trail, a puddle, needle litter under the trees) and a
//! tiling detail texture, mipmapped and anisotropically filtered. The light is either a stand-in
//! for a 3b point light (with option A, whose per-plane GI has no ground to light) or the floor
//! plan's GI map read per pixel (option B). Depth fog by view depth, as the billboards' depth fog.
//! The engine's image (premultiplied, cleared transparent) goes over it.

use crate::art::{Canvas, noise, smooth_noise};
use crate::hunt::{
    AMBIENT, FIRE_AT, FIRE_CORE, FIRE_LIGHT, FIRE_RADIUS, FOG, FOG_AMOUNTS, FOG_DEPTHS, Kind, Thing,
};
use engine_render::first_person::Eye;
use engine_render::gpu::{Gpu, TARGET_FORMAT, Target};
use engine_render::scene::View;
use engine_render::wgpu;

/// The ground map covers floor x -512 to 512 and depth -112 to 912, 2 units a texel.
pub const MAP: (f64, f64, f64, u32) = (-512.0, -112.0, 2.0, 512);
/// The detail texture repeats every 32 units, 8 texels a unit.
pub const DETAIL: (f64, u32) = (32.0, 256);

const SHADER: &str = r#"
struct U {
    eye: vec4f,     // center x, center y (minus the height), eye depth, focal
    look: vec4f,    // sin yaw, cos yaw, tan pitch, light mode (0: 3b stand-in, 1: GI map)
    vp: vec4f,      // viewport w, h; target w, h
    fog: vec4f,     // rgb
    fogd: vec4f,    // depth 0, depth 1, amount 0, amount 1
    ambient: vec4f, // rgb
    fire: vec4f,    // x, depth, radius, core
    firec: vec4f,   // rgb
    map: vec4f,     // x0, depth0, units a texel, texels
    gi: vec4f,      // origin x, origin depth, texel, unused
    gisize: vec4f,  // size x, y
    detail: vec4f,  // repeat in units
}
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var engine_img: texture_2d<f32>;
@group(0) @binding(7) var white_img: texture_2d<f32>;
@group(0) @binding(2) var map_t: texture_2d<f32>;
@group(0) @binding(3) var detail_t: texture_2d<f32>;
@group(0) @binding(4) var light_t: texture_2d<f32>;
@group(0) @binding(5) var clamp_s: sampler;
@group(0) @binding(6) var wrap_s: sampler;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let eng = textureLoad(engine_img, vec2i(pos.xy), 0);
    // The engine's output is opaque; its coverage comes from the same frame cleared white.
    let wht = textureLoad(white_img, vec2i(pos.xy), 0);
    let d = wht.rgb - eng.rgb;
    let cover = clamp(1.0 - max(d.r, max(d.g, d.b)), 0.0, 1.0);
    let lp = pos.xy * u.vp.xy / u.vp.zw;
    let f = u.eye.w;
    let across = (lp.x - u.vp.x * 0.5) / f;
    let down_raw = (lp.y - u.vp.y * 0.5 - f * u.look.z) / f;
    let below = down_raw > 0.0;
    let down = max(down_raw, 1e-4);
    let h = 0.0 - u.eye.y;
    let t = min(h / down, 40000.0);
    let s = u.look.x;
    let c = u.look.y;
    let wx = u.eye.x + (across * c + s) * t;
    let wd = u.eye.z + (c - across * s) * t;
    let muv = (vec2f(wx, wd) - u.map.xy) / (u.map.z * u.map.w);
    let duv = vec2f(wx, wd) / u.detail.x;
    let albedo = textureSample(map_t, clamp_s, muv).rgb * textureSample(detail_t, wrap_s, duv).rgb * 2.0;
    var light = u.ambient.rgb;
    if (u.look.w > 0.5) {
        let guv = (vec2f(wx, wd) - u.gi.xy) / (u.gi.z * u.gisize.xy);
        let g = textureSampleLevel(light_t, clamp_s, guv, 0.0);
        light = g.rgb + u.ambient.rgb * (1.0 - g.a);
    } else {
        let d2 = (wx - u.fire.x) * (wx - u.fire.x) + (wd - u.fire.y) * (wd - u.fire.y) + 16.0;
        let q = d2 / (u.fire.z * u.fire.z);
        let window = clamp(1.0 - q * q, 0.0, 1.0);
        light += u.firec.rgb / (1.0 + d2 / (u.fire.w * u.fire.w)) * window * window;
    }
    let k = clamp((t - u.fogd.x) / (u.fogd.y - u.fogd.x), 0.0, 1.0);
    let amount = mix(u.fogd.z, u.fogd.w, k);
    let ground = mix(albedo * light, u.fog.rgb, amount);
    let under = select(vec3f(0.0), ground, below);
    return vec4f(eng.rgb + under * (1.0 - cover), 1.0);
}
"#;

/// The B1 pass's resources.
pub struct GroundPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    map: wgpu::TextureView,
    detail: wgpu::TextureView,
    light: wgpu::TextureView,
    clamp: wgpu::Sampler,
    wrap: wgpu::Sampler,
    gi: [f32; 8],
    lit_by_gi: bool,
}

/// RGBA8 sRGB mip chain by 2×2 box filtering (in sRGB, which is close enough for a prototype).
fn mips(size: u32, base: Vec<u8>) -> Vec<Vec<u8>> {
    let mut out = vec![base];
    let mut s = size;
    while s > 1 {
        let prev = out.last().unwrap();
        let n = s / 2;
        let mut next = vec![0u8; (n * n * 4) as usize];
        for y in 0..n {
            for x in 0..n {
                for c in 0..4 {
                    let at = |xx: u32, yy: u32| prev[((yy * s + xx) * 4 + c) as usize] as u32;
                    let sum = at(2 * x, 2 * y)
                        + at(2 * x + 1, 2 * y)
                        + at(2 * x, 2 * y + 1)
                        + at(2 * x + 1, 2 * y + 1);
                    next[((y * n + x) * 4 + c) as usize] = ((sum + 2) / 4) as u8;
                }
            }
        }
        out.push(next);
        s = n;
    }
    out
}

fn upload(gpu: &Gpu, label: &str, size: u32, levels: &[Vec<u8>]) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in levels.iter().enumerate() {
        let s = (size >> level).max(1);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(s * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: s,
                height: s,
                depth_or_array_layers: 1,
            },
        );
    }
    texture.create_view(&Default::default())
}

/// The trail's centre line: x at a floor depth.
pub fn trail_x(depth: f64) -> f64 {
    18.0 * engine_core::math::sin(depth / 140.0) + 0.04 * depth
}

/// The ground map: forest floor (leaf litter, dry grass, moss), the trail, a puddle, and darker
/// needle litter under each tree.
pub fn ground_map(things: &[Thing]) -> Canvas {
    let (x0, d0, unit, n) = MAP;
    let mut c = Canvas::new(n, n);
    let litter = [96.0 / 255.0, 74.0 / 255.0, 48.0 / 255.0];
    let grass = [128.0 / 255.0, 116.0 / 255.0, 70.0 / 255.0];
    let moss = [72.0 / 255.0, 82.0 / 255.0, 50.0 / 255.0];
    let world = move |x: f32, y: f32| (x0 + x as f64 * unit, d0 + y as f64 * unit);
    c.paint(
        |_, _| 1.0,
        |x, y| {
            let a = 0.55 * smooth_noise(x, y, 24.0, 101)
                + 0.3 * smooth_noise(x, y, 7.0, 107)
                + 0.15 * smooth_noise(x, y, 3.0, 108);
            let b = 0.6 * smooth_noise(x, y, 13.0, 102) + 0.4 * smooth_noise(x, y, 5.0, 109);
            let mix3 = |p: [f32; 3], q: [f32; 3], t: f32| {
                [
                    p[0] + (q[0] - p[0]) * t,
                    p[1] + (q[1] - p[1]) * t,
                    p[2] + (q[2] - p[2]) * t,
                ]
            };
            let base = mix3(litter, grass, (a * 1.6 - 0.4).clamp(0.0, 1.0));
            mix3(base, moss, ((b - 0.62) * 3.0).clamp(0.0, 1.0))
        },
    );
    // Needle and leaf litter under each tree.
    for t in things
        .iter()
        .filter(|t| matches!(t.kind, Kind::Pine | Kind::Oak))
    {
        let r = (t.size.0 * 0.45 / unit) as f32;
        let (cx, cy) = (((t.x - x0) / unit) as f32, ((t.depth - d0) / unit) as f32);
        let col = if t.kind == Kind::Pine {
            [70.0 / 255.0, 50.0 / 255.0, 34.0 / 255.0]
        } else {
            [118.0 / 255.0, 68.0 / 255.0, 32.0 / 255.0]
        };
        c.paint(
            |x, y| {
                let d = ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt() / r;
                (1.0 - d).clamp(0.0, 1.0) * 0.7 * (0.6 + 0.4 * smooth_noise(x, y, 2.0, 103))
            },
            |_, _| col,
        );
    }
    // The trail: packed earth, 12 units wide, worn edges.
    c.paint(
        |x, y| {
            let (wx, wd) = world(x, y);
            if wd < -100.0 {
                return 0.0;
            }
            let off = (wx - trail_x(wd)).abs() as f32;
            let ragged = 11.0 + 3.0 * smooth_noise(x, y, 5.0, 104);
            ((ragged - off) / 3.0).clamp(0.0, 1.0) * 0.85
        },
        |x, y| {
            let k = 0.9 + 0.2 * noise(x, y, 105);
            [0.66 * k, 0.58 * k, 0.44 * k]
        },
    );
    // A puddle beside the trail.
    let (px, py) = (((-30.0 - x0) / unit) as f32, ((230.0 - d0) / unit) as f32);
    c.paint(
        |x, y| {
            let dx = (x - px) / 12.0;
            let dy = (y - py) / 7.0;
            let d = (dx * dx + dy * dy).sqrt() - 1.0 + 0.15 * smooth_noise(x, y, 2.0, 106);
            (-d * 4.0).clamp(0.0, 1.0)
        },
        |_, _| [0.26, 0.28, 0.34],
    );
    c
}

/// The detail texture: leaf speckle and grass streaks around a mean of one half, so the map's
/// colour times two times this keeps the map's mean.
pub fn detail() -> Canvas {
    let n = DETAIL.1;
    let mut c = Canvas::new(n, n);
    let wrap = |v: f32| v.rem_euclid(n as f32);
    c.paint(
        |_, _| 1.0,
        |x, y| {
            let k = 0.42 + 0.16 * smooth_noise(x, y, 6.0, 201) + 0.08 * noise(x, y, 202);
            [k, k, k]
        },
    );
    // Leaves: small ellipses, tiled so the texture repeats seamlessly.
    for i in 0..700u32 {
        let cx = noise(i as f32, 0.0, 210) * n as f32;
        let cy = noise(i as f32, 1.0, 211) * n as f32;
        let r = 1.2 + 2.0 * noise(i as f32, 2.0, 212);
        let tone = noise(i as f32, 3.0, 213);
        let col = [0.55 + 0.25 * tone, 0.40 + 0.12 * tone, 0.28];
        c.paint(
            |x, y| {
                let dx = wrap(x - cx + n as f32 / 2.0) - n as f32 / 2.0;
                let dy = wrap(y - cy + n as f32 / 2.0) - n as f32 / 2.0;
                let d = ((dx / r) * (dx / r) + (dy / (r * 0.6)) * (dy / (r * 0.6))).sqrt();
                (1.2 - d).clamp(0.0, 1.0)
            },
            |_, _| col,
        );
    }
    c
}

fn canvas_bytes(c: &Canvas) -> Vec<u8> {
    c.image().rgba().to_vec()
}

/// Half-float bits of `v` (round to nearest, flushing subnormals; enough for light values).
fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mant = bits & 0x7f_ffff;
    if exp <= 0 {
        sign
    } else if exp >= 31 {
        sign | 0x7c00
    } else {
        let m = (mant + 0x1000) >> 13;
        if m == 0x400 {
            sign | (((exp + 1) as u16) << 10)
        } else {
            sign | ((exp as u16) << 10) | m as u16
        }
    }
}

fn light_texture(gpu: &Gpu, size: (u32, u32), texels: &[[f32; 4]]) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("floor GI light"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut bytes = Vec::with_capacity(texels.len() * 8);
    for t in texels {
        for v in t {
            bytes.extend(half(*v).to_le_bytes());
        }
    }
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 8),
            rows_per_image: None,
        },
        texture.size(),
    );
    texture.create_view(&Default::default())
}

impl GroundPass {
    pub fn new(gpu: &Gpu, things: &[Thing]) -> GroundPass {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("projective ground"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex = |binding: u32, filterable: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("projective ground"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex(1, false),
                tex(7, false),
                tex(2, true),
                tex(3, true),
                tex(4, true),
                samp(5),
                samp(6),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("projective ground"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TARGET_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("projective ground"),
            size: 12 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let map = upload(
            gpu,
            "ground map",
            MAP.3,
            &mips(MAP.3, canvas_bytes(&ground_map(things))),
        );
        let detail = upload(
            gpu,
            "ground detail",
            DETAIL.1,
            &mips(DETAIL.1, canvas_bytes(&detail())),
        );
        let sampler = |mode: wgpu::AddressMode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: None,
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 16,
                ..Default::default()
            })
        };
        GroundPass {
            pipeline,
            layout,
            uniforms,
            map,
            detail,
            light: light_texture(gpu, (1, 1), &[[0.0; 4]]),
            clamp: sampler(wgpu::AddressMode::ClampToEdge),
            wrap: sampler(wgpu::AddressMode::Repeat),
            gi: [0.0; 8],
            lit_by_gi: false,
        }
    }

    /// Lights the ground by the floor plan's GI (`origin` and `texel` in floor units) from now on.
    pub fn set_gi_light(
        &mut self,
        gpu: &Gpu,
        origin: (f64, f64),
        texel: f64,
        size: (u32, u32),
        texels: &[[f32; 4]],
    ) {
        self.light = light_texture(gpu, size, texels);
        self.gi = [
            origin.0 as f32,
            origin.1 as f32,
            texel as f32,
            0.0,
            size.0 as f32,
            size.1 as f32,
            0.0,
            0.0,
        ];
        self.lit_by_gi = true;
    }

    /// Lights the ground by the 3b point-light stand-in from now on.
    pub fn set_stand_in_light(&mut self) {
        self.lit_by_gi = false;
    }

    /// Writes the uniforms for `view` (an eye view) over a target of `size`.
    pub fn prepare(&self, gpu: &Gpu, view: &View, viewport: (f64, f64), size: (u32, u32)) {
        let eye: Eye = view.eye.expect("the ground needs an eye");
        let (s, c, tp) = (
            engine_core::math::sin(eye.yaw),
            engine_core::math::cos(eye.yaw),
            engine_core::math::tan(eye.pitch),
        );
        let u: [f32; 48] = [
            view.center.0 as f32,
            view.center.1 as f32,
            eye.depth as f32,
            eye.focal as f32,
            s as f32,
            c as f32,
            tp as f32,
            if self.lit_by_gi { 1.0 } else { 0.0 },
            viewport.0 as f32,
            viewport.1 as f32,
            size.0 as f32,
            size.1 as f32,
            FOG[0],
            FOG[1],
            FOG[2],
            0.0,
            FOG_DEPTHS.0 as f32,
            FOG_DEPTHS.1 as f32,
            FOG_AMOUNTS.0 as f32,
            FOG_AMOUNTS.1 as f32,
            AMBIENT[0],
            AMBIENT[1],
            AMBIENT[2],
            0.0,
            FIRE_AT.0 as f32,
            FIRE_AT.1 as f32,
            FIRE_RADIUS as f32,
            FIRE_CORE as f32,
            FIRE_LIGHT[0],
            FIRE_LIGHT[1],
            FIRE_LIGHT[2],
            0.0,
            MAP.0 as f32,
            MAP.1 as f32,
            MAP.2 as f32,
            MAP.3 as f32,
            self.gi[0],
            self.gi[1],
            self.gi[2],
            0.0,
            self.gi[4],
            self.gi[5],
            0.0,
            0.0,
            DETAIL.0 as f32,
            0.0,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = u.iter().flat_map(|v| v.to_le_bytes()).collect();
        gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
    }

    pub fn bind(&self, gpu: &Gpu, engine_image: &Target, white_image: &Target) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("projective ground"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&engine_image.view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&white_image.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.map),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.detail),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.light),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&self.wrap),
                },
            ],
        })
    }

    /// Encodes the pass: the ground under `engine_image`, into `out`.
    pub fn encode(&self, gpu: &Gpu, bind: &wgpu::BindGroup, out: &Target) -> wgpu::CommandBuffer {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("projective ground"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &out.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.finish()
    }
}
