//! The showcase in a window or a page. The buttons take a click, a tap, or the arrow keys with
//! Enter or Space.

use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;

use crate::plan::VIEWPORT;
use crate::show::{Action, CLEAR, Showcase, Texts, load};
use crate::sim::STEP_HZ;

/// The seed the window's village starts from.
pub const SEED: u64 = 1;

pub struct VillageGame {
    showcase: Showcase,
    /// The texts each draw found new or changed, until the renderer is there to take them.
    waiting: Vec<Texts>,
}

impl VillageGame {
    pub fn new(seed: u64) -> VillageGame {
        VillageGame {
            showcase: Showcase::new(seed),
            waiting: Vec::new(),
        }
    }

    pub fn showcase(&self) -> &Showcase {
        &self.showcase
    }
}

impl Default for VillageGame {
    fn default() -> VillageGame {
        VillageGame::new(SEED)
    }
}

impl Game for VillageGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: Living Minds Phase 0, Fear at the mill".into(),
            rate_hz: STEP_HZ,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        for (action, key) in [
            (Action::Up, Key::ArrowUp),
            (Action::Down, Key::ArrowDown),
            (Action::Left, Key::ArrowLeft),
            (Action::Right, Key::ArrowRight),
            (Action::Confirm, Key::Enter),
            (Action::Confirm, Key::Space),
            (Action::Back, Key::Escape),
        ] {
            map.bind_button(action, Button::Key(key));
        }
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.showcase.step(input);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        let texts = self.showcase.sync();
        if !texts.set.is_empty() || !texts.removed.is_empty() {
            self.waiting.push(texts);
        }
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.showcase.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("minds-village: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        // In the order they were found, so a text set and later removed ends up removed.
        for texts in self.waiting.drain(..) {
            if let Err(error) = texts.apply(graphics.renderer) {
                eprintln!("minds-village: {error}");
            }
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}
