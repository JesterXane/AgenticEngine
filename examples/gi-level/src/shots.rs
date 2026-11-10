//! Real renders of the 3b-GI sample level, on this machine's GPU: `cargo run -p gi-level --bin
//! gi-level-shots --release [<folder>]` writes each view with GI on (settled, so bounce has arrived)
//! and off, at 1920×1080, into `target/gi-level` by default.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::wgpu;
use gi_level::level as level_scene;
use gi_level::{SIZE, STEP, VIEWPORT, gi, groups, level, load};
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

/// The views: a name, the view's centre and its zoom.
const VIEWS: [(&str, (f64, f64), f64); 5] = [
    ("overview", (-60.0, 0.0), 0.55),
    ("lantern", (-560.0, 10.0), 1.0),
    ("shaft", (-60.0, -10.0), 1.0),
    ("crystal", (610.0, 20.0), 1.0),
    ("ledge", (210.0, 30.0), 1.0),
];

/// How many frames GI settles before each still, so bounce has arrived.
const SETTLE: usize = 30;

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/gi-level".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let target = Target::new(&gpu, SIZE);
    // `gi-level-shots <folder> ladder`: one view at each level of GI's automatic ladder.
    if std::env::args().nth(2).as_deref() == Some("ladder") {
        for level in 0..=6 {
            let mut renderer = Renderer::with_samples(&gpu, 4)?;
            load(&gpu, &mut renderer)?;
            renderer.set_groups(groups())?;
            let quality = engine_render::gi::internal::gi_auto_level(level);
            renderer.set_gi(Some(gi(GiPreset::Custom(quality))))?;
            let begun = std::time::Instant::now();
            const FRAMES: usize = 8;
            for i in 0..FRAMES {
                let scene = level_scene((-60.0, -10.0), 1.0, 4.0 + i as f64 * STEP);
                let frame = scene.frame(1.0, VIEWPORT);
                renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
                block_on(read_rgba(&gpu, &target))?;
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            let path = format!("{folder}/level{level}.png");
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            let ms = begun.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
            let mib = renderer.gpu_memory().targets as f64 / (1024.0 * 1024.0);
            println!(
                "level {level}: {quality:?}, {ms:.0} ms a frame with readback, {mib:.0} MiB in targets"
            );
        }
        return Ok(());
    }
    for (with_gi, with_sky, suffix) in [
        (true, true, "gi"),
        (true, false, "gi-no-sky"),
        (false, true, "no-gi"),
    ] {
        for (name, center, zoom) in VIEWS {
            let mut renderer = Renderer::with_samples(&gpu, 4)?;
            load(&gpu, &mut renderer)?;
            renderer.set_groups(groups())?;
            renderer.set_gi(with_gi.then(|| gi(GiPreset::High)))?;
            let frames = if with_gi { SETTLE } else { 1 };
            let begun = std::time::Instant::now();
            for i in 0..frames {
                let mut scene = level(center, zoom, 4.0 + i as f64 * STEP);
                if !with_sky {
                    scene.teleport_lighting(vec![LightRange::new(-50..=50, Color::BLACK)])?;
                }
                let frame = scene.frame(1.0, VIEWPORT);
                renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
                block_on(read_rgba(&gpu, &target))?;
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            let path = format!("{folder}/{name}-{suffix}.png");
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            let ms = begun.elapsed().as_secs_f64() * 1000.0 / frames as f64;
            println!("wrote {path}, {ms:.1} ms a frame with the readback");
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::color::Color;
    use engine_render::gi::GiPreset;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::light::LightRange;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use gi_level::{SIZE, STEP, VIEWPORT, gi, groups, level, load};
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

    /// The views: a name, the view's centre and its zoom.
    const VIEWS: [(&str, (f64, f64), f64); 5] = [
        ("overview", (-60.0, 0.0), 0.55),
        ("lantern", (-560.0, 10.0), 1.0),
        ("shaft", (-60.0, -10.0), 1.0),
        ("crystal", (610.0, 20.0), 1.0),
        ("ledge", (210.0, 30.0), 1.0),
    ];

    /// How many frames GI settles before each still, so bounce has arrived.
    const SETTLE: usize = 30;

    fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/gi-level".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        for (with_gi, with_sky, suffix) in [
            (true, true, "gi"),
            (true, false, "gi-no-sky"),
            (false, true, "no-gi"),
        ] {
            for (name, center, zoom) in VIEWS {
                let mut renderer = Renderer::with_samples(&gpu, 4)?;
                load(&gpu, &mut renderer)?;
                renderer.set_groups(groups())?;
                renderer.set_gi(with_gi.then(|| gi(GiPreset::High)))?;
                let frames = if with_gi { SETTLE } else { 1 };
                let begun = std::time::Instant::now();
                for i in 0..frames {
                    let mut scene = level(center, zoom, 4.0 + i as f64 * STEP);
                    if !with_sky {
                        scene.teleport_lighting(vec![LightRange::new(-50..=50, Color::BLACK)])?;
                    }
                    let frame = scene.frame(1.0, VIEWPORT);
                    renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
                    block_on(read_rgba(&gpu, &target))?;
                }
                let rgba = block_on(read_rgba(&gpu, &target))?;
                let png = Image::new(SIZE, rgba)?.encode_png()?;
                let path = format!("{folder}/{name}-{suffix}.png");
                std::fs::write(&path, png).map_err(|e| e.to_string())?;
                let ms = begun.elapsed().as_secs_f64() * 1000.0 / frames as f64;
                println!("wrote {path}, {ms:.1} ms a frame with the readback");
            }
        }
        Ok(())
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("gi-level-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
