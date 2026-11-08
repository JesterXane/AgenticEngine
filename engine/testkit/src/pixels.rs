//! Pixel goldens (`DECISIONS.md`, "Render foundation (Phase 3a)" and "Pixel test tools").
//!
//! A test renders offscreen on a pinned software rasterizer, reads the pixels back and compares
//! their hash with a golden recorded for that rasterizer: WARP 1.0.20 and Mesa 26.1.3's
//! lavapipe natively (installed by `cargo xtask fetch-tools`), SwiftShader in headless Chrome.
//! Software rasterizers are deterministic, so goldens are exact; different rasterizers draw
//! edges differently, so each has its own golden. A missing golden fails, like a wrong one,
//! and natively the rendered image is written as a PNG under `target/pixel-failures/` for
//! review.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_render::gpu::{Gpu, TARGET_FORMAT, Target};
use engine_render::wgpu;
use std::path::PathBuf;

/// The pinned WARP version; `cargo xtask fetch-tools` installs the same (xtask checks).
pub const WARP_VERSION: &str = "1.0.20";
/// The pinned Mesa (lavapipe) version.
pub const MESA_VERSION: &str = "26.1.3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rasterizer {
    /// Microsoft's WARP through D3D12 (native, Windows).
    Warp,
    /// Mesa's lavapipe through Vulkan (native).
    Lavapipe,
    /// SwiftShader through WebGL2 in headless Chrome.
    SwiftShader,
    /// The development GPU through WebGPU in headless Chrome: the browser reports its vendor
    /// and architecture as [`WEBGPU_PIN`] (`DECISIONS.md`, "3b-P step 1, pinning WebGPU
    /// goldens").
    WebGpu,
    /// Any other WebGPU adapter: its goldens are skipped with a notice.
    WebGpuUnpinned,
}

/// The browser's report (`GPUAdapterInfo` vendor and architecture) of the GPU WebGPU goldens
/// are recorded on.
pub const WEBGPU_PIN: (&str, &str) = ("intel", "xe-lpg");

/// [`Rasterizer::WebGpu`] for the pinned vendor and architecture, else
/// [`Rasterizer::WebGpuUnpinned`].
pub fn webgpu_rasterizer(vendor: &str, architecture: &str) -> Rasterizer {
    if (vendor, architecture) == WEBGPU_PIN {
        Rasterizer::WebGpu
    } else {
        Rasterizer::WebGpuUnpinned
    }
}

/// Whether the browser tests were built to run on WebGPU on the machine's own GPU (`cargo xtask
/// check`'s "test wasm WebGPU" step builds them with `ENGINE_BROWSER_GPU=webgpu`) rather than on
/// SwiftShader's WebGL2.
pub fn browser_webgpu() -> bool {
    option_env!("ENGINE_BROWSER_GPU") == Some("webgpu")
}

impl Rasterizer {
    fn name(self) -> &'static str {
        match self {
            Rasterizer::Warp => "warp",
            Rasterizer::Lavapipe => "lavapipe",
            Rasterizer::SwiftShader => "swiftshader",
            Rasterizer::WebGpu => "webgpu",
            Rasterizer::WebGpuUnpinned => "webgpu-unpinned",
        }
    }
}

/// XXH3-64 of the image's width, height and RGBA bytes.
pub fn pixel_hash(size: (u32, u32), rgba: &[u8]) -> u64 {
    let mut hasher = StateHasher::new();
    size.0.hash_state(&mut hasher);
    size.1.hash_state(&mut hasher);
    hasher.write_bytes(rgba);
    hasher.finish()
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Where a failing test's image is written.
pub fn failure_path(test: &str, rasterizer: Rasterizer) -> PathBuf {
    repo_root()
        .join("target/pixel-failures")
        .join(format!("{test}-{}.png", rasterizer.name()))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_png(test: &str, rasterizer: Rasterizer, size: (u32, u32), rgba: &[u8]) -> String {
    let path = failure_path(test, rasterizer);
    let written = (|| -> Result<(), String> {
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size.0, size.1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())
    })();
    match written {
        Ok(()) => format!("; image written to {}", path.display()),
        Err(e) => format!("; could not write {}: {e}", path.display()),
    }
}

/// In the browser there's no file to write: the image goes into the message as a PNG data URL,
/// which a script can save from the test output.
#[cfg(target_arch = "wasm32")]
fn write_png(_: &str, _: Rasterizer, size: (u32, u32), rgba: &[u8]) -> String {
    let png = engine_render::image::Image::new(size, rgba.to_vec()).and_then(|i| i.encode_png());
    match png {
        Ok(png) => format!("; image: data:image/png;base64,{}", base64(&png)),
        Err(e) => format!("; could not encode the image: {e}"),
    }
}

/// Standard base64 (RFC 4648), padded.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Prints a line the test output keeps.
fn notice(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&message.into());
}

