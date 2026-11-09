//! What 3b-GI M8's effects cost on this machine's GPU: `cargo run -p gi-level --bin
//! gi-level-m8-times --release`. The sample level's shaft view at Medium, 1920×1080, with ambient
//! occlusion off and on in alternating rounds (so heat affects both alike), printing the median
//! GPU milliseconds of GI's read pass and of the halo passes (the outline's and glow's mask, seeds
//! and jump flood).

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::{Gpu, Target};
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use gi_level::{STEP, VIEWPORT, gi, groups, level, load};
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

/// A native tool: the web build compiles it (the check lints every target for wasm) but it has
/// no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// The median GPU milliseconds of GI's read and of the halo passes, over the settled half of 60
/// frames, with ambient occlusion at `strength`.
fn times(gpu: &Gpu, target: &Target, strength: f64) -> Result<(f64, f64), String> {
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    load(gpu, &mut renderer)?;
    let mut set = groups();
    for group in &mut set {
        group.ambient_occlusion.strength = strength;
    }
    renderer.set_groups(set)?;
    renderer.set_gi(Some(gi(GiPreset::Medium)))?;
    let (mut read, mut halos) = (Vec::new(), Vec::new());
    for i in 0..60 {
        let scene = level((-60.0, -10.0), 1.0, 4.0 + i as f64 * STEP);
        let frame = scene.frame(1.0, VIEWPORT);
        renderer.render(gpu, &frame, VIEWPORT, target, Color::BLACK);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if i < 30 {
            let _ = renderer.take_gpu_timings();
            continue;
        }
        for t in renderer.take_gpu_timings() {
            let of = |names: &[&str]| -> f64 {
                t.passes
                    .iter()
                    .filter(|(label, _)| names.contains(&label.as_str()))
                    .map(|(_, ms)| ms)
                    .sum()
            };
            read.push(of(&["gi read"]));
            halos.push(of(&["halo mask", "halo seed", "halo jfa"]));
        }
    }
    Ok((median(read), median(halos)))
}

fn run() -> Result<(), String> {
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let target = Target::new(&gpu, (1920, 1080));
    for round in 0..3 {
        let (off, halos) = times(&gpu, &target, 0.0)?;
        let (on, _) = times(&gpu, &target, 0.6)?;
        println!(
            "round {round}: gi read {off:.2} ms without AO, {on:.2} with; halo passes {halos:.2}"
        );
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
