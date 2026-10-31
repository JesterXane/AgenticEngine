//! The GPU renderer for sprites and shapes (`DECISIONS.md`, "Sprites and atlases" and
//! "Shapes").
//!
//! - **Atlases:** pages uploaded as `Rgba8UnormSrgb`, with mip levels rendered on the GPU by a
//!   2×2 box filter in linear light.
//! - **Shapes:** registered by id, tessellated per zoom bucket on first use, and freed after
//!   120 frames unused. Gradients sample 256-texel rows of a ramp texture.
//! - **Text:** baked MSDF fonts ([`crate::text`]) with their pages as `Rgba8Unorm` textures
//!   (distances, never premultiplied), and laid-out texts by id. With the `runtime-text`
//!   feature, runtime fonts too ([`crate::runtime_text`]): their glyphs become distance fields
//!   per size bucket, packed into runtime glyph pages, and each text keeps a layout per bucket
//!   it is drawn at.
//! - **Timing:** CPU timings from the engine's `Clock` when the game gives one, GPU timings
//!   from wgpu-profiler where the adapter has timestamps ([`crate::timing`]), and an optional
//!   on-screen overlay drawn last.
//! - **Frames:** [`Renderer::render`] clears the frame, draws the [`batch`]es in the decided
//!   order with premultiplied "over" blending, and, with 4 MSAA samples, resolves into the
//!   target.

use crate::atlas::{AtlasBuilder, MAX_PAGE};
use crate::batch::{INSTANCE_BYTES, Region, Source, Stats, TEXT_INSTANCE_BYTES, batch};
use crate::color::Color;
use crate::gpu::{Gpu, TARGET_FORMAT, Target};
use crate::scene::{Frame, MeshId, TextId, TextureId};
use crate::shapes::{
    BucketCache, MESH_VERTEX_BYTES, RAMP_WIDTH, Shape, bucket_tolerance, ramp, tessellate,
};
use crate::text::{Font, FontId, TextLayout, TextSpec, layout};
#[cfg(feature = "runtime-text")]
use crate::{
    glyphs::{ShelfPacker, size_bucket},
    runtime_text::{GlyphKey, RuntimeFonts, ShapedText},
    scene::Visual,
    shapes::EVICT_AFTER,
    text::PlacedGlyph,
};
use std::collections::HashMap;

use crate::timing::GpuTimer;
pub use crate::timing::{FrameTimings, GpuTimings};
use engine_platform::timing::Clock;
use std::collections::VecDeque;

/// Where the overlay sits, 4 logical pixels in from the viewport's edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The on-screen timing overlay: a baked font, its size in logical pixels per em, and a corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlay {
    pub font: FontId,
    pub size: f32,
    pub corner: Corner,
}

/// MSAA samples unless the game picks 1.
pub const DEFAULT_SAMPLES: u32 = 4;

const SPRITE_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, unused: f32 };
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

/// Solid colors pass through; gradients look up their ramp row at a position along the
/// gradient (linear: interpolated from the vertices; radial: the distance from the center),
/// after the spread mode folds it into 0 to 1.
const MESH_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, unused: f32 };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var ramp: texture_2d<f32>;
@group(1) @binding(1) var ramp_sampler: sampler;

struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) paint: vec4<f32>,
    @location(2) mode: vec2<f32>,
};
struct Instance {
    @location(3) linear: vec4<f32>,
    @location(4) offset: vec2<f32>,
    @location(5) tint: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) paint: vec4<f32>,
    @location(1) mode: vec2<f32>,
    @location(2) tint: vec4<f32>,
};

@vertex fn vs(v: Vertex, i: Instance) -> Out {
    let p = i.linear.xy * v.position.x + i.linear.zw * v.position.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.paint = v.paint;
    out.mode = v.mode;
    out.tint = i.tint;
    return out;
}

fn spread(t: f32, mode: f32) -> f32 {
    if mode < 0.5 {
        return clamp(t, 0.0, 1.0);
    }
    if mode < 1.5 {
        return fract(t);
    }
    return 1.0 - abs(fract(t * 0.5) * 2.0 - 1.0);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    // Every vertex of a part has the same mode; rounding undoes interpolation error.
    let kind = round(in.mode.x);
    var color = in.paint;
    if kind > 0.5 {
        var t = in.paint.x;
        if kind > 1.5 {
            t = length(in.paint.xy);
        }
        let s = spread(t, round(in.mode.y));
        let uv = vec2((s * 255.0 + 0.5) / 256.0, (in.paint.z + 0.5) / globals.ramp_rows);
        color = textureSampleLevel(ramp, ramp_sampler, uv, 0.0);
    }
    return color * in.tint;
}
"#;

/// MSDF glyphs: the median of the three channels is the signed distance (positive inside),
/// turned into coverage over one screen pixel, or over the blur for a shadow. The outline is
/// the same edge moved out by its width, under the fill.
const TEXT_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, unused: f32 };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) outline: vec4<f32>,
    @location(5) params: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) outline: vec4<f32>,
    @location(3) params: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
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
    out.color = i.color;
    out.outline = i.outline;
    out.params = i.params;
    return out;
}