/// Compares the image's hash with `rasterizer`'s golden in `goldens`. A missing golden is a
/// failure too, except on an unpinned WebGPU adapter, which skips goldens with a notice.
pub fn check_pixels(
    test: &str,
    rasterizer: Rasterizer,
    size: (u32, u32),
    rgba: &[u8],
    goldens: &[(Rasterizer, u64)],
) -> Result<(), String> {
    check_preview(test, rasterizer, size, rgba, rgba, goldens)
}

/// [`check_pixels`] for pixels that aren't 8-bit RGBA (a float target's bytes): `bytes` are
/// hashed, and a failure's image is `preview`, the same pixels as 8-bit sRGB RGBA.
pub fn check_preview(
    test: &str,
    rasterizer: Rasterizer,
    size: (u32, u32),
    bytes: &[u8],
    preview: &[u8],
    goldens: &[(Rasterizer, u64)],
) -> Result<(), String> {
    let rgba = preview;
    let actual = pixel_hash(size, bytes);
    if rasterizer == Rasterizer::WebGpuUnpinned {
        notice(&format!(
            "{test}: WebGPU goldens skipped, the adapter isn't {WEBGPU_PIN:?} (got {actual:#018x})"
        ));
        return Ok(());
    }
    let golden = goldens.iter().find(|(r, _)| *r == rasterizer).map(|g| g.1);
    match golden {
        Some(expected) if expected == actual => Ok(()),
        Some(expected) => Err(format!(
            "{test} on {}: expected {expected:#018x}, got {actual:#018x}{}",
            rasterizer.name(),
            write_png(test, rasterizer, size, rgba)
        )),
        None => Err(format!(
            "{test} on {}: no golden; got {actual:#018x}{}",
            rasterizer.name(),
            write_png(test, rasterizer, size, rgba)
        )),
    }
}

/// [`check_pixels`], panicking on failure.
pub fn assert_pixels(
    test: &str,
    rasterizer: Rasterizer,
    size: (u32, u32),
    rgba: &[u8],
    goldens: &[(Rasterizer, u64)],
) {
    if let Err(error) = check_pixels(test, rasterizer, size, rgba, goldens) {
        panic!("{error}");
    }
}

/// Sanity checks on a test-triangle image, so a golden is never recorded from a blank or
/// garbled render: the corners stay black, the middle is colored and opaque.
pub fn check_test_triangle(size: (u32, u32), rgba: &[u8]) -> Result<(), String> {
    let pixel = |x: u32, y: u32| {
        let i = ((y * size.0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    let (w, h) = size;
    for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
        if pixel(x, y) != [0, 0, 0, 255] {
            return Err(format!("corner ({x}, {y}) is {:?}, not black", pixel(x, y)));
        }
    }
    let middle = pixel(w / 2, h / 2);
    if middle[3] != 255 || middle[..3].iter().all(|&c| c == 0) {
        return Err(format!("the middle is {middle:?}, not colored"));
    }
    Ok(())
}

/// Draws one triangle with red, green and blue corners into `target`: a fixed scene for
/// checking that rasterizers and goldens work, before the engine has its own pipelines.
pub fn draw_test_triangle(gpu: &Gpu, target: &Target) {
    let shader = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test triangle"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
            struct Out { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32> };
            @vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
                var p = array<vec2<f32>, 3>(vec2(-0.8, -0.7), vec2(0.9, -0.5), vec2(-0.1, 0.85));
                var c = array<vec4<f32>, 3>(vec4(1.0, 0.0, 0.0, 1.0), vec4(0.0, 1.0, 0.0, 1.0), vec4(0.0, 0.0, 1.0, 1.0));
                var out: Out;
                out.position = vec4(p[i], 0.0, 1.0);
                out.color = c[i];
                return out;
            }
            @fragment fn fs(in: Out) -> @location(0) vec4<f32> { return in.color; }
            "#
            .into(),
        ),
    });
    let pipeline = gpu
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("test triangle"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(TARGET_FORMAT.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test triangle"),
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
        pass.set_pipeline(&pipeline);
        pass.draw(0..3, 0..1);
    }
    gpu.queue.submit([encoder.finish()]);
}

