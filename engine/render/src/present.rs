//! Presenting (`DECISIONS.md`, "Window surface"): the surface settings a host picks, and the
//! [`Presenter`], which clears a surface to the bar color and draws a rendered target into the
//! viewport's rectangle with linear filtering (upscaling a render-scaled target). With HDR
//! output (`DECISIONS.md`, "3b-P step 6 plan") it encodes the target's linear light, 1.0 =
//! paper white, as scRGB or HDR10 ([`crate::hdr`]).

use crate::color::Color;
use crate::gpu::{Gpu, Target};
use crate::hdr::{BT709_TO_BT2020, Levels, Output, encode_hdr10, encode_scrgb};
use engine_platform::viewport::Rect;

/// An sRGB format if the surface offers one (BGRA first, as most surfaces prefer it), else
/// its first format; then the presenter encodes sRGB itself.
pub fn surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat::{Bgra8UnormSrgb, Rgba8UnormSrgb};
    [Bgra8UnormSrgb, Rgba8UnormSrgb]
        .into_iter()
        .find(|f| formats.contains(f))
        .or_else(|| formats.iter().copied().find(|f| f.is_srgb()))
        .or_else(|| formats.first().copied())
}

/// Fifo (always available) with vsync; otherwise wgpu picks a mode without it.
pub fn present_mode(vsync: bool) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::Fifo
    } else {
        wgpu::PresentMode::AutoNoVsync
    }
}

/// Opaque if the surface offers it, else its first mode.
pub fn alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        wgpu::CompositeAlphaMode::Opaque
    } else {
        modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }
}

/// A triangle over the viewport rectangle samples the target. An sRGB surface encodes on
/// store; otherwise `fs_encode` applies the sRGB curve itself (IEC 61966-2-1).
const PRESENT_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32) -> Out {
    let p = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    var out: Out;
    out.position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2(p.x, 1.0 - p.y);
    return out;
}

@fragment fn fs_linear(in: Out) -> @location(0) vec4<f32> {
    return vec4(textureSample(source, source_sampler, in.uv).rgb, 1.0);
}

@fragment fn fs_encode(in: Out) -> @location(0) vec4<f32> {
    let c = textureSample(source, source_sampler, in.uv).rgb;
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return vec4(select(high, low, c <= vec3(0.0031308)), 1.0);
}
"#;

/// The HDR encoders: scRGB scales by paper white over its unit; HDR10 turns BT.709 into
/// BT.2020 (Rec. ITU-R BT.2087-0), scales to nits, applies BT.2100's PQ and dithers by the
/// triangular dither (`crate::finish::dither_offset`) in 10-bit codes. `{scale}`, `{matrix}`, `{paper}` and the PQ
/// constants are filled in per presenter.
const HDR_SHADER: &str = r#"
@fragment fn fs_scrgb(in: Out) -> @location(0) vec4<f32> {
    return vec4(textureSample(source, source_sampler, in.uv).rgb * {scale}, 1.0);
}

fn pq_encode(nits: vec3<f32>) -> vec3<f32> {
    let y = pow(clamp(nits / 10000.0, vec3(0.0), vec3(1.0)), vec3({m1}));
    return pow(({c1} + {c2} * y) / (1.0 + {c3} * y), vec3({m2}));
}

fn ign(p: vec2<f32>) -> f32 {
    let inner = 0.06711056 * floor(p.x) + 0.00583715 * floor(p.y);
    return fract(52.9829189 * fract(inner));
}

// The triangular dither (`crate::finish::dither_offset`): levels of offset for `v` from `u`.
fn dither(u: f32, v: vec3<f32>, levels: f32) -> vec3<f32> {
    let tri = select(1.0 - sqrt(2.0 - 2.0 * u), sqrt(2.0 * u) - 1.0, u < 0.5);
    let half = 0.5 / levels;
    let low = clamp(v / half, vec3(0.0), vec3(1.0));
    let high = 1.0 - clamp((v - (1.0 - half)) / half, vec3(0.0), vec3(1.0));
    return mix(vec3(u - 0.5), vec3(tri), min(low, high));
}

