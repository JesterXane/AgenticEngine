//! The scene in a window, under the integer fit with bars (`DECISIONS.md`, "3b-C step 1"); space
//! pauses the camera.

use crate::{STEP, VIEW, camera_at, load, scene};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, IntegerFill, Viewport};
use engine_render::color::Color;
use engine_render::scene::Scene;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Pause,
}

pub struct PixelCamera {
    /// The camera's own clock, which pauses.
    time: f64,
    paused: bool,
    scene: Scene,
}

impl PixelCamera {
    pub fn new() -> Self {
        PixelCamera {
            time: 0.0,
            paused: false,
            scene: scene(camera_at(0.0)),
        }
    }
}

impl Default for PixelCamera {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for PixelCamera {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: the pixel-art camera".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Integer {
                width: VIEW.0,
                height: VIEW.1,
                fill: IntegerFill::Bars,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Pause, Button::Key(Key::Space));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if input.presses(Action::Pause) % 2 == 1 {
            self.paused = !self.paused;
        }
        if !self.paused {
            self.time += STEP;
        }
        self.scene = scene(camera_at(self.time));
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&Scene> {
        Some(&self.scene)
    }

    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("pixel-camera: could not load: {error}");
        }
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