/// A device on the machine's own GPU through the browser's WebGPU, and its rasterizer: pinned
/// ([`Rasterizer::WebGpu`]) when the browser reports [`WEBGPU_PIN`].
#[cfg(target_arch = "wasm32")]
pub async fn gpu_webgpu() -> Result<(Gpu, Rasterizer), String> {
    use wasm_bindgen::JsCast;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no WebGPU adapter: {e}"))?;
    // wgpu's adapter info is empty on the browser backend; the browser's own is asked for.
    let navigator = web_sys::window().ok_or("no window")?.navigator();
    let gpu = js_sys::Reflect::get(&navigator, &"gpu".into()).map_err(|e| format!("{e:?}"))?;
    let request = js_sys::Reflect::get(&gpu, &"requestAdapter".into())
        .map_err(|e| format!("{e:?}"))?
        .dyn_into::<js_sys::Function>()
        .map_err(|e| format!("{e:?}"))?;
    let options = js_sys::Object::new();
    js_sys::Reflect::set(
        &options,
        &"powerPreference".into(),
        &"high-performance".into(),
    )
    .map_err(|e| format!("{e:?}"))?;
    let promise = request
        .call1(&gpu, &options)
        .map_err(|e| format!("{e:?}"))?
        .dyn_into::<js_sys::Promise>()
        .map_err(|e| format!("{e:?}"))?;
    let browser_adapter = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|e| format!("{e:?}"))?;
    let info =
        js_sys::Reflect::get(&browser_adapter, &"info".into()).map_err(|e| format!("{e:?}"))?;
    let field = |name: &str| {
        js_sys::Reflect::get(&info, &name.into())
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default()
    };
    let rasterizer = webgpu_rasterizer(&field("vendor"), &field("architecture"));
    Ok((Gpu::new(adapter).await?, rasterizer))
}

/// The browser tests' device: SwiftShader's WebGL2 by default, or the machine's GPU through
/// WebGPU when built for it ([`browser_webgpu`]).
#[cfg(target_arch = "wasm32")]
pub async fn browser_gpu() -> Result<(Gpu, Rasterizer), String> {
    if browser_webgpu() {
        gpu_webgpu().await
    } else {
        Ok((gpu_swiftshader().await?, Rasterizer::SwiftShader))
    }
}

/// A device on SwiftShader's WebGL2, through an offscreen canvas (a WebGL2 adapter needs a
/// canvas even when nothing is presented). Chrome runs SwiftShader when started with
/// `--enable-unsafe-swiftshader --use-angle=swiftshader`, as `cargo xtask check` does.
#[cfg(target_arch = "wasm32")]
pub async fn gpu_swiftshader() -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::GL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let canvas = web_sys::OffscreenCanvas::new(1, 1).map_err(|e| format!("{e:?}"))?;
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
        .map_err(|e| format!("no WebGL2 surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no WebGL2 adapter: {e}"))?;
    let info = adapter.get_info();
    if !info.name.contains("SwiftShader") {
        return Err(format!(
            "expected SwiftShader, got {:?} ({}); is Chrome started with --use-angle=swiftshader?",
            info.name, info.driver
        ));
    }
    Gpu::new(adapter).await
}

/// The native rasterizers `spec` names, comma-separated ("warp", "lavapipe"); both when it's
/// unset or empty (`DECISIONS.md`, "Test speed": `cargo xtask test` runs each native GPU test once
/// per rasterizer through `ENGINE_RASTERIZERS`).
pub fn rasterizers_named(spec: Option<&str>) -> Result<Vec<Rasterizer>, String> {
    let spec = spec.unwrap_or("").trim();
    if spec.is_empty() {
        return Ok(vec![Rasterizer::Warp, Rasterizer::Lavapipe]);
    }
    spec.split(',')
        .map(|name| match name.trim() {
            "warp" => Ok(Rasterizer::Warp),
            "lavapipe" => Ok(Rasterizer::Lavapipe),
            other => Err(format!(
                "ENGINE_RASTERIZERS names \"{other}\"; the native ones are warp and lavapipe"
            )),
        })
        .collect()
}

