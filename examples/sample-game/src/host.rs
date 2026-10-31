//! The sample game in the window host: natively and in the browser, drawn by [`crate::draw`].
//! Sounds and scene changes are logged (stdout natively, the console on the web). Losing focus
//! during play pauses it, as Meat Grinder does.

use crate::{Action, Sc, Sim, VIEW, bind};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};

pub struct SampleGame {
    sim: Sim,
    echo: bool,
    log: Vec<String>,
    last_scene: Option<Sc>,
}

impl SampleGame {
    /// The game, printing its log.
    pub fn new() -> Self {
        SampleGame {
            echo: true,
            ..Self::quiet()
        }
    }

    /// The game, only keeping its log (for tests).
    pub fn quiet() -> Self {
        SampleGame {
            sim: Sim::new(),
            echo: false,
            log: Vec::new(),
            last_scene: None,
        }
    }

    pub fn sim(&self) -> &Sim {
        &self.sim
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    fn say(&mut self, line: String) {
        if self.echo {
            #[cfg(not(target_arch = "wasm32"))]
            println!("{line}");
            #[cfg(target_arch = "wasm32")]
            web_sys::console::log_1(&line.as_str().into());
        }
        self.log.push(line);
    }
}

impl Default for SampleGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for SampleGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine sample game".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: VIEW.0,
                height: VIEW.1,
                max_scale: 6.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        bind(map);
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.sim.step(input);
        for sound in self.sim.state.sounds.drain() {
            self.say(format!("sound {sound:?}"));
        }
        let scene = self.sim.state.scenes.top().copied();
        if scene != self.last_scene {
            self.last_scene = scene;
            self.say(format!("scene {scene:?}"));
        }
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&engine_render::scene::Scene> {
        Some(&self.sim.state.render.scene)
    }

    fn clear_color(&self) -> engine_render::color::Color {
        crate::draw::CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = crate::draw::load(graphics.gpu, graphics.renderer) {
            self.say(format!("could not load the game's graphics: {error}"));
        }
    }

    fn focus_changed(&mut self, focused: bool) {
        if !focused && self.sim.state.scenes.top() == Some(&Sc::Play) {
            self.sim.state.scenes.push(Sc::Paused);
            self.say("paused: focus lost".into());
        }
    }
}

/// The web build's entry point: runs the game in a canvas appended to the page.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    if let Err(error) = engine_host::run(SampleGame::new()) {
        web_sys::console::error_1(&error.into());
    }
}
