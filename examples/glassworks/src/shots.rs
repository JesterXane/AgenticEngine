//! Real renders of the glassworks' held views, on this machine's GPU: `cargo run -p glassworks
//! --bin glassworks-shots --release [<folder>] [medium]` writes each screen's view with GI on
//! (settled, so bounce has arrived) and off, at 1920×1080, into `target/glassworks` by default, and
//! prints GI's median GPU milliseconds at each view (High, or Medium with `medium`). A third
//! argument, `occlusion`, `light` or `field`, draws that GI debug view instead (`none` for the plain
//! render); a fourth, a world x, centres every view there instead of on its screen. With
//! `GLASSWORKS_PASSES` set, it also prints each GI pass's median milliseconds.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use glassworks::{
    SCREEN_NAMES, SIZE, STEP, VIEWPORT, camera_at, gi, groups, hold_time, level, load,
};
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

/// How many frames GI settles before each still, so bounce has arrived; the later half's GI times
/// make the median.
const SETTLE: usize = 40;

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/glassworks".into());
    let preset = if std::env::args().nth(2).as_deref() == Some("medium") {
        GiPreset::Medium
    } else {
        GiPreset::High
    };
    let debug = match std::env::args().nth(3).as_deref() {
        Some("occlusion") => Some(engine_render::gi::GiDebug::Occlusion),
        Some("light") => Some(engine_render::gi::GiDebug::LightOnly),
        Some("field") => Some(engine_render::gi::GiDebug::DistanceField),
        _ => None,
    };
    let centre = match std::env::args().nth(4) {
        Some(x) => Some(x.parse::<f64>().map_err(|e| format!("centre {x}: {e}"))?),
        None => None,
    };
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}, {preset:?}", gpu.adapter.get_info().name);
    let target = Target::new(&gpu, SIZE);
    for with_gi in [true, false] {
        for (k, name) in SCREEN_NAMES.iter().enumerate() {
            let mut renderer = Renderer::with_samples(&gpu, 4)?;
            load(&gpu, &mut renderer)?;
            renderer.set_groups(groups())?;
            renderer.set_gi(with_gi.then(|| gi(preset)))?;
            renderer.set_gi_debug(debug.filter(|_| with_gi));
            let at = hold_time(k);
            let frames = if with_gi { SETTLE } else { 1 };
            let mut times = Vec::new();
            let mut passes: Vec<(String, Vec<f64>)> = Vec::new();
            for i in 0..frames {
                let time = at - (frames - 1 - i) as f64 * STEP;
                let camera = centre.map_or(camera_at(at), |x| (x, 0.0));
                let scene = level(camera, 1.0, time);
                let frame = scene.frame(1.0, VIEWPORT);
                renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
                let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                for t in renderer.take_gpu_timings() {
                    if i >= frames / 2 {
                        for (label, ms) in t.passes.iter().filter(|(l, _)| l.starts_with("gi ")) {
                            match passes.iter_mut().find(|(l, _)| l == label) {
                                Some((_, all)) => all.push(*ms),
                                None => passes.push((label.clone(), vec![*ms])),
                            }
                        }
                        times.push(
                            t.passes
                                .iter()
                                .filter(|(label, _)| label.starts_with("gi "))
                                .map(|(_, ms)| ms)
                                .sum(),
                        );
                    }
                }
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            let suffix = if with_gi { "gi" } else { "no-gi" };
            let path = format!("{folder}/{}-{suffix}.png", name.replace(' ', "-"));
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            if with_gi {
                // The mean too: with upper levels marching every other frame, frames alternate.
                let mean = times.iter().sum::<f64>() / times.len().max(1) as f64;
                println!(
                    "wrote {path}: GI {:.2} ms (median GPU), {mean:.2} ms (mean)",
                    median(times)
                );
                if std::env::var_os("GLASSWORKS_PASSES").is_some() {
                    let mut each: Vec<(String, f64)> = passes
                        .into_iter()
                        .map(|(label, all)| (label, median(all)))
                        .collect();
                    each.sort_by(|a, b| b.1.total_cmp(&a.1));
                    for (label, ms) in each {
                        println!("    {ms:7.2} ms  {label}");
                    }
                }
            } else {
                println!("wrote {path}");
            }
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("glassworks-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
