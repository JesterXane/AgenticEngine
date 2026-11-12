//! Trait 17 on the WebGL2 tier (`docs/research/aaa-2d-features.md`, "Volume of effects without a
//! frame-time cliff"; 3c's gate): the native `juice-bench`'s 1, 10, 100 and 1,000 campfires at
//! 1920x1080 with 4x MSAA, drawn through WebGL2 in the pinned Chrome on this machine's GPU (Chrome
//! started without SwiftShader, as the WebGPU browser runs are): 600 frames after 30 to warm up,
//! timed from a wait for the GPU before them to one after (a wait reads one texel back; a wait
//! a frame costs about 170 ms in Chrome, whatever is drawn). It prints each count's mean frame
//! time against the 16.7 ms budget; it checks
//! nothing else. Run in a browser only: `cargo test -p juice --target wasm32-unknown-unknown
//! --release --test web_bench` with the WebGPU runs' webdriver settings.

#![cfg(target_arch = "wasm32")]

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_buffer};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Scene, View, Visual};
use engine_render::transform::Transform;
use engine_render::wgpu;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

const SIZE: (u32, u32) = (1920, 1080);
const BUDGET_MS: f64 = 1000.0 / 60.0;

/// A WebGL2 device on whatever GPU Chrome's ANGLE gives (its name is printed).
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

/// Waits for the GPU to finish what came before: one texel of the target copied out and read.
async fn finish(gpu: &Gpu, target: &Target, texel: &wgpu::Buffer) -> Result<(), String> {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: texel,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(1),
            },
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    read_buffer(gpu, texel).await.map(|_| ())
}

#[wasm_bindgen_test]
async fn trait_17_on_webgl2() {
    let gpu = webgl2().await.expect("a WebGL2 device");
    let info = gpu.adapter.get_info();
    web_sys::console::log_1(&format!("WebGL2 on {} ({})", info.name, info.driver).into());
    let view = juice::VIEW;
    let target = Target::new(&gpu, SIZE);
    let texel = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("one texel"),
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    for count in [1usize, 10, 100, 1000] {
        let mut renderer = Renderer::with_samples(&gpu, 4).expect("a renderer");
        let mut scene = Scene::new();
        scene.teleport_view(View::new((view.0 / 2.0, view.1 / 2.0), 1.0));
        let side = (count as f64).sqrt().ceil() as usize;
        for k in 0..count {
            let (i, j) = (k % side, k / side);
            let at = Transform::at(
                view.0 * (i as f64 + 0.5) / side as f64,
                view.1 * (j as f64 + 0.8) / side as f64,
            );
            let fire = engine_render::particles::Emitter {
                seed: 0xbe0c_0000 + k as u32,
                ..juice::campfire(false)
            };
            scene.add(Pass::World, None, 0, Visual::Particles(fire), at);
        }
        let mut start = 0.0;
        for frame in 0..630 {
            if frame == 30 {
                finish(&gpu, &target, &texel)
                    .await
                    .expect("the warm-up finished");
                start = js_sys::Date::now();
            }
            scene.begin_step();
            scene.set_time(frame as f64 / 60.0);
            let f = scene.frame(1.0, view);
            renderer.render(&gpu, &f, view, &target, Color::BLACK);
        }
        // One wait at the end: 600 frames queued and drawn, then the GPU done with them.
        finish(&gpu, &target, &texel)
            .await
            .expect("the frames finished");
        let total = js_sys::Date::now() - start;
        // A wait with nothing new to draw: what the one wait adds to the total.
        let idle = js_sys::Date::now();
        finish(&gpu, &target, &texel).await.expect("an idle wait");
        let idle = js_sys::Date::now() - idle;
        let mean = total / 600.0;
        let net = (total - idle).max(0.0) / 600.0;
        web_sys::console::log_1(
            &format!(
                "{count:>5} emitters: {mean:.2} ms a frame with the wait, {net:.2} ms without (an \
                 idle wait took {idle:.0} ms); {:.0}% of the budget",
                net / BUDGET_MS * 100.0
            )
            .into(),
        );
    }
}
