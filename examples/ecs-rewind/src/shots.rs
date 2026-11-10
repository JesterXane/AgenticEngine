//! Real renders of the market, on this machine's GPU: `cargo run -p ecs-rewind --bin ecs-rewind-shots
//! --release [<folder>]` writes a still at each stage, at 1920x1080, into `target/ecs-rewind` by default.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use ecs_rewind::draw::{CLEAR, RewindView, VIEWPORT, caption, load, panel};
    use ecs_rewind::{Market, STAGES};
    use engine_host::HostClock;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use std::future::Future;

    const SIZE: (u32, u32) = (1920, 1080);

    /// How many frames are rendered before each still, so the timing overlay has something to average.
    const LEAD_IN: u64 = 20;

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

    fn write_png(path: &str, rgba: Vec<u8>) -> Result<(), String> {
        let png = Image::new(SIZE, rgba)?.encode_png()?;
        std::fs::write(path, png).map_err(|e| e.to_string())
    }

    fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/ecs-rewind".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;
        let mut market = Market::new();
        let mut view = RewindView::new();
        for (name, stop) in STAGES {
            while market.tick() < stop {
                market.advance();
                if market.tick() + LEAD_IN > stop {
                    view.sync(&market);
                    view.set_text(&mut renderer, &market)?;
                    let frame = view.scene().frame(1.0, VIEWPORT);
                    renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
                    block_on(read_rgba(&gpu, &target))?;
                }
            }
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{name}.png");
            write_png(&path, rgba)?;
            println!(
                "
=== {path}
overlay: {}
{}
{}",
                renderer.overlay_text().unwrap_or("none"),
                caption(&market),
                {
                    let (title, body) = panel(&market);
                    format!(
                        "{title}
{body}"
                    )
                },
            );
        }
        Ok(())
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("ecs-rewind-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
