//! The scene in a window or a page: one scene at one size, every frame timed.

use crate::draw::{CLEAR, ScaleView, VIEWPORT, caption, load};
use crate::show::Show;
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;
use std::sync::atomic::{AtomicU64, Ordering};

pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {}

pub struct ScaleGame {
    show: Show,
    view: ScaleView,
    stop: Option<u64>,
    panel: String,
}

impl ScaleGame {
    pub fn new(show: Show) -> ScaleGame {
        ScaleGame {
            show,
            view: ScaleView::new(),
            stop: None,
            panel: String::new(),
        }
    }

    pub fn stopping_at(mut self, stop: Option<u64>) -> ScaleGame {
        self.stop = stop;
        self
    }
}

impl Game for ScaleGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 7, Every target, every tier".into(),
            rate_hz: crate::village::STEP_HZ,
            max_frame_ns: 250_000_000,
            // One frame of the scene per drawn frame at most: a 1M frame can take seconds.
            max_steps: 1,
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

    fn bind(&self, _map: &mut ActionMap<Action>) {}

    fn step(&mut self, _input: &InputFrame<Action>) {
        if self.stop.is_some_and(|stop| self.show.frames() >= stop) {
            return;
        }
        self.show.advance();
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        let (dots, reach) = self.show.dots();
        self.view.sync(self.show.scene, &dots, reach);
        self.panel = self.show.panel();
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-scale: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self.view.set_text(
            graphics.renderer,
            self.show.scene,
            &caption(&self.show),
            &self.panel,
        ) {
            eprintln!("ecs-scale: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
