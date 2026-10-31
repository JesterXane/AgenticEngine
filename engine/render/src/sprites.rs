//! Sprites on the GPU (`DECISIONS.md`, "Sprites and atlases"): atlas pages with mipmaps, and
//! an instanced batcher.
//!
//! [`batch`] turns a [`Frame`] into instances in draw order (the world pass, then the screen
//! pass), one instanced draw per run of consecutive sprites on the same atlas page. Each
//! instance is a 2×3 affine from the unit quad to logical viewport pixels (computed in f64,
//! stored as f32), the quad's UV rectangle on its page, and a linear premultiplied tint.
//! [`SpriteRenderer`] uploads atlases, builds their mip levels with a 2×2 box filter on the
//! GPU, and draws batches with premultiplied "over" blending.

use crate::atlas::{AtlasBuilder, MAX_PAGE};
use crate::gpu::{Gpu, TARGET_FORMAT, Target};
use crate::scene::{Frame, TextureId, Visual};
use crate::transform::Affine;
use std::collections::HashMap;
use std::ops::Range;

/// The size of one instance in the vertex buffer (WebGL2 allows strides up to 255).
pub const INSTANCE_BYTES: u64 = 56;

/// One sprite as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    /// `[a, b, c, d, e, f]`: the unit quad's corner (x, y) lands on
    /// (a x + c y + e, b x + d y + f) in logical viewport pixels.
    pub affine: [f32; 6],
    /// The page UVs of the quad's top-left and bottom-right corners.
    pub uv: [f32; 4],
    /// Linear, premultiplied.
    pub tint: [f32; 4],
}

impl Instance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    fn write(&self, bytes: &mut Vec<u8>) {
        for v in self.affine.iter().chain(&self.uv).chain(&self.tint) {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// Where a texture lives: its page, its top-left texel there, and the page's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub page: u32,
    pub origin: (f64, f64),
    pub page_size: (f64, f64),
}

/// One instanced draw: a run of instances on one page.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub page: u32,
    pub instances: Range<u32>,
}

/// What a frame drew. `skipped` counts items not drawn: meshes (until shapes, Phase 3a step
/// 4) and sprites whose texture isn't loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub draws: u32,
    pub instances: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batches {
    pub instances: Vec<Instance>,
    pub draws: Vec<Draw>,
    pub stats: Stats,
}

/// Batches `frame`'s sprites, looking up each texture with `region`.
pub fn batch(frame: &Frame, region: impl Fn(TextureId) -> Option<Region>) -> Batches {
    let mut out = Batches::default();
    for pass in [&frame.world, &frame.screen] {
        for item in &pass.items {
            let sprite = match item.visual {
                Visual::Sprite(sprite) => sprite,
                Visual::Group => continue,
                Visual::Mesh { .. } => {
                    out.stats.skipped += 1;
                    continue;
                }
            };
            let Some(r) = region(sprite.texture) else {
                out.stats.skipped += 1;
                continue;
            };
            let (w, h) = sprite.size;
            let quad = Affine {
                m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
            };
            let m = pass.view.then_local(item.transform).then_local(quad).m;
            let src = sprite.source;
            let u = |x: f64| ((r.origin.0 + x) / r.page_size.0) as f32;
            let v = |y: f64| ((r.origin.1 + y) / r.page_size.1) as f32;
            let tint = sprite.tint;
            let n = out.instances.len() as u32;
            out.instances.push(Instance {
                affine: m.map(|x| x as f32),
                uv: [
                    u(src.x),
                    v(src.y),
                    u(src.x + src.width),
                    v(src.y + src.height),
                ],
                tint: [tint.r, tint.g, tint.b, tint.a],
            });
            match out.draws.last_mut() {
                Some(d) if d.page == r.page => d.instances.end = n + 1,
                _ => out.draws.push(Draw {
                    page: r.page,
                    instances: n..n + 1,
                }),
            }
        }
    }
    out.stats.draws = out.draws.len() as u32;
    out.stats.instances = out.instances.len() as u32;
    out
}

const SPRITE_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, unused: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) tint: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    // A triangle strip over the unit quad's corners: (0, 0), (1, 0), (0, 1), (1, 1).
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = mix(i.uv.xy, i.uv.zw, corner);
    out.tint = i.tint;
    return out;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureSample(page, page_sampler, in.uv) * in.tint;
}
"#;

/// Each texel of a mip level is the average of the 2×2 texels above it, in linear light
/// (the sRGB format decodes on load and encodes on store) and premultiplied.
const MIP_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) v: u32) -> @builtin(position) vec4<f32> {
    // One triangle covering the target.
    let p = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(p.xy) * 2;
    let sum = textureLoad(source, c, 0) + textureLoad(source, c + vec2(1, 0), 0)
        + textureLoad(source, c + vec2(0, 1), 0) + textureLoad(source, c + vec2(1, 1), 0);
    return sum * 0.25;
}
"#;

/// A loaded atlas, for [`SpriteRenderer::unload_atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasHandle(usize);

struct Page {
    bind_group: wgpu::BindGroup,
}

struct LoadedAtlas {
    pages: Vec<u32>,
    ids: Vec<TextureId>,
}

