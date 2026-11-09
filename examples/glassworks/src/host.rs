//! The glassworks in a window: the camera follows its path; space pauses it, the arrow keys step
//! between held views, G turns GI off and on.

use crate::{
    HOLD, PAN, PATH_LENGTH, STEP, VIEWPORT, camera_at, gi, groups, hold_time, level, load,
};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::Target;
use engine_render::scene::Scene;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Pause,
    Back,
    Next,
    ToggleGi,
}

pub struct Glassworks {
    time: f64,
    /// The camera path's own clock, which pauses.
    path: f64,
    paused: bool,
    gi_on: bool,
    gi_changed: bool,
    scene: Scene,
}

impl Glassworks {
    pub fn new() -> Self {
        Glassworks {
            time: 0.0,
            path: 0.0,
            paused: false,
            gi_on: true,
            gi_changed: false,
            scene: level(camera_at(0.0), 1.0, 0.0),
        }
    }

    /// What a web page's query asks for (`?hold=2&gi=0`): `hold=k` starts paused at held view k (0
    /// to 3), `gi=0` starts with GI off. Anything else is ignored.
    pub fn from_query(query: &str) -> Self {
        let mut game = Glassworks::new();
        for pair in query.trim_start_matches('?').split('&') {
            match pair.split_once('=') {
                Some(("hold", k)) => {
                    if let Ok(k) = k.parse::<usize>()
                        && k < 4
                    {
                        game.path = hold_time(k);
                        game.paused = true;
                        game.scene = level(camera_at(game.path), 1.0, 0.0);
                    }
                }
                Some(("gi", "0")) => {
                    game.gi_on = false;
                    game.gi_changed = true;
                }
                _ => {}
            }
        }
        game
    }

    /// Where the camera is along its path, in seconds.
    pub fn path_time(&self) -> f64 {
        self.path
    }

    /// Whether the camera path is paused.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Whether GI is on.
    pub fn gi_on(&self) -> bool {
        self.gi_on
    }
}

impl Default for Glassworks {
    fn default() -> Self {
        Self::new()
    }
}

/// The held view before or after `path`, wrapping round.
fn hold_near(path: f64, forward: bool) -> f64 {
    let leg = HOLD + PAN;
    let k = (path / leg).floor() as i64;
    let k = if forward { k + 1 } else { k - 1 };
    hold_time(k.rem_euclid(4) as usize)
}

impl Game for Glassworks {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: the drowned glassworks".into(),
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
        map.bind_button(Action::Pause, Button::Key(Key::Space));
        map.bind_button(Action::Back, Button::Key(Key::ArrowLeft));
        map.bind_button(Action::Next, Button::Key(Key::ArrowRight));
        map.bind_button(Action::ToggleGi, Button::Key(Key::KeyG));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if input.presses(Action::ToggleGi) % 2 == 1 {
            self.gi_on = !self.gi_on;
            self.gi_changed = true;
        }
        if input.presses(Action::Pause) % 2 == 1 {
            self.paused = !self.paused;
        }
        for _ in 0..input.presses(Action::Next) {
            self.path = hold_near(self.path, true);
        }
        for _ in 0..input.presses(Action::Back) {
            self.path = hold_near(self.path, false);
        }
        self.time += STEP;
        if !self.paused {
            self.path = (self.path + STEP).rem_euclid(PATH_LENGTH);
        }
        self.scene = level(camera_at(self.path), 1.0, self.time);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&Scene> {
        Some(&self.scene)
    }

    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    fn load(&mut self, graphics: &mut Graphics) {
        let mut set_up = || -> Result<(), String> {
            load(graphics.gpu, graphics.renderer)?;
            graphics.renderer.set_groups(groups())?;
            graphics.renderer.set_gi(Some(gi(GiPreset::Auto)))
        };
        if let Err(error) = set_up() {
            say(&format!("glassworks: could not load: {error}"));
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if self.gi_changed {
            self.gi_changed = false;
            let settings = self.gi_on.then(|| gi(GiPreset::Auto));
            if let Err(error) = graphics.renderer.set_gi(settings) {
                say(&format!("glassworks: {error}"));
            }
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}

fn say(line: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{line}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&line.into());
}

/// The web build's entry point: runs the level in a canvas appended to the page, as its query asks
/// ([`Glassworks::from_query`]).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    let query = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    if let Err(error) = engine_host::run(Glassworks::from_query(&query)) {
        web_sys::console::error_1(&error.into());
    }
}
