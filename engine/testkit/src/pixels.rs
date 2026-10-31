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
}

impl Rasterizer {
    fn name(self) -> &'static str {
        match self {
            Rasterizer::Warp => "warp",
            Rasterizer::Lavapipe => "lavapipe",
            Rasterizer::SwiftShader => "swiftshader",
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

#[cfg(target_arch = "wasm32")]
fn write_png(_: &str, _: Rasterizer, _: (u32, u32), _: &[u8]) -> String {
    String::new()
}

/// Compares the image's hash with `rasterizer`'s golden in `goldens`. A missing golden is a
/// failure too.
pub fn check_pixels(
    test: &str,
    rasterizer: Rasterizer,
    size: (u32, u32),
    rgba: &[u8],
    goldens: &[(Rasterizer, u64)],
) -> Result<(), String> {
    let actual = pixel_hash(size, rgba);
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
            Rasterizer::SwiftShader => {
                return Err("SwiftShader runs only in the browser build".into());
            }
        };
        block_on(Gpu::new(adapter))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::{block_on, gpu};
