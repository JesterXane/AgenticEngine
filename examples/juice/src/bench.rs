//! Trait 17, volume of effects without a frame-time cliff (`docs/research/aaa-2d-features.md`;
//! `DECISIONS.md`, "3c plan"): `cargo run -p juice --bin juice-bench --release` draws 1, 10, 100
//! and 1,000 campfires (each 160 flames a second, glowing, with no lights) across the view on this
//! machine's GPU, and prints each count's median frame time (CPU wall clock around render and a
//! wait for the GPU, over 60 frames after 30 to warm up) against the 16.7 ms budget of 60 frames a
//! second. Native only; the WebGL2 tier is measured in a browser.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Scene, Visual};
use engine_render::transform::Transform;
use engine_render::wgpu;
use std::future::Future;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn device() -> Result<Gpu, String> {
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return block_on(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

/// A native tool: the web build compiles it but it has no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

/// The output: 1080p, as a shipped game would draw.
const SIZE: (u32, u32) = (1920, 1080);
const BUDGET_MS: f64 = 1000.0 / 60.0;

fn run() -> Result<(), String> {
    let gpu = device()?;
    println!(
        "rendering on {} at {}x{}",
        gpu.adapter.get_info().name,
        SIZE.0,
        SIZE.1
    );
    let view = juice::VIEW;
    let target = Target::new(&gpu, SIZE);
    for count in [1usize, 10, 100, 1000] {
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        let mut scene = Scene::new();
        scene.teleport_view(engine_render::scene::View::new(
            (view.0 / 2.0, view.1 / 2.0),
            1.0,
        ));
        // A grid of fires over the view, each its own emitter (its own seed).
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
        let mut times = Vec::new();
        for frame in 0..90 {
            scene.begin_step();
            scene.set_time(frame as f64 / 60.0);
            let f = scene.frame(1.0, view);
            let start = std::time::Instant::now();
            renderer.render(&gpu, &f, view, &target, Color::BLACK);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            if frame >= 30 {
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
        times.sort_by(f64::total_cmp);
        let median = times[times.len() / 2];
        let worst = times[times.len() - 1];
        println!(
            "{count:>5} emitters ({} particle slots): median {median:.2} ms, worst {worst:.2} ms, \
             {:.0}% of the budget",
            count * juice::campfire(false).slots() as usize,
            median / BUDGET_MS * 100.0
        );
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("juice-bench: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
