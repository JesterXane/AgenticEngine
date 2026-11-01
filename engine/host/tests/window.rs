//! Native smoke test: opens a real window on the real GPU, runs the loop, renders and presents
//! a scene, draws every other frame itself through `Game::render`, survives a forced device loss
//! (the game loads again), and quits. winit needs the
//! main thread on some platforms, so this test file has its own `main` (`harness = false`). It
//! needs a desktop session. The browser host is tested in `tests/browser.rs`.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_host::{Config, Game, Graphics, GraphicsConfig, run};
    use engine_platform::input::{ActionMap, InputFrame};
    use engine_platform::viewport::{Fit, Viewport};
    use engine_render::color::Color;
    use engine_render::gpu::Target;
    use engine_render::scene::{MeshId, Pass, Scene, Visual};
    use engine_render::shapes::{Paint, Part, Path, Shape};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug, Default)]
    pub struct Stats {
        pub steps: u32,
        pub draws: u32,
        pub focus_lost: bool,
        pub last_viewport: Option<Viewport>,
        pub loads: u32,
        pub adapter: String,
        /// Whether the renderer the game loaded into renders HDR.
        pub hdr: Option<bool>,
        /// Frames the game drew itself (`Game::render`), and the last target size it was given;
        /// frames it drew itself after the device loss.
        pub own_frames: u32,
        pub own_target: Option<(u32, u32)>,
        pub own_frames_reloaded: u32,
        device: Option<wgpu::Device>,
    }

    /// Draws a square. After 20 draws it destroys its device; the host must notice, build a
    /// new one and load the game again. Quits 60 draws after the second load, or after 1200
    /// draws in any case.
    struct Smoke(Rc<RefCell<Stats>>, Scene);

    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    enum Action {}

    impl Game for Smoke {
        type Action = Action;

        fn config(&self) -> Config {
            Config {
                title: "engine-host smoke test".into(),
                rate_hz: 60,
                max_frame_ns: 250_000_000,
                max_steps: 8,
                fit: Fit::Fixed {
                    width: 320.0,
                    height: 180.0,
                    max_scale: 4.0,
                },
                wheel_line_px: 40.0,
                // The browser test runs HDR; this one runs the 8-bit path.
                graphics: GraphicsConfig {
                    hdr: false,
                    ..GraphicsConfig::default()
                },
            }
        }

        fn bind(&self, _map: &mut ActionMap<Action>) {}

        fn step(&mut self, _input: &InputFrame<Action>) {
            self.0.borrow_mut().steps += 1;
        }

        fn draw(&mut self, _alpha: f64, viewport: &Viewport) {
            let mut stats = self.0.borrow_mut();
            stats.draws += 1;
            stats.last_viewport = Some(*viewport);
            if stats.loads == 1 && stats.draws == 20 {
                stats.device.take().expect("loaded").destroy();
            }
        }

        fn scene(&self) -> Option<&Scene> {
            Some(&self.1)
        }

        fn clear_color(&self) -> Color {
            Color::srgb8(20, 40, 80, 255)
        }

        /// Every other frame: the scene drawn by the game itself, over a red clear.
        fn render(&mut self, graphics: &mut Graphics, target: &Target) -> bool {
            let mut stats = self.0.borrow_mut();
            if stats.draws % 2 == 1 {
                return false;
            }
            let frame = self.1.frame(1.0, (320.0, 180.0));
            let red = Color::srgb8(120, 20, 20, 255);
            graphics
                .renderer
                .render(graphics.gpu, &frame, (320.0, 180.0), target, red);
            stats.own_frames += 1;
            stats.own_target = Some(target.size);
            if stats.loads >= 2 {
                stats.own_frames_reloaded += 1;
            }
            true
        }

        fn load(&mut self, graphics: &mut Graphics) {
            let square = Shape {
                parts: vec![Part::fill(
                    Path::rect(-20.0, -20.0, 40.0, 40.0),
                    Paint::Solid(Color::WHITE),
                )],
                pen: None,
            };
            graphics
                .renderer
                .add_shape(graphics.gpu, MeshId(1), square)
                .expect("the square loads");
            let mut stats = self.0.borrow_mut();
            stats.loads += 1;
            stats.adapter = graphics.gpu.adapter.get_info().name;
            stats.hdr = Some(graphics.renderer.hdr());
            stats.device = Some(graphics.gpu.device.clone());
        }

        fn focus_changed(&mut self, focused: bool) {
            if !focused {
                self.0.borrow_mut().focus_lost = true;
            }
        }

        fn wants_quit(&self) -> bool {
            let stats = self.0.borrow();
            (stats.loads >= 2 && stats.draws >= 80) || stats.draws >= 1200
        }
    }

    pub fn main() {
        // A loop that never draws would never quit: fail instead of hanging.
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(30));
            eprintln!("window smoke test: no quit after 30 s");
            std::process::exit(1);
        });
        let stats = Rc::new(RefCell::new(Stats::default()));
        let mut scene = Scene::default();
        let square = Visual::Mesh {
            mesh: MeshId(1),
            tint: Color::WHITE,
        };
        scene.add(Pass::Screen, None, 0, square, Transform::at(160.0, 90.0));
        run(Smoke(stats.clone(), scene)).expect("the event loop runs");
        let stats = stats.borrow();
        println!("window smoke test: {stats:?}");
        assert!(stats.draws > 0, "the loop drew");
        assert_eq!(
            stats.loads, 2,
            "loaded, then loaded again after the device loss"
        );
        assert!(
            stats.steps >= 30 || stats.focus_lost,
            "the loop stepped, unless the window never had focus: {stats:?}"
        );
        assert_eq!(
            stats.hdr,
            Some(false),
            "the game's graphics settings turned HDR off"
        );
        assert!(
            stats.own_frames > 0 && stats.own_frames < stats.draws,
            "some frames, not all, drawn by the game itself: {stats:?}"
        );
        assert!(stats.own_frames_reloaded > 0, "and after the device loss");
        let own = stats.own_target.expect("a target");
        assert!(
            own.0 > 0 && own.1 > 0,
            "the host's offscreen target: {own:?}"
        );
        let viewport = stats.last_viewport.expect("a viewport");
        assert!(
            viewport.rect.width > 0,
            "the window has a size: {viewport:?}"
        );
        println!("test result: ok. window smoke test passed");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    native::main();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
