//! The GPU device, offscreen render targets and readback (Phase 3a step 2).
//!
//! WebGL2 devices are created with wgpu's WebGL2 limits (`Limits::downlevel_webgl2_defaults`),
//! raised only to the adapter's texture sizes (`DECISIONS.md`, "Render foundation (Phase 3a)");
//! WebGPU and native devices with the adapter's own limits, so compute and storage work there
//! (`DECISIONS.md`, "3b-P step 2").

use crate::color::Color;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The format of render targets: 8-bit RGBA, stored as sRGB and blended in linear light.
pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The output target's format with HDR output on: linear, 1.0 = paper white
/// ([`crate::renderer::Renderer::set_hdr_output`]).
pub const HDR_OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Which code path the renderer takes (`DECISIONS.md`, "3b-P sequencing and step 1"): set once
/// from the adapter's backend, the only place that reads it. [`Capabilities`] refine it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// WebGL2 in a browser.
    WebGl2,
    /// WebGPU in a browser.
    WebGpu,
    /// Vulkan, DX12 or Metal.
    Native,
}

/// What an opened device can do, within its tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub tier: Tier,
    /// `Rg16Float` targets render, blend and filter (distortion offsets, motion velocity).
    pub float_targets: bool,
    /// The device runs compute shaders with storage buffers (WebGPU and native).
    pub compute: bool,
    /// The device was opened with timestamp queries (GPU timing).
    pub timestamps: bool,
    /// The device was opened with BC, ASTC or ETC2 compressed textures.
    pub bc: bool,
    pub astc: bool,
    pub etc2: bool,
    /// Color targets a render pass may write at once.
    pub color_attachments: u32,
    /// A pipeline's color targets may each blend differently (GI's inject pass writes its three
    /// targets in one pass where they do: `DECISIONS.md`, "3b-GI M2, part (b) plan").
    pub independent_blend: bool,
    /// `Rgba16Float` targets render and blend at 1 sample (GI's emission; `Rgba8Unorm` storing
    /// emission / 8 where they don't).
    pub half_float_targets: bool,
}

/// The tier of `adapter`'s backend.
fn tier_of(adapter: &wgpu::Adapter) -> Tier {
    match adapter.get_info().backend {
        wgpu::Backend::BrowserWebGpu => Tier::WebGpu,
        wgpu::Backend::Gl => Tier::WebGl2,
        _ => Tier::Native,
    }
}

/// An adapter with its device and queue.
pub struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Set by the device's lost callback.
    lost: Arc<AtomicBool>,
    /// Bind group layouts and compiled pipelines, shared by every renderer on this device.
    cache: DeviceCache,
}

/// What every renderer on one device shares (`DECISIONS.md`, "Test speed"): compiling a GI frame's
/// pipelines took 6 s on WARP and 9.5 s on lavapipe, again for each new renderer. Bind group
/// layouts are kept by their entries, so renderers get the same layout objects, and pipelines by
/// everything they're made from, those layouts included, so a pipeline is only reused with them.
#[derive(Default)]
struct DeviceCache {
    layouts: Mutex<HashMap<Vec<wgpu::BindGroupLayoutEntry>, wgpu::BindGroupLayout>>,
    pipelines: Mutex<HashMap<PipelineKey, wgpu::RenderPipeline>>,
}

/// Everything a render pipeline is made from. The shader source is kept whole, so two sources
/// never share a pipeline by a hash's chance.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub source: Arc<str>,
    pub label: String,
    pub entry: String,
    pub layouts: Vec<Option<wgpu::BindGroupLayout>>,
    pub buffers: Vec<Option<(u64, wgpu::VertexStepMode, Vec<wgpu::VertexAttribute>)>>,
    pub topology: wgpu::PrimitiveTopology,
    pub targets: Vec<Option<wgpu::ColorTargetState>>,
    pub samples: u32,
    /// A depth pass variant (M4 step 8): 0 none, 1 testing, 2 writing.
    pub depth: u8,
}