/// The native rasterizers this run's tests draw on: `ENGINE_RASTERIZERS`, else both.
#[cfg(not(target_arch = "wasm32"))]
pub fn native_rasterizers() -> Vec<Rasterizer> {
    let spec = std::env::var("ENGINE_RASTERIZERS").ok();
    rasterizers_named(spec.as_deref()).unwrap_or_else(|e| panic!("{e}"))
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{MESA_VERSION, Rasterizer, WARP_VERSION, repo_root};
    use engine_render::gpu::Gpu;
    use engine_render::wgpu;
    use std::sync::OnceLock;

    const FETCH: &str = "run `cargo xtask fetch-tools`";

    /// Runs a future that completes without waiting on anything outside this thread, as
    /// wgpu's native adapter and device requests do.
    pub fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
            std::thread::yield_now();
        }
    }

    /// Puts the pinned WARP next to the running test binary, where D3D12 loads it from in
    /// place of Windows' own copy (as wgpu's CI does).
    fn install_warp() -> Result<(), String> {
        static DONE: OnceLock<Result<(), String>> = OnceLock::new();
        DONE.get_or_init(|| {
            let source = repo_root()
                .join("tools/warp")
                .join(WARP_VERSION)
                .join("d3d10warp.dll");
            if !source.is_file() {
                return Err(format!("WARP {WARP_VERSION} is not installed: {FETCH}"));
            }
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let dest = exe.parent().unwrap().join("d3d10warp.dll");
            let size = |p: &std::path::Path| std::fs::metadata(p).map(|m| m.len()).ok();
            if size(&dest) != size(&source) {
                let temp = dest.with_extension(format!("{}.tmp", std::process::id()));
                std::fs::copy(&source, &temp).map_err(|e| e.to_string())?;
                std::fs::rename(&temp, &dest).map_err(|e| e.to_string())?;
            }
            Ok(())
        })
        .clone()
    }

    /// Points the Vulkan loader at the pinned lavapipe only, before any instance exists.
    fn install_lavapipe() -> Result<(), String> {
        static DONE: OnceLock<Result<(), String>> = OnceLock::new();
        DONE.get_or_init(|| {
            let icd = repo_root()
                .join("tools/mesa")
                .join(MESA_VERSION)
                .join("lvp_icd.x86_64.json");
            if !icd.is_file() {
                return Err(format!("Mesa {MESA_VERSION} is not installed: {FETCH}"));
            }
            let icd = std::fs::canonicalize(&icd).map_err(|e| e.to_string())?;
            // SAFETY: set once, before this process creates any Vulkan instance; on Windows,
            // where lavapipe comes from tools/, the environment functions are thread-safe.
            unsafe { std::env::set_var("VK_DRIVER_FILES", icd) };
            Ok(())
        })
        .clone()
    }

    fn adapter(
        backends: wgpu::Backends,
        wanted: &str,
        is_it: impl Fn(&wgpu::AdapterInfo) -> bool,
    ) -> Result<wgpu::Adapter, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = block_on(instance.enumerate_adapters(backends));
        let found: Vec<String> = adapters
            .iter()
            .map(|a| {
                let i = a.get_info();
                format!("{} ({} {})", i.name, i.driver, i.driver_info)
            })
            .collect();
        adapters
            .into_iter()
            .find(|a| is_it(&a.get_info()))
            .ok_or_else(|| format!("{wanted} not found among {found:?}: {FETCH}"))
    }

    /// A device on the pinned `rasterizer`, checked by its reported version.
    pub fn gpu(rasterizer: Rasterizer) -> Result<Gpu, String> {
        let adapter = match rasterizer {
            Rasterizer::Warp => {
                install_warp()?;
                let version = format!("{WARP_VERSION}.0");
                adapter(wgpu::Backends::DX12, &format!("WARP {WARP_VERSION}"), |i| {
                    i.name == "Microsoft Basic Render Driver" && i.driver == version
                })?
            }
            Rasterizer::Lavapipe => {
                install_lavapipe()?;
                let mesa = format!("Mesa {MESA_VERSION}");
                adapter(wgpu::Backends::VULKAN, &format!("lavapipe ({mesa})"), |i| {
                    i.device_type == wgpu::DeviceType::Cpu && i.driver_info.contains(&mesa)
                })?
            }
            Rasterizer::SwiftShader | Rasterizer::WebGpu | Rasterizer::WebGpuUnpinned => {
                return Err(format!("{rasterizer:?} runs only in the browser build"));
            }
        };
        block_on(Gpu::new(adapter))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{block_on, gpu};
