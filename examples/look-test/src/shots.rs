//! Real renders of the look test's diorama (the camera held still at the golden moment) and its grid,
//! on this machine's GPU, drawn as its gate test draws them: `cargo run -p look-test --bin
//! look-test-shots --release [<folder>]`. ECS Phase 6's showcase renders these before and after
//! the renderer's nodes became `NodeId`s, to show no pixel changed (`DECISIONS.md`, "ECS Phase 6,
//! the engine port").

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("look-test-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::color::Color;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::View;
    use engine_render::wgpu;
    use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, camera_x, diorama, diorama_groups};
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

    fn write(path: &str, rgba: Vec<u8>) -> Result<(), String> {
        std::fs::write(path, Image::new(SIZE, rgba)?.encode_png()?).map_err(|e| e.to_string())
    }

    pub fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/look-test-shots".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        look_test::load(&gpu, &mut renderer)?;

        renderer.set_groups(diorama_groups())?;
        let target = Target::new(&gpu, SIZE);
        let mut scene = diorama(GOLDEN_TIME);
        scene.teleport_view(View::new((camera_x(GOLDEN_TIME), 0.0), 1.0));
        renderer.render(&gpu, &scene.frame(1.0, VIEWPORT), VIEWPORT, &target, Color::BLACK);
        write(&format!("{folder}/diorama.png"), block_on(read_rgba(&gpu, &target))?)?;

        let target = Target::new(&gpu, SIZE);
        look_test::grid::render(&gpu, &mut renderer, &target, GOLDEN_TIME)?;
        write(&format!("{folder}/grid.png"), block_on(read_rgba(&gpu, &target))?)?;
        println!("{folder}/diorama.png, {folder}/grid.png");
        Ok(())
    }
}