impl Gpu {
    /// Opens `adapter`: on WebGL2 with the WebGL2 limits raised to its own texture sizes; on
    /// WebGPU and natively with its own limits, so compute, storage buffers and storage
    /// textures work there (`DECISIONS.md`, "3b-P step 2").
    pub async fn new(adapter: wgpu::Adapter) -> Result<Gpu, String> {
        let limits = match tier_of(&adapter) {
            Tier::WebGl2 => {
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())
            }
            Tier::WebGpu | Tier::Native => adapter.limits(),
        };
        // Timestamp queries for GPU timing, where the adapter has them (none on WebGL2), and
        // rendering into the HDR scene format where the adapter can (`renderer::hdr_support`).
        // BC, ASTC and ETC2 compressed textures for packed atlases (`crate::packed`), where it
        // has them.
        let compression = wgpu::Features::TEXTURE_COMPRESSION_BC
            | wgpu::Features::TEXTURE_COMPRESSION_ASTC
            | wgpu::Features::TEXTURE_COMPRESSION_ETC2;
        let required_features = crate::timing::timer_features(&adapter)
            | (adapter.features() & (wgpu::Features::RG11B10UFLOAT_RENDERABLE | compression));
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("engine"),
                required_limits: limits,
                required_features,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("could not open the device: {e}"))?;
        // Once lost, wgpu makes new resources invalid without reporting an error ("surfaced via
        // callback"), so the loss is only known through this callback.
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::SeqCst));
        Ok(Gpu {
            adapter,
            device,
            queue,
            lost,
            cache: DeviceCache::default(),
        })
    }

    /// A bind group layout with `desc`'s entries, made once on this device and shared.
    pub fn bind_group_layout(
        &self,
        desc: &wgpu::BindGroupLayoutDescriptor,
    ) -> wgpu::BindGroupLayout {
        let mut layouts = self.cache.layouts.lock().unwrap_or_else(|e| e.into_inner());
        layouts
            .entry(desc.entries.to_vec())
            .or_insert_with(|| self.device.create_bind_group_layout(desc))
            .clone()
    }

    /// The pipeline `key` describes, made by `make` the first time on this device.
    pub(crate) fn render_pipeline(
        &self,
        key: PipelineKey,
        make: impl FnOnce() -> wgpu::RenderPipeline,
    ) -> wgpu::RenderPipeline {
        let mut pipelines = self
            .cache
            .pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pipelines.entry(key).or_insert_with(make).clone()
    }

    /// How many render pipelines this device has compiled for renderers, each shared by all of
    /// them.
    pub fn compiled_pipelines(&self) -> usize {
        self.cache
            .pipelines
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// The adapter's tier.
    pub fn tier(&self) -> Tier {
        tier_of(&self.adapter)
    }

    /// What the opened device can do.
    pub fn capabilities(&self) -> Capabilities {
        use wgpu::{TextureFormatFeatureFlags as Flags, TextureUsages as Usages};
        let float = self
            .adapter
            .get_texture_format_features(wgpu::TextureFormat::Rg16Float);
        let features = self.device.features();
        let limits = self.device.limits();
        Capabilities {
            tier: self.tier(),
            float_targets: float
                .allowed_usages
                .contains(Usages::RENDER_ATTACHMENT | Usages::TEXTURE_BINDING)
                && float.flags.contains(Flags::FILTERABLE | Flags::BLENDABLE),
            compute: self
                .adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
                && limits.max_compute_workgroups_per_dimension > 0
                && limits.max_storage_buffers_per_shader_stage > 0,
            timestamps: features.contains(wgpu::Features::TIMESTAMP_QUERY),
            bc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
            astc: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
            etc2: features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2),
            color_attachments: limits.max_color_attachments,
            independent_blend: self
                .adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::INDEPENDENT_BLEND),
            half_float_targets: {
                let half = self
                    .adapter
                    .get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
                half.allowed_usages
                    .contains(Usages::RENDER_ATTACHMENT | Usages::TEXTURE_BINDING)
                    && half.flags.contains(Flags::BLENDABLE)
            },
        }
    }

    /// True once the device is lost (it can't come back: open a new one). wgpu calls the lost
    /// callback when it maintains the device, not inside `Device::destroy` (wgpu-core 30.0.1,
    /// `device_destroy`), so this polls first.
    pub fn is_lost(&self) -> bool {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.lost_seen()
    }

    /// Whether the lost callback has run, without polling.
    pub(crate) fn lost_seen(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }
}

