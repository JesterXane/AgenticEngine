//! The look test in the window host, natively and in the browser. The diorama shows by default,
//! its camera panning on its own; the arrow keys push it further. Space switches to the feature
//! grid, which the game renders itself through `Game::render` (several frames composed into one,
//! then fitted into the host's target) and back.

use crate::*;
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::gpu::{TARGET_FORMAT, Target};
use engine_render::present::Presenter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Left,
    Right,
    Switch,
}

pub struct LookTest {
    time: f64,
    /// The camera's push from the arrow keys, added to its own pan.
    push: f64,
    grid: bool,
    scene: Scene,
    /// The grid's own 1920×1080 target and the presenter fitting it into the host's.
    grid_target: Option<Target>,
    presenter: Option<Presenter>,
}

impl LookTest {
    pub fn new() -> Self {
        LookTest {
            time: GOLDEN_TIME,
            push: 0.0,
            grid: false,
            scene: diorama(GOLDEN_TIME),
            grid_target: None,
            presenter: None,
        }
    }
}

impl Default for LookTest {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for LookTest {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine 3b look test".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Left, Button::Key(Key::ArrowLeft));
        map.bind_button(Action::Right, Button::Key(Key::ArrowRight));
        map.bind_button(Action::Switch, Button::Key(Key::Space));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if input.presses(Action::Switch) % 2 == 1 {
            self.grid = !self.grid;
        }
        let push =
            4.0 * (f64::from(input.held(Action::Right)) - f64::from(input.held(Action::Left)));
        self.push = (self.push + push).clamp(-300.0, 300.0);
        self.time += STEP;
        self.scene.begin_step();
        self.scene.set_view(View {
            center: (camera_x(self.time) + self.push, 0.0),
            zoom: 1.0,
        });
        self.scene.set_time(self.time);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&Scene> {
        Some(&self.scene)
    }

    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = crate::load(graphics.gpu, graphics.renderer) {
            say(&format!("look-test: could not load: {error}"));
        }
        if let Err(error) = graphics.renderer.set_groups(diorama_groups()) {
            say(&format!("look-test: bad groups: {error}"));
        }
        self.grid_target = None;
        self.presenter = None;
    }

    fn render(&mut self, graphics: &mut Graphics, target: &Target) -> bool {
        if !self.grid {
            return false;
        }
        let gpu = graphics.gpu;
        let grid = self
            .grid_target
            .get_or_insert_with(|| Target::new(gpu, SIZE));
        let presenter = self
            .presenter
            .get_or_insert_with(|| Presenter::new(gpu, TARGET_FORMAT));
        if let Err(error) = grid::render(gpu, graphics.renderer, grid, self.time) {
            say(&format!("look-test: the grid failed: {error}"));
        }
        // The diorama's groups again, for when it switches back.
        let _ = graphics.renderer.set_groups(diorama_groups());
        let rect = engine_platform::viewport::Rect {
            x: 0,
            y: 0,
            width: target.size.0,
            height: target.size.1,
        };
        presenter.present(gpu, grid, target, rect, Color::BLACK);
        true
    }

    fn focus_changed(&mut self, _focused: bool) {}
}

fn say(line: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{line}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&line.into());
}

/// The web build's entry point: runs the look test in a canvas appended to the page, or with
/// `?bench` the timing harness (`crate::bench_web`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    match crate::bench_web::Query::parse(&query) {
        Ok(Some(bench)) => wasm_bindgen_futures::spawn_local(crate::bench_web::page(bench)),
        Ok(None) => {
            if let Err(error) = engine_host::run(LookTest::new()) {
                web_sys::console::error_1(&error.into());
            }
        }
        Err(error) => web_sys::console::error_1(&error.into()),
    }
}