fn median(a: f32, b: f32, c: f32) -> f32 {
    return max(min(a, b), min(max(a, b), c));
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let m = textureSample(page, page_sampler, in.uv).rgb;
    // params: range in texels, screen pixels per texel, outline width and blur in texels.
    let d = (median(m.r, m.g, m.b) - 0.5) * in.params.x;
    let slope = 1.0 / max(in.params.w, 1.0 / in.params.y);
    let fill = clamp(d * slope + 0.5, 0.0, 1.0);
    let edge = clamp((d + in.params.z) * slope + 0.5, 0.0, 1.0);
    return in.color * fill + in.outline * edge * (1.0 - in.color.a * fill);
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

/// A loaded atlas, for [`Renderer::unload_atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasHandle(usize);

struct Page {
    bind_group: wgpu::BindGroup,
}

struct LoadedAtlas {
    pages: Vec<u32>,
    ids: Vec<TextureId>,
}

struct StoredShape {
    shape: Shape,
    /// Each part's ramp row (0 for solid colors).
    rows: Vec<u32>,
}

/// Which pipeline a render pass has bound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Sprites,
    Meshes,
    Text,
}

/// A runtime glyph's place: its font page (an index into the renderer's font pages), atlas
/// rectangle and plane rectangle in em.
#[cfg(feature = "runtime-text")]
#[derive(Clone, Copy)]
struct RuntimeGlyph {
    page: u32,
    atlas: [u32; 4],
    plane: [f32; 4],
}

/// Runtime fonts, texts, glyph pages and per-bucket layouts.
#[cfg(feature = "runtime-text")]
struct RuntimeText {
    fonts: RuntimeFonts,
    families: HashMap<FontId, String>,
    texts: HashMap<TextId, (TextSpec, ShapedText)>,
    glyphs: HashMap<(GlyphKey, u32), Option<RuntimeGlyph>>,
    packer: ShelfPacker,
    page_size: u32,
    /// Each runtime page's index in the font pages, its texture and that texture's size.
    pages: Vec<(u32, wgpu::Texture, u32)>,
    layouts: HashMap<(TextId, u32), (TextLayout, u64)>,
    frame: u64,
    resets: u32,
}

#[cfg(feature = "runtime-text")]
impl RuntimeText {
    fn new() -> Self {
        RuntimeText {
            fonts: RuntimeFonts::new(),
            families: HashMap::new(),
            texts: HashMap::new(),
            glyphs: HashMap::new(),
            packer: ShelfPacker::new(1024, 4),
            page_size: 1024,
            pages: Vec::new(),
            layouts: HashMap::new(),
            frame: 0,
            resets: 0,
        }
    }

    /// Forgets every glyph's place and every layout; pages are filled again from the top.
    fn clear_glyphs(&mut self) {
        self.glyphs.clear();
        self.packer.reset();
        self.layouts.clear();
    }

