//! Real renders of the showcase, on this machine's GPU: `cargo run -p minds-village --bin
//! minds-village-shots --release [<folder>]` plays the showcase's script and writes a still at
//! each stage, at 1920x1080, into `target/minds-village` by default. With each still it prints
//! the status line and the village's counts, which are what the demo document quotes.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_host::HostClock;
    use engine_platform::input::{ActionMap, InputEvent, Key};
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use minds_village::host::SEED;
    use minds_village::plan::VIEWPORT;
    use minds_village::script::{SECOND_PASS, STAGES, play_to};
    use minds_village::show::{Action, CLEAR, Showcase, bind_map_keys, load};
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

    /// The map showcase (the walkable village, map build 8), as it opens and after Tab shows the
    /// plan: `minds-village-shots map [<folder>]`, into `target/minds-village-map` by default.
    fn run_map(folder: &str) -> Result<(), String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;
        let mut showcase = Showcase::on_maps(SEED);
        let mut keys = ActionMap::<Action>::new();
        bind_map_keys(&mut keys);
        for (name, tab) in [
            ("map-opening", false),
            ("map-plan", true),
            ("map-house", true),
        ] {
            if name == "map-house" {
                // Back to the map, the player at the first house's door, outside it.
                let house = showcase.village().maps()[0]
                    .1
                    .things()
                    .iter()
                    .find(|thing| thing.kind == "house")
                    .map(|thing| (thing.door_cell(), thing.inside))
                    .ok_or("a house")?;
                if let (Some((x, y)), Some(door)) = house {
                    let outside = match door.side {
                        engine_map::Side::North => (x as f32 + 0.5, y as f32 - 0.5),
                        engine_map::Side::South => (x as f32 + 0.5, y as f32 + 1.5),
                        engine_map::Side::West => (x as f32 - 0.5, y as f32 + 0.5),
                        engine_map::Side::East => (x as f32 + 1.5, y as f32 + 0.5),
                    };
                    let player = showcase.village().player();
                    if let Some(standing) = showcase
                        .village_mut()
                        .world_mut()
                        .get_mut::<engine_minds::standing::Standing>(player)
                    {
                        standing.stand(outside);
                    }
                }
            }
            if tab {
                keys.handle(InputEvent::KeyDown {
                    key: Key::Tab,
                    repeat: false,
                });
                showcase.step(&keys.take_step());
                keys.handle(InputEvent::KeyUp { key: Key::Tab });
            }
            showcase.step(&keys.take_step());
            showcase.settle_picture();
            showcase.sync().apply(&mut renderer)?;
            let frame = showcase.scene().frame(1.0, VIEWPORT);
            renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{name}.png");
            std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!(
                "=== {path}
{}",
                showcase.status()
            );
        }
        Ok(())
    }

    fn run() -> Result<(), String> {
        if std::env::args().nth(1).as_deref() == Some("map") {
            let folder = std::env::args()
                .nth(2)
                .unwrap_or_else(|| "target/minds-village-map".into());
            return run_map(&folder);
        }
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/minds-village".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer)?;

        let mut showcase = Showcase::new(SEED);
        for (index, stage) in STAGES.iter().enumerate() {
            // The second pass is the same village from the beginning again.
            if index == SECOND_PASS {
                showcase = Showcase::new(SEED);
            }
            play_to(&mut showcase, index);
            showcase.sync().apply(&mut renderer)?;
            let frame = showcase.scene().frame(1.0, VIEWPORT);
            renderer.render(&gpu, &frame, VIEWPORT, &target, CLEAR);
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{}.png", stage.name);
            let png = Image::new(SIZE, rgba)?.encode_png()?;
            std::fs::write(&path, png).map_err(|e| e.to_string())?;
            let village = showcase.village();
            let (mill, ford) = (village.region("mill"), village.region("ford"));
            println!(
                "\n=== {path}\n{}\nstep {}; {}\narrivals since the village began: {} at the mill, {} at the ford\nvillage's mean feeling about the mill: {:?}\nopen: {:?}\n{:?}",
                stage.caption,
                village.steps(),
                showcase.status(),
                village.arrivals(mill),
                village.arrivals(ford),
                village.village_feeling(mill),
                showcase.opened(),
                village.summary()
            );
        }
        Ok(())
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
