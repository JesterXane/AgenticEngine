//! Real renders of the swarm, on this machine's GPU: `cargo run -p ecs-swarm --bin ecs-swarm-shots
//! --release [<folder>]` writes a still at each stage of the script, at 1920×1080, into
//! `target/ecs-swarm` by default, and prints what each stage measured.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use ecs_swarm::draw::{CLEAR, SwarmView, VIEWPORT, hud_text, load};
    use ecs_swarm::{Swarm, SwarmConfig};
    use engine_host::HostClock;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use std::future::Future;

    const SIZE: (u32, u32) = (1920, 1080);

    /// A name, and the step to stop at. The frames just before each are rendered too, so the timing
    /// overlay has something to average.
    const STAGES: [(&str, u64); 6] = [
        ("1-spawning", 60),
        ("2-full", 240),
        ("3-holding", 470),
        ("4-draining", 560),
        ("5-low", 700),
        ("6-regrown", 880),
    ];

    /// How many frames are rendered before each still.
    const LEAD_IN: u64 = 30;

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
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/ecs-swarm".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let samples: u32 = std::env::var("SWARM_SAMPLES")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let mut renderer = Renderer::with_samples(&gpu, samples)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;

        let mut swarm = Swarm::new(SwarmConfig::default());
        let mut view = SwarmView::new();
        for (name, stop) in STAGES {
            let (mut step_total, mut steps) = (0.0, 0u32);
            while swarm.step_number() < stop {
                swarm.step();
                step_total += swarm.report().step_ms;
                steps += 1;
                if swarm.step_number() + LEAD_IN > stop {
                    view.sync(&mut swarm);
                    view.set_hud(&mut renderer, &swarm)?;
                    let frame = view.scene().frame(1.0, VIEWPORT);
                    renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
                    block_on(read_rgba(&gpu, &target))?;
                }
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            let path = format!("{folder}/{name}.png");
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            println!(
                "\n=== {path}\nmean ecs step {:.2} ms over {steps} steps; overlay: {}\n{}",
                step_total / f64::from(steps.max(1)),
                renderer.overlay_text().unwrap_or("none"),
                hud_text(&swarm),
            );
        }
        Ok(())
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ecs-swarm-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
