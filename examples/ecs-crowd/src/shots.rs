//! Real renders of the crowd, on this machine's GPU: `cargo run -p ecs-crowd --bin ecs-crowd-shots
//! --release [<folder>]` writes a still at each stage, at 1920x1080, into `target/ecs-crowd` by default,
//! then reaches the same frame on one thread and on all of them and compares them, pixel by pixel.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use ecs_crowd::draw::{
        CLEAR, CrowdView, VIEWPORT, bands_text, fixed_text, hud_text, load, set_overlay,
    };
    use ecs_crowd::{Crowd, CrowdConfig, seeded_conflict};
    use engine_ecs::world::Threads;
    use engine_host::HostClock;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use std::future::Future;

    const SIZE: (u32, u32) = (1920, 1080);

    /// A name, and the step to stop at. The frames just before each are rendered too, so the timing
    /// overlay has something to average.
    const STAGES: [(&str, u64); 4] = [
        ("1-start", 90),
        ("2-moved", 660),
        ("3-moved-more", 1260),
        ("4-far-side", 1860),
    ];

    /// How many frames are rendered before each still.
    const LEAD_IN: u64 = 20;

    /// The step both runs of the same frame stop at.
    const TWIN_STEP: u64 = 900;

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

    /// A frame's pixels, from a fresh crowd on these threads, with nothing that varies between runs drawn.
    fn twin(
        gpu: &Gpu,
        renderer: &mut Renderer,
        target: &Target,
        threads: Threads,
    ) -> Result<(Vec<u8>, u64, String), String> {
        let mut crowd = Crowd::new(CrowdConfig {
            threads,
            deterministic: true,
            ..CrowdConfig::default()
        });
        while crowd.step_number() < TWIN_STEP {
            crowd.step();
        }
        crowd.frame();
        let mut view = CrowdView::new();
        view.sync(&crowd);
        view.hide_timings();
        view.set_fixed_text(renderer, &crowd)?;
        let frame = view.scene().frame(1.0, VIEWPORT);
        renderer.render(gpu, &frame, VIEWPORT, target, CLEAR);
        let rgba = block_on(read_rgba(gpu, target))?;
        Ok((
            rgba,
            crowd.hash(),
            format!("{}\n{}", fixed_text(&crowd), bands_text(&crowd)),
        ))
    }

    fn write_png(path: &str, rgba: Vec<u8>) -> Result<(), String> {
        let png = Image::new(SIZE, rgba)?.encode_png()?;
        std::fs::write(path, png).map_err(|e| e.to_string())
    }

    fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/ecs-crowd".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;

        let mut crowd = Crowd::new(CrowdConfig::default());
        let mut view = CrowdView::new();
        println!(
            "threads {}\n\n=== the schedule\n{}",
            crowd.world().threads(),
            crowd.describe()
        );
        for (name, stop) in STAGES {
            while crowd.step_number() < stop {
                crowd.step();
                if crowd.step_number() + LEAD_IN > stop {
                    crowd.frame();
                    view.sync(&crowd);
                    view.set_text(&mut renderer, &crowd)?;
                    let frame = view.scene().frame(1.0, VIEWPORT);
                    renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
                    block_on(read_rgba(&gpu, &target))?;
                }
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{name}.png");
            write_png(&path, rgba)?;
            println!(
                "\n=== {path}\noverlay: {}\n{}\n{}",
                renderer.overlay_text().unwrap_or("none"),
                bands_text(&crowd),
                hud_text(&crowd, view.sync_ms()),
            );
        }
        println!(
            "\n=== the profiler, over the whole run\n{}",
            crowd.profile()
        );

        // The same frame, twice.
        set_overlay(&mut renderer, false)?;
        let cores = crowd.world().threads();
        drop(crowd);
        let (one, one_hash, one_text) = twin(&gpu, &mut renderer, &target, Threads::Exactly(1))?;
        let (all, all_hash, all_text) =
            twin(&gpu, &mut renderer, &target, Threads::Exactly(cores))?;
        let (one_pixels, _) = one.as_chunks::<4>();
        let (all_pixels, _) = all.as_chunks::<4>();
        let differing = one_pixels
            .iter()
            .zip(all_pixels)
            .filter(|(a, b)| a != b)
            .count();
        write_png(&format!("{folder}/5-twin-one-thread.png"), one)?;
        write_png(&format!("{folder}/6-twin-all-threads.png"), all)?;
        println!(
            "\n=== the same frame, step {TWIN_STEP}\none thread:\n{one_text}\n{cores} threads:\n{all_text}\n\
             hashes match: {}\npixels that differ: {differing} of {}",
            one_hash == all_hash,
            SIZE.0 * SIZE.1
        );
        println!("\n=== a seeded conflict\n{}", seeded_conflict());
        if one_hash != all_hash || differing != 0 {
            return Err("the two runs of the same frame differ".to_owned());
        }
        Ok(())
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ecs-crowd-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
