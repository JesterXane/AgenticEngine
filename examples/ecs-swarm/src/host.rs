//! The swarm in a window. Space pauses it.

use crate::draw::{CLEAR, SwarmView, VIEWPORT, load};
use crate::{Swarm, SwarmConfig};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Pause,
}

pub struct SwarmGame {
    swarm: Swarm,
    view: SwarmView,
    paused: bool,
}

impl SwarmGame {
    pub fn new(config: SwarmConfig) -> SwarmGame {
        SwarmGame {
            swarm: Swarm::new(config),
            view: SwarmView::new(),
            paused: false,
        }
    }
}

impl Default for SwarmGame {
    fn default() -> SwarmGame {
        SwarmGame::new(SwarmConfig::default())
    }
}

impl Game for SwarmGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 0, Swarm".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            // Soft dots gain nothing from MSAA, and it cost most of the frame on the development
            // laptop's integrated GPU.
            graphics: GraphicsConfig {
                samples: Some(1),
                vsync: false,
                ..GraphicsConfig::default()
            },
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
            self.swarm.step();
            self.view.sync(&mut self.swarm);
        }
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-swarm: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self.view.set_hud(graphics.renderer, &self.swarm) {
            eprintln!("ecs-swarm: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
