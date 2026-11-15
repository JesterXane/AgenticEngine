//! `cargo run -p engine-map-editor --bin map-editor-shot --release -- <map.json> <out folder>`:
//! real renders of the map editor on this machine's GPU, with no window, as the Living Minds
//! showcase takes its stills. It writes `editor-open.png`, the editor as it opens on the map,
//! and `editor-far.png`, zoomed out with the mill's part of the map selected.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("map-editor-shot: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::future::Future;

    use engine_host::HostClock;
    use engine_map::Map;
    use engine_map_editor::app::{Action, App, Control, KEYS, Texts, Tool, VIEWPORT, load};
    use engine_platform::input::{ActionMap, InputEvent, MouseButton, PointerKind};
    use engine_render::color::Color;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::wgpu;
    use std::cell::RefCell;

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

    pub fn run() -> Result<(), String> {
        let mut arguments = std::env::args().skip(1);
        let (Some(file), Some(folder)) = (arguments.next(), arguments.next()) else {
            return Err("usage: map-editor-shot <map.json> <out folder>".into());
        };
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
        let map = Map::parse(&text).map_err(|problems| format!("{file}: {problems:?}"))?;
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let target = Target::new(&gpu, SIZE);
        let mut renderer = Renderer::with_samples(&gpu, 1)?;
        renderer.set_clock(Box::new(HostClock::new()));
        load(&gpu, &mut renderer, &map)?;

        let mut app = App::new(map);
        let mut input = ActionMap::<Action>::new();
        for (action, button) in KEYS {
            input.bind_button(action, button);
        }
        // Every draw's text changes, until the renderer takes them: a draw gives each change
        // once.
        let waiting: RefCell<Vec<Texts>> = RefCell::new(Vec::new());
        let shoot = |app: &mut App, renderer: &mut Renderer, name: &str| -> Result<(), String> {
            for texts in waiting.borrow_mut().drain(..) {
                texts.apply(renderer)?;
            }
            app.sync().apply(renderer)?;
            let frame = app.scene().frame(1.0, VIEWPORT);
            renderer.render(
                &gpu,
                &frame,
                VIEWPORT,
                &target,
                Color::linear(0.01, 0.012, 0.018, 1.0),
            );
            let rgba = block_on(read_rgba(&gpu, &target))?;
            let path = format!("{folder}/{name}.png");
            std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!("{path}: {}", app.status().join(" | "));
            Ok(())
        };
        let mut step = |app: &mut App, events: &[InputEvent]| {
            for event in events {
                input.handle(*event);
            }
            app.step(&input.take_step());
            waiting.borrow_mut().push(app.sync());
        };
        let moved = |x: f64, y: f64| InputEvent::PointerMoved {
            id: 0,
            kind: PointerKind::Mouse,
            x,
            y,
        };
        // As it opens, with the pointer on the map's middle.
        step(&mut app, &[moved(700.0, 540.0)]);
        step(&mut app, &[]);
        shoot(&mut app, &mut renderer, "editor-open")?;
        // Zoomed out two notches of four, and a region dragged out with the select tool.
        step(&mut app, &[InputEvent::Wheel { dx: 0.0, dy: 360.0 }]);
        app.act(Control::Tool(Tool::Select));
        let (from, to) = ((560.0, 420.0), (760.0, 560.0));
        step(
            &mut app,
            &[
                moved(from.0, from.1),
                InputEvent::PointerDown {
                    id: 0,
                    kind: PointerKind::Mouse,
                    button: MouseButton::Left,
                    x: from.0,
                    y: from.1,
                },
            ],
        );
        step(&mut app, &[moved(to.0, to.1)]);
        step(
            &mut app,
            &[InputEvent::PointerUp {
                id: 0,
                kind: PointerKind::Mouse,
                button: MouseButton::Left,
                x: to.0,
                y: to.1,
            }],
        );
        shoot(&mut app, &mut renderer, "editor-far")
    }
}
