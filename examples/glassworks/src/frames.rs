//! The glassworks' flythrough as frames, on this machine's GPU (`DECISIONS.md`, "Glassworks
//! flythrough"): `cargo run -p glassworks --bin glassworks-frames --release -- <folder> <from>
//! <to> [medium]` renders frames `from` to `to` (exclusive) of the camera path at 60 a second,
//! 1920×1080, GI at High (or Medium), into `<folder>/frame-00000.png` and on. Each run first warms
//! GI up over [`WARM_UP`] frames before `from`, so a long path renders in pieces that join. ffmpeg
//! makes the video: `ffmpeg -framerate 60 -i <folder>/frame-%05d.png -c:v libx264 -pix_fmt yuv420p
//! -crf 16 flythrough.mp4`. [`glassworks::flythrough_frames`] is the whole path's count.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use glassworks::{SIZE, VIEWPORT, flythrough_at, gi, groups, level, load};
use std::future::Future;

/// Frames rendered and dropped before a piece's first, so GI's bounce and settling have arrived.
const WARM_UP: usize = 40;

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

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "glassworks-frames <folder> <from> <to> [medium]";
    let [folder, from, to, rest @ ..] = &args[..] else {
        return Err(usage.into());
    };
    let from: usize = from.parse().map_err(|_| usage.to_string())?;
    let to: usize = to.parse().map_err(|_| usage.to_string())?;
    let preset = match rest.first().map(String::as_str) {
        Some("medium") => GiPreset::Medium,
        _ => GiPreset::High,
    };
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    let target = Target::new(&gpu, SIZE);
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    load(&gpu, &mut renderer)?;
    renderer.set_groups(groups())?;
    renderer.set_gi(Some(gi(preset)))?;
    let draw = |renderer: &mut Renderer, k: usize| {
        let (camera, time) = flythrough_at(k);
        let frame = level(camera, 1.0, time).frame(1.0, VIEWPORT);
        renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
    };
    // Warm up from before the first frame (from frame 0's own time when `from` is near the start).
    for k in from.saturating_sub(WARM_UP)..from {
        draw(&mut renderer, k);
    }
    if from < WARM_UP {
        for _ in from..WARM_UP {
            draw(&mut renderer, from);
        }
    }
    for k in from..to {
        draw(&mut renderer, k);
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let png = Image::new(SIZE, rgba)?.encode_png()?;
        let path = format!("{folder}/frame-{k:05}.png");
        std::fs::write(&path, png).map_err(|e| e.to_string())?;
    }
    println!(
        "wrote frames {from} to {} into {folder}",
        to.saturating_sub(1)
    );
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("glassworks-frames: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
