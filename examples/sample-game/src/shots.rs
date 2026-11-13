//! Real renders of the scripted playthrough, on this machine's GPU (`DECISIONS.md`, "ECS Phase 6, the
//! engine port": the showcase, Old scenes, new engine): `cargo run -p sample-game --bin
//! sample-game-shots --release [<folder>]` writes the drawn tests' checkpoints, as the host draws them
//! (4x MSAA, 8-bit) at 320x180, and each scaled up 4 times, pixel for pixel, for reading.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sample-game-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use sample_game::{Sim, VIEW};
    use std::future::Future;

    /// The drawn tests' checkpoints: the start, mid-jump, a spark pickup, paused, the hit-stop and
    /// the win banner.
    pub const CHECKPOINTS: [usize; 6] = [1, 30, 57, 115, 180, 415];
    const SCALE: u32 = 4;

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

    /// Each pixel repeated `SCALE` times each way.
    fn scaled(rgba: &[u8], (w, h): (u32, u32)) -> Vec<u8> {
        let mut out = Vec::with_capacity(rgba.len() * (SCALE * SCALE) as usize);
        for y in 0..h * SCALE {
            for x in 0..w * SCALE {
                let i = (((y / SCALE) * w + x / SCALE) * 4) as usize;
                out.extend_from_slice(&rgba[i..i + 4]);
            }
        }
        out
    }

    pub fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/sample-game-shots".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let size = (VIEW.0 as u32, VIEW.1 as u32);
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        renderer.set_hdr(&gpu, false)?;
        sample_game::draw::load(&gpu, &mut renderer)?;
        let frames = Sim::scripted_frames();
        let mut sim = Sim::new();
        let mut done = 0;
        let mut save = |sim: &Sim, name: &str| -> Result<(), String> {
            let target = Target::new(&gpu, size);
            let frame = scene_of(sim).frame(1.0, VIEW);
            renderer.render(&gpu, &frame, VIEW, &target, sample_game::draw::CLEAR);
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{name}.png");
            std::fs::write(&path, Image::new(size, rgba.clone())?.encode_png()?)
                .map_err(|e| e.to_string())?;
            let big = (size.0 * SCALE, size.1 * SCALE);
            let path_big = format!("{folder}/{name}-x4.png");
            std::fs::write(
                &path_big,
                Image::new(big, scaled(&rgba, size))?.encode_png()?,
            )
            .map_err(|e| e.to_string())?;
            println!("{path}");
            Ok(())
        };
        for checkpoint in CHECKPOINTS {
            while done < checkpoint {
                sim.step(&frames[done]);
                done += 1;
            }
            save(&sim, &format!("step-{checkpoint:03}"))?;
        }
        // The talking sign (3d step 10c): the player held at the sign while its line reveals,
        // drawn part-way and whole. No audio here: the line reveals at its usual rate.
        let mut sim = Sim::new();
        let mut talk = sample_game::talk::Talk::new();
        let at = (
            sample_game::talk::SIGN_AT.0 + sample_game::TILE / 2.0
                - sample_game::PLAYER_SIZE.0 / 2.0,
            sample_game::talk::SIGN_AT.1 - sample_game::PLAYER_SIZE.1,
        );
        for step in 0..=240u64 {
            sim.set_player_pos(at);
            sim.step(&frames[0]);
            sim.set_player_pos(at);
            talk.step(&mut sim, step, 1.0 / 60.0, None);
            if step == 70 || step == 240 {
                save(&sim, &format!("sign-{step:03}"))?;
            }
        }
        Ok(())
    }

    /// The scene the game keeps in step with the simulation.
    fn scene_of(sim: &Sim) -> &engine_render::scene::Scene {
        &sim.render().scene
    }
}