    fn layout(&self, id: TextId, drawn: f64) -> Option<(&TextLayout, u32)> {
        let (spec, _) = self.texts.get(&id)?;
        let bucket = size_bucket(spec.size as f64 * drawn)?;
        self.layouts.get(&(id, bucket)).map(|(t, _)| (t, 0))
    }
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// Gradient ramp rows in one texture, [`RAMP_WIDTH`] texels wide, grown by doubling.
struct Ramps {
    rows: Vec<Option<Vec<u8>>>,
    capacity: u32,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct Renderer {
    samples: u32,
    sprite_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    page_layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    ramp_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    ramp_sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    instances: Option<wgpu::Buffer>,
    text_pipeline: wgpu::RenderPipeline,
    text_instances: Option<wgpu::Buffer>,
    fonts: HashMap<FontId, (Font, u32)>,
    font_pages: Vec<Page>,
    texts: HashMap<TextId, (TextLayout, u32)>,
    #[cfg(feature = "runtime-text")]
    runtime: RuntimeText,
    pages: Vec<Option<Page>>,
    atlases: Vec<Option<LoadedAtlas>>,
    regions: HashMap<TextureId, Region>,
    shapes: HashMap<MeshId, StoredShape>,
    meshes: BucketCache<Option<GpuMesh>>,
    ramps: Ramps,
    msaa: Option<((u32, u32), wgpu::TextureView)>,
    clock: Option<Box<dyn Clock>>,
    timings: Option<FrameTimings>,
    last_start: Option<u64>,
    gpu_timer: GpuTimer,
    /// The last 30 frames' CPU totals and GPU frame times, for the overlay.
    cpu_history: VecDeque<f64>,
    gpu_history: VecDeque<f64>,
    overlay: Option<Overlay>,
    overlay_text: Option<String>,
}

/// How many frames the overlay averages.
const OVERLAY_FRAMES: usize = 30;

fn push_history(history: &mut VecDeque<f64>, value: f64) {
    history.push_back(value);
    if history.len() > OVERLAY_FRAMES {
        history.pop_front();
    }
}

fn mean(history: &VecDeque<f64>) -> Option<f64> {
    (!history.is_empty()).then(|| history.iter().sum::<f64>() / history.len() as f64)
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

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

struct PipelineDesc<'a> {
    label: &'a str,
    source: &'a str,
    layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    topology: wgpu::PrimitiveTopology,
    blend: Option<wgpu::BlendState>,
    samples: u32,
}

fn create_pipeline(gpu: &Gpu, desc: PipelineDesc) -> wgpu::RenderPipeline {
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(desc.label),
        source: wgpu::ShaderSource::Wgsl(desc.source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(desc.label),
        bind_group_layouts: desc.layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(desc.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: desc.buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: TARGET_FORMAT,
                blend: desc.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: desc.topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: desc.samples,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn extent((width, height): (u32, u32)) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

impl Renderer {
    /// A renderer with [`DEFAULT_SAMPLES`] MSAA samples.
    pub fn new(gpu: &Gpu) -> Self {
        Renderer::with_samples(gpu, DEFAULT_SAMPLES).expect("4x MSAA on the render target")
    }

    /// A renderer with 1 or 4 MSAA samples.
    pub fn with_samples(gpu: &Gpu, samples: u32) -> Result<Self, String> {
        if samples != 1 && samples != 4 {
            return Err(format!("the sample count must be 1 or 4, not {samples}"));
        }
        let features = gpu.adapter.get_texture_format_features(TARGET_FORMAT);
        if !features.flags.sample_count_supported(samples) {
            return Err(format!("this adapter can't draw {samples}x MSAA targets"));
        }
        let device = &gpu.device;
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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
            entries: &[texture_entry(0, true), sampler_entry(1)],
        });
        let ramp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gradient ramps"),
            entries: &[texture_entry(0, true), sampler_entry(1)],
        });
        let mip_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mip source"),
            entries: &[texture_entry(0, false)],
        });
        let sprite_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4
        ];
        let sprite_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "sprites",
                source: SPRITE_SHADER,
                layouts: &[Some(&globals_layout), Some(&page_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &sprite_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                samples,
            },
        );
        let vertex_attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x4, 2 => Float32x2
        ];
        // The instance's UV rectangle (bytes 24 to 40) is unused by meshes.
        let instance_attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 16,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 40,
                shader_location: 5,
            },
        ];
        let mesh_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "meshes",
                source: MESH_SHADER,
                layouts: &[Some(&globals_layout), Some(&ramp_layout)],
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: MESH_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attributes,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attributes,
                    }),
                ],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                samples,
            },
        );
        let text_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4
        ];
        let text_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "text",
                source: TEXT_SHADER,
                layouts: &[Some(&globals_layout), Some(&page_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: TEXT_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &text_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                samples,
            },
        );
        let mip_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "mip levels",
                source: MIP_SHADER,
                layouts: &[Some(&mip_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples: 1,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let ramp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gradient ramps"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let ramps = Ramps::new(gpu, &ramp_layout, &ramp_sampler, 1);
        Ok(Renderer {
            samples,
            sprite_pipeline,
            mesh_pipeline,
            mip_pipeline,
            page_layout,
            mip_layout,
            ramp_layout,
            sampler,
            ramp_sampler,
            globals,
            globals_group,
            instances: None,
            text_pipeline,
            text_instances: None,
            fonts: HashMap::new(),
            font_pages: Vec::new(),
            texts: HashMap::new(),
            #[cfg(feature = "runtime-text")]
            runtime: RuntimeText::new(),
            pages: Vec::new(),
            atlases: Vec::new(),
            regions: HashMap::new(),
            shapes: HashMap::new(),
            meshes: BucketCache::default(),
            ramps,
            msaa: None,
            clock: None,
            timings: None,
            last_start: None,
            gpu_timer: GpuTimer::new(gpu),
            cpu_history: VecDeque::new(),
            gpu_history: VecDeque::new(),
            overlay: None,
            overlay_text: None,
        })
    }

    pub fn samples(&self) -> u32 {
        self.samples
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
            let uploaded = self.upload_page(gpu, &page.rgba, page.size, levels);
            self.pages.push(Some(uploaded));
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

    /// Registers a shape for the scene's `Mesh` visuals. Fails if it doesn't validate or
    /// tessellate, or if `id` is taken.
    pub fn add_shape(&mut self, gpu: &Gpu, id: MeshId, shape: Shape) -> Result<(), String> {
        if self.shapes.contains_key(&id) {
            return Err(format!("{id:?} is already added"));
        }
        shape.validate()?;
        tessellate(&shape, &[], bucket_tolerance(0))?;
        let mut rows = Vec::new();
        for part in &shape.parts {
            rows.push(match part.paint.stops() {
                Some(stops) => {
                    let row = ramp(stops);
                    self.ramps
                        .add(gpu, &self.ramp_layout, &self.ramp_sampler, row)?
                }
                None => 0,
            });
        }
        self.shapes.insert(id, StoredShape { shape, rows });
        Ok(())
    }

    /// Frees a shape and its meshes. False if there was none.
    pub fn remove_shape(&mut self, id: MeshId) -> bool {
        let Some(stored) = self.shapes.remove(&id) else {
            return false;
        };
        for (part, row) in stored.shape.parts.iter().zip(stored.rows) {
            if part.paint.stops().is_some() {
                self.ramps.rows[row as usize] = None;
            }
        }
        self.meshes.remove_mesh(id);
        true
    }

    /// Registers a baked font with its decoded page images, in the order its metrics list
    /// them. Fails if the id is taken or the pages don't match the metrics.
    pub fn add_font(
        &mut self,
        gpu: &Gpu,
        id: FontId,
        font: Font,
        pages: &[crate::image::Image],
    ) -> Result<(), String> {
        if self.font_taken(id) {
            return Err(format!("{id:?} is already added"));
        }
        if pages.len() != font.pages.len() {
            return Err(format!(
                "the font lists {} pages, but {} page images were given",
                font.pages.len(),
                pages.len()
            ));
        }
        for (i, (image, (name, w, h))) in pages.iter().zip(&font.pages).enumerate() {
            if image.size() != (*w, *h) {
                let (iw, ih) = image.size();
                return Err(format!("page {i} ({name}) is {iw}x{ih}, not {w}x{h}"));
            }
        }
        let first = self.font_pages.len() as u32;
        for image in pages {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("font page"),
                size: extent(image.size()),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            write_rows(gpu, &texture, (0, 0), image.rgba(), image.size());
            let page = self.font_page(gpu, &texture);
            self.font_pages.push(page);
        }
        self.fonts.insert(id, (font, first));
        Ok(())
    }

    /// Lays out a text for the scene's `Text` visuals, replacing any text with this id. Fails
    /// if its font isn't added or the layout fails ([`crate::text::layout`]).
    pub fn set_text(&mut self, id: TextId, spec: TextSpec) -> Result<(), String> {
        if let Some((font, first)) = self.fonts.get(&spec.font) {
            let (laid_out, first) = (layout(font, &spec)?, *first);
            self.remove_text(id);
            self.texts.insert(id, (laid_out, first));
            return Ok(());
        }
        #[cfg(feature = "runtime-text")]
        if let Some(family) = self.runtime.families.get(&spec.font) {
            let shaped = self.runtime.fonts.shape(family, &spec)?;
            self.remove_text(id);
            self.runtime.texts.insert(id, (spec, shaped));
            return Ok(());
        }
        Err(format!("{:?} isn't added", spec.font))
    }

    /// Forgets a text. False if there was none.
    pub fn remove_text(&mut self, id: TextId) -> bool {
        let removed = self.texts.remove(&id).is_some();
        #[cfg(feature = "runtime-text")]
        let removed = {
            self.runtime.layouts.retain(|(text, _), _| *text != id);
            self.runtime.texts.remove(&id).is_some() || removed
        };
        removed
    }

    fn font_taken(&self, id: FontId) -> bool {
        #[cfg(feature = "runtime-text")]
        if self.runtime.families.contains_key(&id) {
            return true;
        }
        self.fonts.contains_key(&id)
    }

    /// Registers a TTF or OTF font for runtime text. Fails if the id is taken or cosmic-text
    /// can't read the bytes.
    #[cfg(feature = "runtime-text")]
    pub fn add_runtime_font(&mut self, id: FontId, data: Vec<u8>) -> Result<(), String> {
        if self.font_taken(id) {
            return Err(format!("{id:?} is already added"));
        }
        let family = self.runtime.fonts.add(data)?;
        self.runtime.families.insert(id, family);
        Ok(())
    }

    /// Sets the runtime glyph pages' size and count (default 1024 texels, 4 pages), clearing
    /// every runtime glyph.
    #[cfg(feature = "runtime-text")]
    pub fn set_runtime_glyph_pages(&mut self, page: u32, max_pages: usize) {
        self.runtime.page_size = page;
        self.runtime.packer = ShelfPacker::new(page, max_pages);
        self.runtime.clear_glyphs();
    }

    /// How many times full runtime glyph pages have been cleared.
    #[cfg(feature = "runtime-text")]
    pub fn runtime_glyph_resets(&self) -> u32 {
        self.runtime.resets
    }

    /// How many per-bucket runtime text layouts are cached.
    #[cfg(feature = "runtime-text")]
    pub fn cached_text_layouts(&self) -> usize {
        self.runtime.layouts.len()
    }

    /// A runtime glyph's place at a bucket, rendering and packing it if needed. Err when the
    /// pages are full.
    #[cfg(feature = "runtime-text")]
    fn runtime_glyph(
        &mut self,
        gpu: &Gpu,
        key: GlyphKey,
        bucket: u32,
    ) -> Result<Option<RuntimeGlyph>, ()> {
        if let Some(glyph) = self.runtime.glyphs.get(&(key, bucket)) {
            return Ok(*glyph);
        }
        let Some(field) = self.runtime.fonts.rasterize(key, bucket) else {
            self.runtime.glyphs.insert((key, bucket), None);
            return Ok(None);
        };
        let (index, (x, y)) = self.runtime.packer.allocate(field.size).ok_or(())?;
        let size = self.runtime.page_size;
        if self.runtime.pages.get(index).is_none_or(|p| p.2 != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("runtime glyph page"),
                size: extent((size, size)),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let page = self.font_page(gpu, &texture);
            match self.runtime.pages.get_mut(index) {
                Some(slot) => {
                    self.font_pages[slot.0 as usize] = page;
                    slot.1 = texture;
                    slot.2 = size;
                }
                None => {
                    self.font_pages.push(page);
                    let global = self.font_pages.len() as u32 - 1;
                    self.runtime.pages.push((global, texture, size));
                }
            }
        }
        let (global, texture, _) = &self.runtime.pages[index];
        write_rows(gpu, texture, (x, y), &field.rgba, field.size);
        let glyph = RuntimeGlyph {
            page: *global,
            atlas: [x, y, field.size.0, field.size.1],
            plane: field.plane,
        };
        self.runtime.glyphs.insert((key, bucket), Some(glyph));
        Ok(Some(glyph))
    }

    /// Makes sure a runtime text has its layout at `bucket`. Err when the glyph pages fill up
    /// and `may_reset`; otherwise glyphs that don't fit are left out.
    #[cfg(feature = "runtime-text")]
    fn runtime_layout(
        &mut self,
        gpu: &Gpu,
        id: TextId,
        bucket: u32,
        may_reset: bool,
    ) -> Result<(), ()> {
        let frame = self.runtime.frame;
        if let Some(entry) = self.runtime.layouts.get_mut(&(id, bucket)) {
            entry.1 = frame;
            return Ok(());
        }
        let Some((spec, shaped)) = self.runtime.texts.get(&id).cloned() else {
            return Ok(());
        };
        let page_size = self.runtime.page_size as f32;
        let size = spec.size;
        let mut glyphs = Vec::new();
        for g in &shaped.glyphs {
            let glyph = match self.runtime_glyph(gpu, g.key, bucket) {
                Ok(Some(glyph)) => glyph,
                Ok(None) => continue,
                Err(()) if may_reset => return Err(()),
                Err(()) => continue,
            };
            let [l, t, r, b] = glyph.plane;
            let [x, y, w, h] = glyph.atlas.map(|v| v as f32);
            glyphs.push(PlacedGlyph {
                ch: g.ch,
                rect: [
                    g.origin.0 + l * size,
                    g.origin.1 + t * size,
                    (r - l) * size,
                    (b - t) * size,
                ],
                page: glyph.page,
                uv: [
                    x / page_size,
                    y / page_size,
                    (x + w) / page_size,
                    (y + h) / page_size,
                ],
            });
        }
        let texels_per_unit = bucket as f32 / size;
        let laid_out = TextLayout {
            glyphs,
            size: shaped.size,
            lines: shaped.lines,
            color: spec.color,
            outline: spec.outline.map(|o| (o.color, o.width * texels_per_unit)),
            shadow: spec
                .shadow
                .map(|s| (s.color, s.offset, s.blur * texels_per_unit)),
            texels_per_unit,
            range: bucket as f32 / 6.0,
        };
        self.runtime.layouts.insert((id, bucket), (laid_out, frame));
        Ok(())
    }

    /// Lays out every runtime text in `frame` at the bucket it's drawn at. If the glyph pages
    /// fill up, they are cleared once and everything is laid out again.
    #[cfg(feature = "runtime-text")]
    fn prepare_runtime_text(&mut self, gpu: &Gpu, frame: &Frame) {
        let mut needed = Vec::new();
        for pass in [&frame.world, &frame.screen] {
            for item in &pass.items {
                let Visual::Text { text, .. } = item.visual else {
                    continue;
                };
                let Some((spec, _)) = self.runtime.texts.get(&text) else {
                    continue;
                };
                let drawn = crate::batch::scale(&pass.view.then_local(item.transform).m);
                if let Some(bucket) = size_bucket(spec.size as f64 * drawn)
                    && !needed.contains(&(text, bucket))
                {
                    needed.push((text, bucket));
                }
            }
        }
        for may_reset in [true, false] {
            let full = needed
                .iter()
                .any(|&(text, bucket)| self.runtime_layout(gpu, text, bucket, may_reset).is_err());
            if !full {
                break;
            }
            self.runtime.clear_glyphs();
            self.runtime.resets += 1;
        }
    }

    /// A bind group for a font page texture.
    fn font_page(&self, gpu: &Gpu, texture: &wgpu::Texture) -> Page {
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("font page"),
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

    /// Times each frame on the CPU with `clock` (usually the host's).
    pub fn set_clock(&mut self, clock: Box<dyn Clock>) {
        self.clock = Some(clock);
        self.last_start = None;
    }

    /// The last frame's CPU timings; none without a clock.
    pub fn timings(&self) -> Option<FrameTimings> {
        self.timings
    }

    /// The latest finished frame's GPU timings (a few frames late); none on WebGL2, on
    /// adapters without timestamps, or with GPU timing off.
    pub fn gpu_timings(&self) -> Option<GpuTimings> {
        self.gpu_timer.latest()
    }

    /// The cost to feed dynamic resolution ([`crate::scale::RenderScale::observe`]): the GPU
    /// frame time where there is one, else the CPU frame interval.
    pub fn frame_cost_ms(&self) -> Option<f64> {
        self.gpu_timings()
            .map(|g| g.frame_ms)
            .or_else(|| self.timings.and_then(|t| t.interval_ms))
    }

    /// Turns GPU timing on (the default where the adapter can) or off.
    pub fn set_gpu_timing(&mut self, enabled: bool) {
        self.gpu_timer.set_enabled(enabled);
        if !enabled {
            self.gpu_history.clear();
        }
    }

    /// Shows or hides the timing overlay. Its font must be a baked MSDF font.
    pub fn set_overlay(&mut self, overlay: Option<Overlay>) -> Result<(), String> {
        if let Some(o) = &overlay
            && !self.fonts.contains_key(&o.font)
        {
            return Err(if self.font_taken(o.font) {
                format!(
                    "the overlay needs a baked MSDF font, and {:?} is a runtime font",
                    o.font
                )
            } else {
                format!("{:?} isn't added", o.font)
            });
        }
        self.overlay = overlay;
        if overlay.is_none() {
            self.overlay_text = None;
        }
        Ok(())
    }

    /// The overlay's text in the last frame.
    pub fn overlay_text(&self) -> Option<&str> {
        self.overlay_text.as_deref()
    }

    /// Lays the overlay out and adds its glyphs to `batches`, last.
    fn push_overlay(
        &mut self,
        batches: &mut crate::batch::Batches,
        viewport: (f64, f64),
        target: (u32, u32),
    ) {
        let Some(overlay) = self.overlay else {
            return;
        };
        let Some((font, first)) = self.fonts.get(&overlay.font) else {
            return;
        };
        let mut line = match mean(&self.cpu_history) {
            Some(cpu) => format!("cpu {cpu:.2} ms"),
            None => "cpu -- ms".to_string(),
        };
        if let Some(gpu) = mean(&self.gpu_history) {
            line += &format!("  gpu {gpu:.2} ms");
        }
        let stats = batches.stats;
        let text = format!(
            "{line}\ndraws {}  instances {}\ntarget {}x{}",
            stats.draws, stats.instances, target.0, target.1
        );
        let (right, bottom) = match overlay.corner {
            Corner::TopLeft => (false, false),
            Corner::TopRight => (true, false),
            Corner::BottomLeft => (false, true),
            Corner::BottomRight => (true, true),
        };
        let mut spec = TextSpec::new(overlay.font, &text, overlay.size);
        spec.anchor = (right as u8 as f32, bottom as u8 as f32);
        spec.align = if right {
            crate::text::Align::Right
        } else {
            crate::text::Align::Left
        };
        spec.outline = Some(crate::text::Outline {
            width: overlay.size * font.reach() / 2.0,
            color: Color::BLACK,
        });
        if let Ok(laid_out) = layout(font, &spec) {
            const MARGIN: f64 = 4.0;
            let x = if right { viewport.0 - MARGIN } else { MARGIN };
            let y = if bottom { viewport.1 - MARGIN } else { MARGIN };
            let node = crate::transform::Affine {
                m: [1.0, 0.0, 0.0, 1.0, x, y],
            };
            crate::batch::push_text(batches, &laid_out, *first, node, 1.0, Color::WHITE);
        }
        self.overlay_text = Some(text);
    }

    /// A baked text's layout (runtime texts are laid out per drawn size, at render time).
    pub fn text_layout(&self, id: TextId) -> Option<&TextLayout> {
        self.texts.get(&id).map(|(t, _)| t)
    }

    /// How many mesh tessellations (shape and zoom bucket) are cached.
    pub fn cached_meshes(&self) -> usize {
        self.meshes.len()
    }

    /// Uploads a page's full-size level and renders its mip levels from it.
    fn upload_page(&self, gpu: &Gpu, rgba: &[u8], size: (u32, u32), levels: u32) -> Page {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas page"),
            size: extent(size),
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        write_rows(gpu, &texture, (0, 0), rgba, size);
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

    /// The MSAA color target for `size`, made again when the size changes.
    fn msaa_view(&mut self, gpu: &Gpu, size: (u32, u32)) -> &wgpu::TextureView {
        if self.msaa.as_ref().is_none_or(|(s, _)| *s != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa target"),
                size: extent(size),
                mip_level_count: 1,
                sample_count: self.samples,
                dimension: wgpu::TextureDimension::D2,
                format: TARGET_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.msaa = Some((size, texture.create_view(&Default::default())));
        }
        &self.msaa.as_ref().unwrap().1
    }

    /// Clears `target` to `clear` (linear, premultiplied) and draws `frame` over it. `viewport`
    /// is the logical size the frame was made for; it is stretched over the whole target.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        frame: &Frame,
        viewport: (f64, f64),
        target: &Target,
        clear: Color,
    ) -> Stats {
        let now = |clock: &Option<Box<dyn Clock>>| clock.as_ref().map(|c| c.now_ns());
        let start = now(&self.clock);
        #[cfg(feature = "runtime-text")]
        self.prepare_runtime_text(gpu, frame);
        let after_text = now(&self.clock);
        let mut batches = batch(
            frame,
            |id| self.regions.get(&id).copied(),
            |id| self.shapes.contains_key(&id),
            |id, drawn| {
                let baked = self.texts.get(&id).map(|(t, first)| (t, *first));
                #[cfg(feature = "runtime-text")]
                let baked = baked.or_else(|| self.runtime.layout(id, drawn));
                let _ = drawn;
                baked
            },
        );
        self.push_overlay(&mut batches, viewport, target.size);
        let after_batch = now(&self.clock);
        for draw in &batches.draws {
            if let Source::Mesh { mesh, bucket } = draw.source {
                let stored = &self.shapes[&mesh];
                self.meshes.get_or_insert_with(mesh, bucket, || {
                    let tolerance = bucket_tolerance(bucket);
                    let data = tessellate(&stored.shape, &stored.rows, tolerance).ok()?;
                    upload_mesh(gpu, &data.vertices, &data.indices)
                });
            }
        }

        let mut globals = Vec::with_capacity(16);
        let rows = self.ramps.capacity as f32;
        for v in [viewport.0 as f32, viewport.1 as f32, rows, 0.0] {
            globals.extend(v.to_le_bytes());
        }
        gpu.queue.write_buffer(&self.globals, 0, &globals);
        let mut bytes = Vec::with_capacity(batches.instances.len() * INSTANCE_BYTES as usize);
        for instance in &batches.instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.instances, &bytes, INSTANCE_BYTES);
        let mut bytes =
            Vec::with_capacity(batches.text_instances.len() * TEXT_INSTANCE_BYTES as usize);
        for instance in &batches.text_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.text_instances, &bytes, TEXT_INSTANCE_BYTES);
        let after_upload = now(&self.clock);

        let clear = wgpu::Color {
            r: clear.r as f64,
            g: clear.g as f64,
            b: clear.b as f64,
            a: clear.a as f64,
        };
        if self.samples > 1 {
            self.msaa_view(gpu, target.size);
        }
        let (view, resolve_target, store) = match &self.msaa {
            Some((_, msaa)) if self.samples > 1 => {
                (msaa, Some(&target.view), wgpu::StoreOp::Discard)
            }
            _ => (&target.view, None, wgpu::StoreOp::Store),
        };
        let instances = self.instances.as_ref().unwrap();
        let text_instances = self.text_instances.as_ref().unwrap();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let frame_query = self.gpu_timer.begin_pass("frame", &mut encoder);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                timestamp_writes: GpuTimer::pass_writes(&frame_query),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store,
                    },
                })],
                ..Default::default()
            });
            let mut bound = None;
            for draw in &batches.draws {
                let count = draw.instances.len() as u32;
                // Each draw's instances start at its buffer offset, so draws don't rely on a
                // base instance.
                let kind = match draw.source {
                    Source::Page(_) => "sprites",
                    Source::Mesh { .. } => "meshes",
                    Source::Font(_) => "text",
                };
                let query = self.gpu_timer.begin(kind, &mut pass, &frame_query);
                match draw.source {
                    Source::Page(page) => {
                        let page = self.pages[page as usize].as_ref().expect("a loaded page");
                        if bound != Some(Bound::Sprites) {
                            pass.set_pipeline(&self.sprite_pipeline);
                            pass.set_bind_group(0, &self.globals_group, &[]);
                            bound = Some(Bound::Sprites);
                        }
                        pass.set_bind_group(1, &page.bind_group, &[]);
                        pass.set_vertex_buffer(
                            0,
                            instance_slice(instances, &draw.instances, INSTANCE_BYTES),
                        );
                        pass.draw(0..4, 0..count);
                    }
                    Source::Font(page) => {
                        if bound != Some(Bound::Text) {
                            pass.set_pipeline(&self.text_pipeline);
                            pass.set_bind_group(0, &self.globals_group, &[]);
                            bound = Some(Bound::Text);
                        }
                        let page = &self.font_pages[page as usize];
                        pass.set_bind_group(1, &page.bind_group, &[]);
                        pass.set_vertex_buffer(
                            0,
                            instance_slice(text_instances, &draw.instances, TEXT_INSTANCE_BYTES),
                        );
                        pass.draw(0..4, 0..count);
                    }
                    Source::Mesh { mesh, bucket } => {
                        let Some(Some(gpu_mesh)) = self.meshes.get(mesh, bucket) else {
                            self.gpu_timer.end_in_pass(&mut pass, query);
                            continue;
                        };
                        if bound != Some(Bound::Meshes) {
                            pass.set_pipeline(&self.mesh_pipeline);
                            pass.set_bind_group(0, &self.globals_group, &[]);
                            pass.set_bind_group(1, &self.ramps.bind_group, &[]);
                            bound = Some(Bound::Meshes);
                        }
                        pass.set_vertex_buffer(0, gpu_mesh.vertices.slice(..));
                        pass.set_vertex_buffer(
                            1,
                            instance_slice(instances, &draw.instances, INSTANCE_BYTES),
                        );
                        pass.set_index_buffer(
                            gpu_mesh.indices.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..gpu_mesh.count, 0, 0..count);
                    }
                }
                self.gpu_timer.end_in_pass(&mut pass, query);
            }
        }
        self.gpu_timer.end_in_encoder(&mut encoder, frame_query);
        self.gpu_timer.resolve(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        self.gpu_timer.end_frame(gpu);
        if let Some(g) = self.gpu_timer.latest() {
            push_history(&mut self.gpu_history, g.frame_ms);
        }
        let end = now(&self.clock);
        if let (Some(t0), Some(t1), Some(t2), Some(t3), Some(t4)) =
            (start, after_text, after_batch, after_upload, end)
        {
            let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 / 1e6;
            let timings = FrameTimings {
                text_ms: ms(t0, t1),
                batch_ms: ms(t1, t2),
                upload_ms: ms(t2, t3),
                submit_ms: ms(t3, t4),
                total_ms: ms(t0, t4),
                interval_ms: self.last_start.map(|last| ms(last, t0)),
            };
            push_history(&mut self.cpu_history, timings.total_ms);
            self.timings = Some(timings);
            self.last_start = Some(t0);
        }
        self.meshes.end_frame();
        #[cfg(feature = "runtime-text")]
        {
            let runtime = &mut self.runtime;
            runtime.frame += 1;
            let now = runtime.frame;
            runtime
                .layouts
                .retain(|_, (_, used)| now - *used < EVICT_AFTER);
        }
        batches.stats
    }
}

