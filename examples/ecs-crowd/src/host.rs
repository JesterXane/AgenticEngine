//! The crowd in a window or a page. Space pauses it.

use crate::draw::{CLEAR, CrowdView, VIEWPORT, load};
use crate::{Crowd, CrowdConfig};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many steps have run, for a page to wait on.
pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Pause,
}

pub struct CrowdGame {
    crowd: Crowd,
    view: CrowdView,
    paused: bool,
    stop: Option<u64>,
}

impl CrowdGame {
    pub fn new(config: CrowdConfig) -> CrowdGame {
        CrowdGame {
            crowd: Crowd::new(config),
            view: CrowdView::new(),
            paused: false,
            stop: None,
        }
    }

    /// Holds the crowd at this step and keeps drawing it, so two builds can show the same frame.
    pub fn stopping_at(mut self, stop: Option<u64>) -> CrowdGame {
        self.stop = stop;
        self
    }

    /// Takes a step, unless the crowd has reached its stop.
    pub fn advance(&mut self) {
        if self
            .stop
            .is_some_and(|stop| self.crowd.step_number() >= stop)
        {
            return;
        }
        self.crowd.step();
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
    }

    pub fn crowd(&self) -> &Crowd {
        &self.crowd
    }
}

impl Default for CrowdGame {
    fn default() -> CrowdGame {
        CrowdGame::new(CrowdConfig::default())
    }
}

impl Game for CrowdGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 1, Same frame twice".into(),
            rate_hz: crate::sim::STEP_HZ,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            // Soft dots gain nothing from MSAA, and it cost most of the frame on the development
            // laptop's integrated GPU, as it did for Swarm.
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
            self.advance();
        }
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        self.crowd.frame();
        self.view.sync(&self.crowd);
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-crowd: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self.view.set_text(graphics.renderer, &self.crowd) {
            eprintln!("ecs-crowd: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
