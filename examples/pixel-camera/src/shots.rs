//! Real renders of the pixel-camera scene on this machine's GPU (`DECISIONS.md`, "3b-C gate"):
//! `cargo run -p pixel-camera --bin pixel-camera-shots --release [<folder>]` renders the 256 by
//! 144 view at 1x to 6x and at 4.5x, with 4x MSAA, at several fractional camera positions, writes
//! the first position's render at each scale into `target/pixel-camera` by default, and prints how
//! many device pixels at each aren't one of the art's palette colours; then a 1080p window under
//! the integer fit, with bars and expanded. With `frames <n>` after
//! the folder, it writes the pan's first `n` frames at 4x instead, for ffmpeg.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_platform::viewport::{Fit, IntegerFill, fit};
use engine_render::atlas::Sampling;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use pixel_camera::{STEP, VIEW, camera_at, load, palette, scene};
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

/// The scales: every whole one from 1 to 6, then Shovel Knight's 4.5.
const SCALES: [f64; 7] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 4.5];
/// Camera positions, in art pixels: fractions of a pixel, both ways, and one whole.
const CAMERAS: [f64; 4] = [37.3, -91.65, 0.5, 12.0];

/// Renders the scene with the camera at `camera` into `target`, `VIEW` logical pixels across it.
fn render(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    camera: f64,
) -> Result<Vec<u8>, String> {
    renderer.render(
        gpu,
        &scene(camera).frame(1.0, VIEW),
        VIEW,
        target,
        Color::BLACK,
    );
    block_on(read_rgba(gpu, target))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().unwrap_or_else(|| "target/pixel-camera".into());
    let frames = match (args.next().as_deref(), args.next()) {
        (Some("frames"), Some(n)) => {
            Some(n.parse::<usize>().map_err(|e| format!("frames {n}: {e}"))?)
        }
        (None, _) => None,
        _ => return Err("after the folder: frames <n>".into()),
    };
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    let atlas = load(&gpu, &mut renderer)?;
    if let Some(frames) = frames {
        let size = ((VIEW.0 * 4.0) as u32, (VIEW.1 * 4.0) as u32);
        let target = Target::new(&gpu, size);
        for i in 0..frames {
            let rgba = render(&gpu, &mut renderer, &target, camera_at(i as f64 * STEP))?;
            let path = format!("{folder}/frame-{i:05}.png");
            std::fs::write(&path, Image::new(size, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
        }
        println!("wrote {frames} frames into {folder}");
        return Ok(());
    }
    let palette = palette()?;
    for scale in SCALES {
        let size = (
            (VIEW.0 * scale).round() as u32,
            (VIEW.1 * scale).round() as u32,
        );
        let target = Target::new(&gpu, size);
        for (k, camera) in CAMERAS.into_iter().enumerate() {
            let rgba = render(&gpu, &mut renderer, &target, camera)?;
            // How far each pixel is from its nearest palette colour, in levels on its worst channel.
            let gaps: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| {
                    palette
                        .iter()
                        .map(|c| (0..3).map(|i| c[i].abs_diff(p[i])).max().unwrap_or(0))
                        .min()
                        .unwrap_or(255)
                })
                .collect();
            let off = gaps.iter().filter(|&&g| g > 0).count();
            let worst = gaps.iter().max().copied().unwrap_or(0);
            // Every snapped sprite sits on the world's art-pixel grid, so a device column (row)
            // holds a texel edge when a whole world x (y) falls strictly inside it. Sharp-bilinear
            // blends only there.
            let (left, top) = (camera - VIEW.0 / 2.0, -VIEW.1 / 2.0);
            let edge = |start: f64, i: u32| {
                let (a, b) = (start + i as f64 / scale, start + (i + 1) as f64 / scale);
                (b - 1e-9).floor() > a.floor()
            };
            let stray = gaps
                .iter()
                .enumerate()
                .filter(|&(i, &g)| {
                    let (x, y) = (i as u32 % size.0, i as u32 / size.0);
                    g > 0 && !edge(left, x) && !edge(top, y)
                })
                .count();
            let total = (size.0 * size.1) as usize;
            println!(
                "{scale}x ({}x{}), camera {camera}: {off} of {total} pixels off the palette ({:.3}%), the furthest by {worst} levels; {stray} away from a texel edge",
                size.0,
                size.1,
                off as f64 * 100.0 / total as f64
            );
            if k == 0 {
                let path = format!("{folder}/scale-{scale}x.png");
                std::fs::write(&path, Image::new(size, rgba)?.encode_png()?)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    // A 1080p window under the integer fit (`DECISIONS.md`, "3b-C step 1"): the view drawn at the
    // fit's whole scale, placed in its rectangle on a black surface, with bars and expanded.
    let surface = (1920u32, 1080u32);
    for (name, fill) in [("bars", IntegerFill::Bars), ("expand", IntegerFill::Expand)] {
        let fitted = fit(
            Fit::Integer {
                width: VIEW.0,
                height: VIEW.1,
                fill,
            },
            surface.0,
            surface.1,
        );
        let (r, view) = (fitted.rect, (fitted.width, fitted.height));
        let target = Target::new(&gpu, (r.width, r.height));
        renderer.render(
            &gpu,
            &scene(CAMERAS[0]).frame(1.0, view),
            view,
            &target,
            Color::BLACK,
        );
        let drawn = block_on(read_rgba(&gpu, &target))?;
        let mut rgba = vec![0u8; (surface.0 * surface.1 * 4) as usize];
        for i in 0..surface.0 * surface.1 {
            rgba[i as usize * 4 + 3] = 255;
        }
        for y in 0..r.height {
            let from = (y * r.width * 4) as usize;
            let to = (((r.y + y) * surface.0 + r.x) * 4) as usize;
            let row = (r.width * 4) as usize;
            rgba[to..to + row].copy_from_slice(&drawn[from..from + row]);
        }
        let path = format!("{folder}/window-1080p-{name}.png");
        std::fs::write(&path, Image::new(surface, rgba)?.encode_png()?)
            .map_err(|e| e.to_string())?;
        println!(
            "{path}: {}x at ({}, {}), {}x{} drawn, a {}x{} view",
            fitted.display_scale, r.x, r.y, r.width, r.height, view.0, view.1
        );
    }
    // The same 4.5x view with the atlas sampled linearly, for comparison with sharp-bilinear.
    renderer.set_atlas_sampling(&gpu, atlas, Sampling::Linear);
    let size = ((VIEW.0 * 4.5) as u32, (VIEW.1 * 4.5) as u32);
    let target = Target::new(&gpu, size);
    let rgba = render(&gpu, &mut renderer, &target, CAMERAS[0])?;
    let path = format!("{folder}/scale-4.5x-linear.png");
    std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
    println!("{path}");
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pixel-camera-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