pub struct SpriteRenderer {
    pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    page_layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    instances: Option<wgpu::Buffer>,
    pages: Vec<Option<Page>>,
    atlases: Vec<Option<LoadedAtlas>>,
    regions: HashMap<TextureId, Region>,
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn create_pipeline(
    gpu: &Gpu,
    label: &str,
    source: &str,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    buffers: &[Option<wgpu::VertexBufferLayout>],
    topology: wgpu::PrimitiveTopology,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: TARGET_FORMAT,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl SpriteRenderer {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let page_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas page"),
            entries: &[
                texture_entry(0, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mip source"),
            entries: &[texture_entry(0, false)],
        });
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4
        ];
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: INSTANCE_BYTES,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        };
        let pipeline = create_pipeline(
            gpu,
            "sprites",
            SPRITE_SHADER,
            &[Some(&globals_layout), Some(&page_layout)],
            &[Some(instance_layout)],
            wgpu::PrimitiveTopology::TriangleStrip,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let mip_pipeline = create_pipeline(
            gpu,
            "mip levels",
            MIP_SHADER,
            &[Some(&mip_layout)],
            &[],
            wgpu::PrimitiveTopology::TriangleList,
            None,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        SpriteRenderer {
            pipeline,
            mip_pipeline,
            page_layout,
            mip_layout,
            sampler,
            globals,
            globals_group,
            instances: None,
            pages: Vec::new(),
            atlases: Vec::new(),
            regions: HashMap::new(),
        }
    }

    /// The largest page this device takes: [`MAX_PAGE`], or less if the device's textures are
    /// smaller.
    pub fn page_limit(gpu: &Gpu) -> u32 {
        MAX_PAGE.min(gpu.device.limits().max_texture_dimension_2d)
    }

    /// Packs and uploads `builder`'s images, with pages capped at [`Self::page_limit`].
    /// Fails if an id is already loaded from another atlas.
    pub fn load_atlas(&mut self, gpu: &Gpu, builder: &AtlasBuilder) -> Result<AtlasHandle, String> {
        let layout = builder.layout_within(Self::page_limit(gpu))?;
        for place in &layout.places {
            if self.regions.contains_key(&place.id) {
                return Err(format!("{:?} is already loaded", place.id));
            }
        }
        let levels = builder.mip_levels() + 1;
        let mut page_ids = Vec::new();
        for page in builder.pages(&layout) {
            page_ids.push(self.pages.len() as u32);
            self.pages
                .push(Some(self.upload(gpu, &page.rgba, page.size, levels)));
        }
        for place in &layout.places {
            let size = layout.pages[place.page];
            self.regions.insert(
                place.id,
                Region {
                    page: page_ids[place.page],
                    origin: (place.origin.0 as f64, place.origin.1 as f64),
                    page_size: (size.0 as f64, size.1 as f64),
                },
            );
        }
        self.atlases.push(Some(LoadedAtlas {
            pages: page_ids,
            ids: layout.places.iter().map(|p| p.id).collect(),
        }));
        Ok(AtlasHandle(self.atlases.len() - 1))
    }

    /// Frees an atlas's pages; its ids draw nothing until loaded again. False if it was
    /// already unloaded.
    pub fn unload_atlas(&mut self, atlas: AtlasHandle) -> bool {
        let Some(loaded) = self.atlases.get_mut(atlas.0).and_then(Option::take) else {
            return false;
        };
        for page in loaded.pages {
            self.pages[page as usize] = None;
        }
        for id in loaded.ids {
            self.regions.remove(&id);
        }
        true
    }

    pub fn region(&self, id: TextureId) -> Option<Region> {
        self.regions.get(&id).copied()
    }

    /// Uploads a page's full-size level and renders its mip levels from it.
    fn upload(&self, gpu: &Gpu, rgba: &[u8], size: (u32, u32), levels: u32) -> Page {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas page"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.0 * 4),
                rows_per_image: Some(size.1),
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
        let level = |base_mip_level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for target_level in 1..levels {
            let source = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mip source"),
                layout: &self.mip_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&level(target_level - 1)),
                }],
            });
            let target = level(target_level);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mip level"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.mip_pipeline);
            pass.set_bind_group(0, &source, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atlas page"),
            layout: &self.page_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Page { bind_group }
    }

    /// Draws `frame`'s sprites over what `target` holds. `viewport` is the logical size the
    /// frame was made for; it is stretched over the whole target.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        frame: &Frame,
        viewport: (f64, f64),
        target: &Target,
    ) -> Stats {
        let batches = batch(frame, |id| self.region(id));
        if batches.draws.is_empty() {
            return batches.stats;
        }
        let mut globals = Vec::with_capacity(16);
        for v in [viewport.0 as f32, viewport.1 as f32, 0.0, 0.0] {
            globals.extend(v.to_le_bytes());
        }
        gpu.queue.write_buffer(&self.globals, 0, &globals);

        let mut bytes = Vec::with_capacity(batches.instances.len() * INSTANCE_BYTES as usize);
        for instance in &batches.instances {
            instance.write(&mut bytes);
        }
        let needed = bytes.len() as u64;
        if self.instances.as_ref().is_none_or(|b| b.size() < needed) {
            self.instances = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite instances"),
                size: needed.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let instances = self.instances.as_ref().unwrap();
        gpu.queue.write_buffer(instances, 0, &bytes);

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sprites"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals_group, &[]);
            for draw in &batches.draws {
                let page = self.pages[draw.page as usize]
                    .as_ref()
                    .expect("a loaded page");
                pass.set_bind_group(1, &page.bind_group, &[]);
                let start = draw.instances.start as u64 * INSTANCE_BYTES;
                let end = draw.instances.end as u64 * INSTANCE_BYTES;
                // Each draw's instances start at its buffer offset, so draws don't rely on a
                // base instance.
                pass.set_vertex_buffer(0, instances.slice(start..end));
                pass.draw(0..4, 0..draw.instances.len() as u32);
            }
        }
        gpu.queue.submit([encoder.finish()]);
        batches.stats
    }
}
