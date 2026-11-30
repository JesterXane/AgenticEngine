//! Real renders of the showcase, on this machine's GPU: `cargo run -p minds-village --bin
//! minds-village-shots --release [map] [<folder>]` plays the map's script and writes a still at
//! each stage, at 1920x1080, into `target/minds-village-map` by default. With each still it
//! prints the status line and the village's counts, which are what the demo document quotes.
//! (The plan's script was retired on Nov 18, `DECISIONS.md`, "routines build 2"; `map` is
//! still taken, for the commands written before.)

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_host::HostClock;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use minds_village::gatherings_script::GATHERINGS_STAGES;
    use minds_village::host::SEED;
    use minds_village::map_script::{self, MAP_STAGES, MapStage};
    use minds_village::plan::VIEWPORT;
    use minds_village::routines_script::{self, ROUTINES_STAGES};
    use minds_village::show::{CLEAR, Showcase, load};
    use std::future::Future;

    const SIZE: (u32, u32) = (1920, 1080);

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

    /// The map's stills (the walkable village, map build 8): `minds-village-shots map
    /// [<folder>]` plays the map's script and writes a still at each stage, into
    /// `target/minds-village-map` by default.
    fn run_map(folder: &str, routines: bool, gatherings: bool) -> Result<(), String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;
        let mut showcase = Showcase::on_maps(SEED);
        let mut keys = map_script::keys();
        // The map's script, or the routines demo's (`minds-village-shots routines`).
        // Or build 8's demo's (`minds-village-shots gatherings`).
        let stages: &[MapStage] = if gatherings {
            &GATHERINGS_STAGES
        } else if routines {
            &ROUTINES_STAGES
        } else {
            &MAP_STAGES
        };
        for (index, stage) in stages.iter().enumerate() {
            if gatherings {
                map_script::play_stage(&mut showcase, &mut keys, stage);
            } else if routines {
                routines_script::play_to(&mut showcase, &mut keys, index);
            } else {
                map_script::play_to(&mut showcase, &mut keys, index);
            }
            showcase.settle_picture();
            showcase.sync().apply(&mut renderer)?;
            let frame = showcase.scene().frame(1.0, VIEWPORT);
            renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{}.png", stage.name);
            std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            let village = showcase.village();
            let player = village
                .world()
                .get::<engine_minds::standing::Standing>(village.player())
                .map(|standing| (standing.map(), standing.at()));
            println!(
                "\n=== {path}\n{}\nstep {}; {}\nplayer {player:?}; open: {:?}; sounds {:?}\n{:?}",
                stage.caption,
                village.steps(),
                showcase.status(),
                showcase.opened(),
                village.sounds(),
                village.summary()
            );
        }
        Ok(())
    }

    fn run() -> Result<(), String> {
        let routines = std::env::args().skip(1).any(|arg| arg == "routines");
        let gatherings = std::env::args().skip(1).any(|arg| arg == "gatherings");
        let mut args = std::env::args()
            .skip(1)
            .filter(|arg| arg != "map" && arg != "routines" && arg != "gatherings");
        let folder = args.next().unwrap_or_else(|| {
            if gatherings {
                "target/minds-village-gatherings".into()
            } else if routines {
                "target/minds-village-routines".into()
            } else {
                "target/minds-village-map".into()
            }
        });
        run_map(&folder, routines, gatherings)
    }

    pub fn main() -> std::process::ExitCode {
        match run() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("minds-village-shots: {error}");
                std::process::ExitCode::FAILURE
            }
        }
    }
}
