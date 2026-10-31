//! The window host demo: logs actions, pointer clicks, focus and its size. It draws nothing
//! yet (the renderer comes in Phase 3). Natively it prints to stdout; on the web, to the
//! browser console. Escape quits natively.

use engine_host::{Config, Game, GraphicsConfig};
use engine_platform::input::{
    ActionMap, Button, InputFrame, Key, PadButton, PadSlot, Stick, StickSource,
};
use engine_platform::viewport::{Fit, Viewport};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Jump,
    Move,
    Quit,
}

#[derive(Debug, Default)]
pub struct Demo {
    echo: bool,
    log: Vec<String>,
    last_move: (f64, f64),
    /// Each pointer's buttons at the last step.
    buttons: BTreeMap<u64, u8>,
    last_view: Option<(f64, f64, u32, u32)>,
    quit: bool,
}

impl Demo {
    /// A demo that also prints its log.
    pub fn new() -> Self {
        Demo {
            echo: true,
            ..Demo::default()
        }
    }

    /// A demo that only keeps its log, for tests.
    pub fn quiet() -> Self {
        Demo::default()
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

impl Game for Demo {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine host demo".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::FixedHeight {
                height: 540.0,
                min_aspect: 4.0 / 3.0,
                max_aspect: 21.0 / 9.0,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Jump, Button::Key(Key::Space));
        map.bind_button(Action::Jump, Button::Pad(PadSlot::Any, PadButton::South));
        map.bind_button(Action::Quit, Button::Key(Key::Escape));
        map.bind_stick(
            Action::Move,
            StickSource::Keys {
                left: Button::Key(Key::KeyA),
                right: Button::Key(Key::KeyD),
                up: Button::Key(Key::KeyW),
                down: Button::Key(Key::KeyS),
            },
        );
        map.bind_stick(
            Action::Move,
            StickSource::Pad {
                slot: PadSlot::Any,
                stick: Stick::Left,
                dead_zone: 0.25,
            },
        );
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        for _ in 0..input.presses(Action::Jump) {
            self.say("Jump pressed".into());
        }
        for _ in 0..input.releases(Action::Jump) {
            self.say("Jump released".into());
        }
        if input.presses(Action::Quit) > 0 {
            self.quit = true;
        }
        let (x, y) = input.stick(Action::Move);
        if (x - self.last_move.0).abs() > 0.01 || (y - self.last_move.1).abs() > 0.01 {
            self.last_move = (x, y);
            self.say(format!("Move ({x:.2}, {y:.2})"));
        }
        let mut clicks = Vec::new();
        for p in input.pointers() {
            let before = self.buttons.insert(p.id, p.buttons).unwrap_or(0);
            if p.buttons & !before != 0 {
                clicks.push(format!("pointer {} at ({:.0}, {:.0})", p.id, p.x, p.y));
            }
        }
        for line in clicks {
            self.say(line);
        }
    }

    fn draw(&mut self, _alpha: f64, viewport: &Viewport) {
        let view = (
            viewport.width,
            viewport.height,
            viewport.rect.width,
            viewport.rect.height,
        );
        if self.last_view != Some(view) {
            self.last_view = Some(view);
            self.say(format!(
                "view {:.0}x{:.0} drawn at {}x{}",
                view.0, view.1, view.2, view.3
            ));
        }
    }

    fn focus_changed(&mut self, focused: bool) {
        self.say(
            if focused {
                "focus regained"
            } else {
                "focus lost"
            }
            .into(),
        );
    }

    fn wants_quit(&self) -> bool {
        self.quit
    }
}

/// The web build's entry point: runs the demo in a canvas appended to the page.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    if let Err(error) = engine_host::run(Demo::new()) {
        web_sys::console::error_1(&error.into());
    }
}