/// An offscreen texture to render into and read back.
pub struct Target {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub size: (u32, u32),
}

impl Target {
    /// A `TARGET_FORMAT` target.
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Self {
        Target::with_format(gpu, size, TARGET_FORMAT)
    }

    /// A target of another format (for example a stand-in for a surface). Targets can be
    /// drawn into, sampled (to present them) and read back.
    pub fn with_format(gpu: &Gpu, size: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen target"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Target {
            texture,
            view,
            size,
        }
    }

    /// Fills the target with `color` (linear, premultiplied; stored as sRGB).
    pub fn clear(&self, gpu: &Gpu, color: Color) {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: color.r as f64,
                        g: color.g as f64,
                        b: color.b as f64,
                        a: color.a as f64,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        gpu.queue.submit([encoder.finish()]);
    }

    /// Copies `source` (the same format) into this target with its top-left texel at `at`, for
    /// composing frames from tiles (`DECISIONS.md`, "Host render hook"). Fails if it doesn't fit.
    pub fn copy_from(&self, gpu: &Gpu, source: &Target, at: (u32, u32)) -> Result<(), String> {
        let fits =
            at.0.checked_add(source.size.0)
                .is_some_and(|x| x <= self.size.0)
                && at
                    .1
                    .checked_add(source.size.1)
                    .is_some_and(|y| y <= self.size.1);
        if !fits {
            return Err(format!(
                "a {:?} target at {at:?} doesn't fit in {:?}",
                source.size, self.size
            ));
        }
        if source.texture.format() != self.texture.format() {
            return Err(format!(
                "a {:?} target can't be copied into a {:?} one",
                source.texture.format(),
                self.texture.format()
            ));
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_texture(
            source.texture.as_image_copy(),
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: at.0,
                    y: at.1,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: source.size.0,
                height: source.size.1,
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }
}

/// Bytes per row in a texture-to-buffer copy must be a multiple of this.
const ROW_ALIGNMENT: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

/// Resolves on the browser's next task, so WebGL can finish work in between (a page can't
/// block waiting for the GPU).
#[cfg(target_arch = "wasm32")]
struct NextTick {
    fired: std::rc::Rc<std::cell::Cell<bool>>,
    scheduled: bool,
}

#[cfg(target_arch = "wasm32")]
impl Future for NextTick {
    type Output = ();

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        use wasm_bindgen::JsCast;
        if self.fired.get() {
            return std::task::Poll::Ready(());
        }
        if !self.scheduled {
            self.scheduled = true;
            let fired = self.fired.clone();
            let waker = context.waker().clone();
            let callback = wasm_bindgen::closure::Closure::once_into_js(move || {
                fired.set(true);
                waker.wake();
            });
            let window = web_sys::window().expect("a window");
            let _ = window.set_timeout_with_callback(callback.unchecked_ref());
        }
        std::task::Poll::Pending
    }
}

/// The longest a native wait for the GPU blocks: a stalled device fails with an error rather
/// than hanging (the length is our judgment: a GPU takes milliseconds, but a software rasterizer's
/// biggest GI frame takes over a minute).
pub const GPU_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);

/// A failed wait for the GPU as an error message.
pub fn wait_error(error: wgpu::PollError) -> String {
    match error {
        wgpu::PollError::Timeout => format!(
            "waiting for the GPU: it didn't finish within {} s",
            GPU_WAIT_LIMIT.as_secs()
        ),
        other => format!("waiting for the GPU: {other}"),
    }
}

/// Waits until the GPU has run the submitted work: natively by blocking (at most
/// [`GPU_WAIT_LIMIT`]), in the browser by polling between the page's tasks.
async fn wait_for(gpu: &Gpu, done: &dyn Fn() -> bool) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT_LIMIT),
        };
        gpu.device.poll(wait).map_err(wait_error)?;
        let _ = done;
        Ok(())
    }
    #[cfg(target_arch = "wasm32")]
    {
        for _ in 0..10_000 {
            gpu.device
                .poll(wgpu::PollType::Poll)
                .map_err(|e| format!("waiting for the GPU: {e}"))?;
            if done() {
                return Ok(());
            }
            NextTick {
                fired: Default::default(),
                scheduled: false,
            }
            .await;
        }
        Err("waiting for the GPU: gave up after 10,000 tasks".into())
    }
}

