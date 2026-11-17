//! Track A's demo in the browser (`CLAUDE.md` rule 9: native and web renders): every shot through
//! WebGPU and through WebGL2 in the pinned Chrome on this machine's GPU, as
//! `examples/depth-demo`'s web shots are taken. Each shot is printed as
//! `SHOT <name>-<backend> data:image/png;base64,...` for a script to save, and the lint's findings
//! and the strips' steps as plain lines. It checks nothing. Run in a browser only, with the
//! feature: `cargo test -p debug-view --features debug-view --target wasm32-unknown-unknown
//! --release --test web_shots` with the WebGPU runs' webdriver settings.

#![cfg(all(target_arch = "wasm32", feature = "debug-view"))]

use engine_render::gpu::Gpu;
use engine_render::wgpu;
use engine_testkit::pixels::{base64, gpu_webgpu};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

fn log(line: &str) {
    web_sys::console::log_1(&line.into());
}

/// A WebGL2 device on whatever GPU Chrome's ANGLE gives (as `examples/depth-demo` makes it).
async fn webgl2() -> Result<Gpu, String> {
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
    Gpu::new(adapter).await
}

/// Prints every shot drawn on `gpu`, tagged `backend`.
async fn print_shots(backend: &str, gpu: Result<Gpu, String>) {
    let gpu = match gpu {
        Ok(gpu) => gpu,
        Err(e) => {
            log(&format!("{backend}: no device ({e})"));
            return;
        }
    };
    log(&format!("{backend}: {:?}", gpu.adapter.get_info()));
    let each = |name: String, rgba: Vec<u8>| -> Result<(), String> {
        let png = debug_view::png(debug_view::size_of(&name), rgba)?;
        log(&format!(
            "SHOT {name}-{backend} data:image/png;base64,{}",
            base64(&png)
        ));
        Ok(())
    };
    let notice = |n: String| log(&format!("{backend}: {n}"));
    if let Err(e) = debug_view::shots(&gpu, each, notice).await {
        log(&format!("{backend}: FAILED {e}"));
    }
}

#[wasm_bindgen_test]
async fn every_shot_on_webgpu() {
    print_shots("webgpu", gpu_webgpu().await.map(|(gpu, _)| gpu)).await;
}

#[wasm_bindgen_test]
async fn every_shot_on_webgl2() {
    print_shots("webgl2", webgl2().await).await;
}
