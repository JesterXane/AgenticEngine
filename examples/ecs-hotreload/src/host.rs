//! The scene in a window or a page. In the window, a rebuild of the systems library reloads it (the file
//! is polled each second), and R saves the world and relaunches the newly built game with it.

use crate::HotScene;
use crate::draw::{CLEAR, HotView, VIEWPORT, load};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;
use std::sync::atomic::{AtomicU64, Ordering};

pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Restart,
}

pub struct HotGame {
    scene: HotScene,
    view: HotView,
    stop: Option<u64>,
    /// Steps since the library's file was last polled.
    since_poll: u32,
}

impl HotGame {
    pub fn new(scene: HotScene) -> HotGame {
        HotGame {
            scene,
            view: HotView::new(),
            stop: None,
            since_poll: 0,
        }
    }

    /// From the process's arguments: the built libraries under the workspace's target, and, after a
    /// relaunch, the save to restore.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_args() -> HotGame {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut scene = HotScene::new(Some(crate::sim::Libraries::in_target(&root)));
        if let Some(file) = engine_reload::warm::restore_arg(std::env::args()) {
            scene.restore_from(&file);
        }
        HotGame::new(scene)
    }

    pub fn stopping_at(mut self, stop: Option<u64>) -> HotGame {
        self.stop = stop;
        self
    }

    pub fn advance(&mut self) {
        if self.stop.is_some_and(|stop| self.scene.tick() >= stop) {
            return;
        }
        self.scene.advance();
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
    }
}

impl Game for HotGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: ECS Phase 5, Change the game while it runs".into(),
            rate_hz: ecs_rewind::sim::STEP_HZ,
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
        map.bind_button(Action::Restart, Button::Key(Key::KeyR));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if input.presses(Action::Restart) > 0 {
                self.scene.relaunch();
            }
            self.since_poll += 1;
            if self.since_poll >= ecs_rewind::sim::STEP_HZ {
                self.since_poll = 0;
                if self.scene.rebuilt() {
                    self.scene.reload();
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = input;
        self.advance();
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        self.view.sync(&self.scene);
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.view.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("ecs-hotreload: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        if let Err(error) = self.view.set_text(graphics.renderer, &self.scene) {
            eprintln!("ecs-hotreload: {error}");
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