/// The part of an instance buffer holding a draw's instances.
fn instance_slice<'a>(
    buffer: &'a wgpu::Buffer,
    instances: &std::ops::Range<u32>,
    stride: u64,
) -> wgpu::BufferSlice<'a> {
    buffer.slice(instances.start as u64 * stride..instances.end as u64 * stride)
}

/// Writes instance bytes into `buffer`, growing it to the next power of two when needed (and
/// to at least one instance, so a buffer always exists to bind).
fn upload_instances(gpu: &Gpu, buffer: &mut Option<wgpu::Buffer>, bytes: &[u8], stride: u64) {
    let needed = (bytes.len() as u64).max(stride);
    if buffer.as_ref().is_none_or(|b| b.size() < needed) {
        *buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: needed.next_power_of_two(),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    if !bytes.is_empty() {
        gpu.queue.write_buffer(buffer.as_ref().unwrap(), 0, bytes);
    }
}

/// Writes rows of RGBA8 texels into a texture's top-left corner, from row `y`.
fn write_rows(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    (x, y): (u32, u32),
    rgba: &[u8],
    size: (u32, u32),
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: Some(size.1),
        },
        extent(size),
    );
}

/// A mesh's vertex and index buffers; none for an empty mesh.
fn upload_mesh(
    gpu: &Gpu,
    vertices: &[crate::shapes::MeshVertex],
    indices: &[u32],
) -> Option<GpuMesh> {
    use wgpu::util::DeviceExt;
    if indices.is_empty() {
        return None;
    }
    let mut vertex_bytes = Vec::with_capacity(vertices.len() * MESH_VERTEX_BYTES as usize);
    for v in vertices {
        v.write(&mut vertex_bytes);
    }
    let index_bytes: Vec<u8> = indices.iter().flat_map(|i| i.to_le_bytes()).collect();
    let device = &gpu.device;
    Some(GpuMesh {
        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vertices"),
            contents: &vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        }),
        indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh indices"),
            contents: &index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: indices.len() as u32,
    })
}