@fragment fn fs_hdr10(in: Out) -> @location(0) vec4<f32> {
    let c = textureSample(source, source_sampler, in.uv).rgb;
    let wide = max({matrix} * c, vec3(0.0));
    let p = pq_encode(wide * {paper});
    let n = dither(ign(in.position.xy), p, 1023.0) / 1023.0;
    return vec4(clamp(p + n, vec3(0.0), vec3(1.0)), 1.0);
}
"#;

/// How a presenter encodes what it draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Encoding {
    /// sRGB, by the surface's format or by `fs_encode`.
    Sdr,
    /// HDR output at these levels.
    Hdr(Output, Levels),
}

pub struct Presenter {
    format: wgpu::TextureFormat,
    encoding: Encoding,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Presenter {
    /// A presenter for surfaces (or stand-in textures) of `format`.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let entry = if format.is_srgb() {
            "fs_linear"
        } else {
            "fs_encode"
        };
        Presenter::build(gpu, format, PRESENT_SHADER.into(), entry, Encoding::Sdr)
    }

    /// A presenter for an HDR `output`'s surfaces at `levels`; an error for SDR.
    pub fn hdr(gpu: &Gpu, output: Output, levels: &Levels) -> Result<Self, String> {
        let (format, _) = output.surface().ok_or("SDR output has no HDR presenter")?;
        let f = |v: f64| format!("{:?}", v as f32);
        // WGSL's mat3x3 takes columns.
        let m = BT709_TO_BT2020;
        let columns: Vec<String> = (0..3)
            .map(|c| format!("vec3({}, {}, {})", f(m[0][c]), f(m[1][c]), f(m[2][c])))
            .collect();
        let hdr = HDR_SHADER
            .replace("{scale}", &f(levels.paper_white_nits / levels.unit_nits))
            .replace("{matrix}", &format!("mat3x3<f32>({})", columns.join(", ")))
            .replace("{paper}", &f(levels.paper_white_nits))
            .replace("{m1}", &f(crate::hdr::PQ_M1))
            .replace("{m2}", &f(crate::hdr::PQ_M2))
            .replace("{c1}", &f(crate::hdr::PQ_C1))
            .replace("{c2}", &f(crate::hdr::PQ_C2))
            .replace("{c3}", &f(crate::hdr::PQ_C3));
        let entry = match output {
            Output::Hdr10 => "fs_hdr10",
            _ => "fs_scrgb",
        };
        let source = format!("{PRESENT_SHADER}{hdr}");
        let encoding = Encoding::Hdr(output, *levels);
        Ok(Presenter::build(gpu, format, source, entry, encoding))
    }

    fn build(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        source: String,
        entry: &str,
        encoding: Encoding,
    ) -> Self {
        let device = &gpu.device;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("present"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("present"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("present"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("present"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("present"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Presenter {
            format,
            encoding,
            pipeline,
            layout,
            sampler,
        }
    }

    /// [`Presenter::present_to`] a stand-in target (tests use these in place of a surface).
    pub fn present(&self, gpu: &Gpu, source: &Target, dest: &Target, rect: Rect, bars: Color) {
        self.present_to(gpu, source, &dest.view, rect, bars);
    }

    /// Clears `dest` to `bars` (linear, premultiplied) and draws `source` stretched over
    /// `rect` (device pixels), filtered linearly.
    pub fn present_to(
        &self,
        gpu: &Gpu,
        source: &Target,
        dest: &wgpu::TextureView,
        rect: Rect,
        bars: Color,
    ) {
        let linear = [bars.r, bars.g, bars.b].map(f64::from);
        let clear = match self.encoding {
            Encoding::Hdr(Output::Hdr10, levels) => {
                let [r, g, b] = encode_hdr10(linear, &levels);
                [r, g, b, 1.0]
            }
            Encoding::Hdr(_, levels) => {
                let [r, g, b] = encode_scrgb(linear, &levels);
                [r, g, b, 1.0]
            }
            Encoding::Sdr if self.format.is_srgb() => {
                [bars.r, bars.g, bars.b, bars.a].map(|c| c as f64)
            }
            Encoding::Sdr => bars.to_srgb8_premultiplied().map(|c| c as f64 / 255.0),
        };
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("present"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&source.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dest,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0],
                            g: clear[1],
                            b: clear[2],
                            a: clear[3],
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if rect.width > 0 && rect.height > 0 {
                pass.set_viewport(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                    0.0,
                    1.0,
                );
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
