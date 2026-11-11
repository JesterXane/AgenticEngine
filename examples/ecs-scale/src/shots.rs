//! Real renders of each scene at each size, on this machine's GPU: `cargo run -p ecs-scale --bin
//! ecs-scale-shots --release [<folder>] [--only <stem>]` writes `<scene>-<size>.png`, with the ECS's share
//! measured on a second run with the work off.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use ecs_scale::draw::{CLEAR, ScaleView, VIEWPORT, caption, load};
    use ecs_scale::show::{Show, share_frames, share_of, stage_name, stages};
    use engine_host::HostClock;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use std::future::Future;

    const SIZE: (u32, u32) = (1920, 1080);
    /// Frames drawn before each still, so the overlay has something to average.
    const LEAD_IN: u64 = 10;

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

    fn run() -> Result<(), String> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let folder = args
            .first()
            .filter(|a| !a.starts_with("--"))
            .cloned()
            .unwrap_or_else(|| "target/ecs-scale".into());
        let only = args
            .iter()
            .position(|a| a == "--only")
            .and_then(|at| args.get(at + 1))
            .cloned();
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;
        for (scene, size, frames) in stages() {
            let stem = stage_name(scene, size);
            if only.as_deref().is_some_and(|o| o != stem) {
                continue;
            }
            eprintln!("{stem}: building");
            // The share first, so its world is gone before the drawn one is built: at 1M a village is GBs.
            let frames_timed = share_frames(scene);
            let share = share_of(scene, size, frames_timed);
            let mut show = Show::new(scene, size);
            show.share = Some((share, frames_timed));
            let mut view = ScaleView::new();
            while show.frames() < frames {
                show.advance();
                if show.frames() + LEAD_IN > frames {
                    let (dots, reach) = show.dots();
                    view.sync(scene, &dots, reach);
                    let panel = show.panel();
                    view.set_text(&mut renderer, scene, &caption(&show), &panel)?;
                    let frame = view.scene().frame(1.0, VIEWPORT);
                    renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
                    block_on(read_rgba(&gpu, &target))?;
                }
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{stem}.png");
            std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!(
                "\n=== {path}\noverlay: {}\n{}\n{}",
                renderer.overlay_text().unwrap_or("none"),
                caption(&show),
                show.panel()
            );
        }
        Ok(())
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ecs-scale-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