impl Ramps {
    fn new(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        capacity: u32,
    ) -> Ramps {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gradient ramps"),
            size: extent((RAMP_WIDTH as u32, capacity)),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gradient ramps"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Ramps {
            rows: Vec::new(),
            capacity,
            texture,
            bind_group,
        }
    }

    /// Stores a ramp row, reusing a freed one or doubling the texture (and uploading every
    /// row again), and returns its index.
    fn add(
        &mut self,
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        row: Vec<u8>,
    ) -> Result<u32, String> {
        let index = match self.rows.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                self.rows.push(None);
                self.rows.len() - 1
            }
        };
        if index as u32 >= self.capacity {
            let limit = gpu.device.limits().max_texture_dimension_2d;
            let capacity = (self.capacity * 2).min(limit);
            if index as u32 >= capacity {
                self.rows.pop();
                return Err(format!("more than {limit} gradients"));
            }
            let mut grown = Ramps::new(gpu, layout, sampler, capacity);
            for (y, old) in self.rows.iter().enumerate() {
                if let Some(old) = old {
                    write_rows(
                        gpu,
                        &grown.texture,
                        (0, y as u32),
                        old,
                        (RAMP_WIDTH as u32, 1),
                    );
                }
            }
            grown.rows = std::mem::take(&mut self.rows);
            *self = grown;
        }
        write_rows(
            gpu,
            &self.texture,
            (0, index as u32),
            &row,
            (RAMP_WIDTH as u32, 1),
        );
        self.rows[index] = Some(row);
        Ok(index as u32)
    }
}
