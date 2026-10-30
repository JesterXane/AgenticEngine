//! Native smoke test: opens a real window and runs the loop until the game quits. winit needs
//! the main thread on some platforms, so this test file has its own `main` (`harness =
//! false`). It needs a desktop session. The browser host is tested in `tests/browser.rs`.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_host::{Config, Game, run};
    use engine_platform::input::{ActionMap, InputFrame};
    use engine_platform::viewport::{Fit, Viewport};
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Debug, Default)]
    pub struct Stats {
        pub steps: u32,
        pub draws: u32,
        pub focus_lost: bool,
        pub last_viewport: Option<Viewport>,
    }

    /// Quits after 30 steps, or after 600 draws if the window never had focus (steps stop
    /// without focus).
    struct Smoke(Rc<RefCell<Stats>>);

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
        }

        fn focus_changed(&mut self, focused: bool) {
            if !focused {
                self.0.borrow_mut().focus_lost = true;
            }
        }

        fn wants_quit(&self) -> bool {
            let stats = self.0.borrow();
            stats.steps >= 30 || stats.draws >= 600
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
        run(Smoke(stats.clone())).expect("the event loop runs");
        let stats = stats.borrow();
        println!("window smoke test: {stats:?}");
        assert!(stats.draws > 0, "the loop drew");
        assert!(
            stats.steps >= 30 || stats.focus_lost,
            "the loop stepped, unless the window never had focus: {stats:?}"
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