/// A buffer's bytes (it needs `COPY_SRC`), once the GPU has written them.
pub async fn read_buffer(gpu: &Gpu, source: &wgpu::Buffer) -> Result<Vec<u8>, String> {
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("buffer readback"),
        size: source.size(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(source, 0, &buffer, 0, source.size());
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let sink = result.clone();
    slice.map_async(wgpu::MapMode::Read, move |mapped| {
        *sink.lock().unwrap() = Some(mapped);
    });
    wait_for(gpu, &|| result.lock().unwrap().is_some()).await?;
    let mapped = result.lock().unwrap().take();
    match mapped {
        Some(Ok(())) => {}
        Some(Err(e)) => return Err(format!("reading back: {e}")),
        None => return Err("reading back: the buffer was not mapped".into()),
    }
    let bytes = slice
        .get_mapped_range()
        .map_err(|e| format!("reading back: {e}"))?
        .to_vec();
    buffer.unmap();
    Ok(bytes)
}

/// A texture's bytes in GPU memory: every mip level's blocks (texels, or 4×4 blocks for a
/// compressed format) times its layers and samples, at its format's block size. Drivers may
/// pad or keep more (not counted).
pub fn texture_bytes(texture: &wgpu::Texture) -> u64 {
    let size = texture.size();
    let layers = texture.depth_or_array_layers() * texture.sample_count();
    format_bytes(
        texture.format(),
        (size.width, size.height),
        texture.mip_level_count(),
        layers,
    )
}

/// The bytes [`texture_bytes`] counts for a texture of `format`, `size`, `levels` mip levels
/// (the full size counted as one) and `layers` (layers times samples), without making it: the
/// pack tool's byte report (3c-A step 7) uses it. Depth24Plus and Depth24PlusStencil8 have no
/// fixed size; they are counted at 4 bytes a texel, as drivers commonly store them, an estimate
/// (`DECISIONS.md`, "M4's sorting prototype, decided").
pub fn format_bytes(
    format: wgpu::TextureFormat,
    size: (u32, u32),
    levels: u32,
    layers: u32,
) -> u64 {
    let block = match format {
        wgpu::TextureFormat::Depth24Plus | wgpu::TextureFormat::Depth24PlusStencil8 => 4,
        _ => format.block_copy_size(None).unwrap_or(0) as u64,
    };
    let (bw, bh) = format.block_dimensions();
    (0..levels)
        .map(|level| {
            let w = (size.0 >> level).max(1);
            let h = (size.1 >> level).max(1);
            w.div_ceil(bw) as u64 * h.div_ceil(bh) as u64 * block * layers as u64
        })
        .sum()
}

/// The target's pixels as tightly packed sRGB RGBA bytes, top row first, once the GPU has
/// drawn them.
pub async fn read_rgba(gpu: &Gpu, target: &Target) -> Result<Vec<u8>, String> {
    read_pixels(gpu, target).await
}

/// The target's pixels in its own format (8 bytes a pixel for `Rgba16Float`), tightly packed,
/// top row first, once the GPU has drawn them.
pub async fn read_pixels(gpu: &Gpu, target: &Target) -> Result<Vec<u8>, String> {
    let (width, height) = target.size;
    let texel = target
        .texture
        .format()
        .block_copy_size(None)
        .ok_or("reading back: the format has no texel size")?;
    let row = width * texel;
    let padded = row.div_ceil(ROW_ALIGNMENT) * ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let sink = result.clone();
    slice.map_async(wgpu::MapMode::Read, move |mapped| {
        *sink.lock().unwrap() = Some(mapped);
    });
    wait_for(gpu, &|| result.lock().unwrap().is_some()).await?;
    let mapped = result.lock().unwrap().take();
    match mapped {
        Some(Ok(())) => {}
        Some(Err(e)) => return Err(format!("reading back: {e}")),
        None => return Err("reading back: the buffer was not mapped".into()),
    }
    let data = slice
        .get_mapped_range()
        .map_err(|e| format!("reading back: {e}"))?;
    let mut rgba = Vec::with_capacity((row * height) as usize);
    for y in 0..height as usize {
        let start = y * padded as usize;
        rgba.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buffer.unmap();
    Ok(rgba)
}
