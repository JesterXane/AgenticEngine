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
    use engine_render::distortion::{Distortion, RISING};
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, View, Visual};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use look_test::{
        GOLDEN_TIME, PERSPECTIVE_DISTANCE, SIZE, TURN, TURNED_ZOOM, VIEWPORT, add_hills_cover,
        add_water_line, camera_x, diorama, diorama_groups, perspective_groups,
    };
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

        // 3b-C's gate (`DECISIONS.md`, "3b-C gate"): the diorama in perspective (and dollied in),
        // turned, and with a water line, flat and turned. Each is held still at the golden time.
        let center = (camera_x(GOLDEN_TIME), 0.0);
        let flat = View::new(center, 1.0);
        let deep = |distance: f64| View {
            distance: Some(distance),
            ..flat
        };
        // Turned and zoomed, the view looks 40 units left, so the torch isn't cut at the edge.
        let turned = View {
            center: (center.0 - 40.0, 0.0),
            zoom: TURNED_ZOOM,
            rotation: TURN,
            ..flat
        };
        let shots: [(&str, View, bool, bool); 6] = [
            ("perspective", deep(PERSPECTIVE_DISTANCE), true, false),
            (
                "perspective-dolly",
                deep(PERSPECTIVE_DISTANCE * 0.45),
                true,
                false,
            ),
            ("turned", turned, false, false),
            (
                "turned-perspective",
                View {
                    distance: Some(PERSPECTIVE_DISTANCE),
                    ..turned
                },
                true,
                false,
            ),
            ("water-line", flat, false, true),
            // Looking lower, so the water line (below a zoomed view's bottom) is in view.
            (
                "water-line-turned",
                View {
                    center: (center.0 - 40.0, 60.0),
                    ..turned
                },
                false,
                true,
            ),
        ];
        for (name, view, deep, water) in shots {
            renderer.set_groups(if deep {
                perspective_groups()
            } else {
                diorama_groups()
            })?;
            let mut scene = diorama(GOLDEN_TIME);
            if water {
                add_water_line(&mut scene);
            }
            if deep {
                add_hills_cover(&mut scene);
            }
            scene.teleport_view(view);
            renderer.render(
                &gpu,
                &scene.frame(1.0, VIEWPORT),
                VIEWPORT,
                &target,
                Color::BLACK,
            );
            let path = format!("{folder}/{name}.png");
            write(&path, block_on(read_rgba(&gpu, &target))?)?;
            println!("{path}");
        }

        // 3b-C step 6's refraction presets, each over the cart and the arch's left foot (x -320
        // to -20, y -40 to 160) in the world pass, flat, with none for comparison. Strengths are
        // my choices.
        renderer.set_groups(diorama_groups())?;
        let across = Transform::at(-320.0, -40.0);
        let rising = Transform {
            translation: (-320.0, 160.0),
            rotation: RISING,
            scale: (1.0, 1.0),
        };
        let presets: [(&str, Option<(Distortion, Transform)>); 5] = [
            ("refraction-none", None),
            (
                "refraction-heat",
                Some((Distortion::heat_shimmer((200.0, 300.0), 2.5), rising)),
            ),
            (
                "refraction-glass",
                Some((Distortion::glass((300.0, 200.0), 12.0), across)),
            ),
            (
                "refraction-underwater",
                Some((Distortion::underwater((300.0, 200.0), 10.0), across)),
            ),
            (
                "refraction-shockwave",
                Distortion::shockwave(140.0, 30.0, 0.35, 1.0)
                    .map(|d| (d, Transform::at(-200.0, 100.0))),
            ),
        ];
        for (name, preset) in presets {
            let mut scene = diorama(GOLDEN_TIME);
            if let Some((distortion, at)) = preset {
                scene.add(Pass::World, None, 60, Visual::Distortion(distortion), at);
            }
            scene.teleport_view(View::new(center, 1.0));
            renderer.render(
                &gpu,
                &scene.frame(1.0, VIEWPORT),
                VIEWPORT,
                &target,
                Color::BLACK,
            );
            let path = format!("{folder}/{name}.png");
            write(&path, block_on(read_rgba(&gpu, &target))?)?;
            println!("{path}");
        }

        // Glass is still and underwater rolls: each at three scene times 0.75 s apart.
        for (name, preset) in [
            ("glass", Distortion::glass((300.0, 200.0), 12.0)),
            ("underwater", Distortion::underwater((300.0, 200.0), 10.0)),
        ] {
            for k in 0..3 {
                let mut scene = diorama(GOLDEN_TIME);
                scene.add(Pass::World, None, 60, Visual::Distortion(preset), across);
                scene.teleport_time(GOLDEN_TIME + k as f64 * 0.75);
                scene.teleport_view(View::new(center, 1.0));
                renderer.render(
                    &gpu,
                    &scene.frame(1.0, VIEWPORT),
                    VIEWPORT,
                    &target,
                    Color::BLACK,
                );
                let path = format!("{folder}/refraction-{name}-t{k}.png");
                write(&path, block_on(read_rgba(&gpu, &target))?)?;
                println!("{path}");
            }
        }
        Ok(())
    }
}
