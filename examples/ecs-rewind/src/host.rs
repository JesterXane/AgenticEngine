//! The market in a window or a page. Left and right scrub the rewind ring, space resumes from the scrub
//! head, T spawns a burst of villagers from their template, S saves and L loads. Any of them hands the
//! market from its timeline to the keys.

use crate::Market;
use crate::draw::{CLEAR, RewindView, VIEWPORT, load};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;
use std::sync::atomic::{AtomicU64, Ordering};

/// How many ticks have run, for a page to wait on.
pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Back,
    Forward,
    Resume,
    Spawn,
    Save,
    Load,
}

pub struct RewindGame {
    market: Market,
    view: RewindView,
    stop: Option<u64>,
}

impl RewindGame {
    pub fn new() -> RewindGame {
        RewindGame {
            market: Market::new(),
            view: RewindView::new(),
            stop: None,
        }
    }

    /// Holds the market at this tick and keeps drawing it, so two builds can show the same frame.
    pub fn stopping_at(mut self, stop: Option<u64>) -> RewindGame {
        self.stop = stop;
        self
    }

    /// Runs a tick, unless the market has reached its stop.
    pub fn advance(&mut self) {
        if self.stop.is_some_and(|stop| self.market.tick() >= stop) {
            return;
        }
        self.market.advance();
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
    }

    pub fn market(&self) -> &Market {
        &self.market
    }
}

impl Default for RewindGame {
    fn default() -> RewindGame {
        RewindGame::new()
    }
}

impl Game for RewindGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 3, Rewind".into(),
            rate_hz: crate::sim::STEP_HZ,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig {
                samples: Some(1),
                vsync: false,
                ..GraphicsConfig::default()
            },
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Back, Button::Key(Key::ArrowLeft));
        map.bind_button(Action::Forward, Button::Key(Key::ArrowRight));
        map.bind_button(Action::Resume, Button::Key(Key::Space));
        map.bind_button(Action::Spawn, Button::Key(Key::KeyT));
        map.bind_button(Action::Save, Button::Key(Key::KeyS));
        map.bind_button(Action::Load, Button::Key(Key::KeyL));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        let actions = [
            Action::Back,
            Action::Forward,
            Action::Resume,
            Action::Spawn,
            Action::Save,
            Action::Load,
        ];
        if actions
            .iter()
            .any(|a| input.presses(*a) > 0 || input.held(*a))
        {
            self.market.take_control();
        }
        if input.held(Action::Back) {
            self.market.scrub(-1);
        }
        if input.held(Action::Forward) {
            self.market.scrub(1);
        }
        if input.presses(Action::Resume) > 0 {
            self.market.resume_here();
        }
        for _ in 0..input.presses(Action::Spawn) {
            self.market.spawn_burst();
        }
        if input.presses(Action::Save) > 0 {
            self.market.save();
        }
        if input.presses(Action::Load) > 0 {
            self.market.load_saved();
        }
        self.advance();
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        self.view.sync(&self.market);
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-rewind: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self.view.set_text(graphics.renderer, &self.market) {
            eprintln!("ecs-rewind: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
