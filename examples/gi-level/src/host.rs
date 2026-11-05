//! The level in a window: the arrow keys pan, G turns GI off and on.

use crate::{REACH, STEP, VIEWPORT, gi, groups, level, load};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gi::GiPreset;
use engine_render::gpu::Target;
use engine_render::scene::Scene;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    ToggleGi,
}

pub struct GiLevel {
    time: f64,
    center: (f64, f64),
    gi_on: bool,
    /// Whether the renderer's GI needs setting to `gi_on`.
    gi_changed: bool,
    /// The automatic GI level last reported, to show what this machine picks.
    gi_level: Option<usize>,
    scene: Scene,
}

impl GiLevel {
    pub fn new() -> Self {
        let center = (-120.0, 0.0);
        GiLevel {
            time: 0.0,
            center,
            gi_on: true,
            gi_changed: false,
            gi_level: None,
            scene: level(center, 1.0, 0.0),
        }
    }

    /// Where the camera looks.
    pub fn center(&self) -> (f64, f64) {
        self.center
    }

    /// Whether GI is on.
    pub fn gi_on(&self) -> bool {
        self.gi_on
    }
}

impl Default for GiLevel {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for GiLevel {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: 3b-GI sample level".into(),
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
        map.bind_button(Action::Up, Button::Key(Key::ArrowUp));
        map.bind_button(Action::Down, Button::Key(Key::ArrowDown));
        map.bind_button(Action::ToggleGi, Button::Key(Key::KeyG));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if input.presses(Action::ToggleGi) % 2 == 1 {
            self.gi_on = !self.gi_on;
            self.gi_changed = true;
        }
        let across = f64::from(input.held(Action::Right)) - f64::from(input.held(Action::Left));
        let down = f64::from(input.held(Action::Down)) - f64::from(input.held(Action::Up));
        self.center = (
            (self.center.0 + 5.0 * across).clamp(-REACH, REACH),
            (self.center.1 + 3.0 * down).clamp(-90.0, 90.0),
        );
        self.time += STEP;
        self.scene = level(self.center, 1.0, self.time);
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
            say(&format!("gi-level: could not load: {error}"));
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if self.gi_changed {
            self.gi_changed = false;
            let settings = self.gi_on.then(|| gi(GiPreset::Auto));
            if let Err(error) = graphics.renderer.set_gi(settings) {
                say(&format!("gi-level: {error}"));
            }
        }
        let level = graphics.renderer.gi_auto_level();
        if level != self.gi_level {
            self.gi_level = level;
            let quality = graphics.renderer.gi_quality();
            say(&format!("gi-level: GI level {level:?}: {quality:?}"));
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

/// The web build's entry point: runs the level in a canvas appended to the page.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    if let Err(error) = engine_host::run(GiLevel::new()) {
        web_sys::console::error_1(&error.into());
    }
}
