//! M10's tuning scene (`docs/design/g-aim-assist.md`, step 9; `DECISIONS.md`, 2026-11-12,
//! "Track G, M10 aim assist", Q9: the owner plays a tuning scene on a pad and a phone, with a
//! debug overlay, before the numbers are kept). Not run by its builder: the owner tries it.
//!
//! `cargo run -p aim-tuning --release` opens it natively; the web build is this crate as a
//! `cdylib` with `web/index.html`, made like the other web demos.
//!
//! Deer cross a field among trees in a shifting wind. Look with the mouse (click to lock the
//! pointer), a pad's right stick, a touch drag on the right of the screen, or the arrow keys
//! (no assist: class `None`); walk with WASD, the left stick or a touch stick on the left; loose
//! an arrow with the left mouse button, Space, the right trigger or the touch button at the
//! bottom right.
//!
//! - **1, 2, 3** (or the pad's Select, cycling): assist Off, Gentle, Strong, the scene's own
//!   numbers for harvest-1621's menu words.
//! - **M**: mouse assist on or off (the accessibility setting; off at the start).
//! - **L** (or the pad's West): lock-on on or off (off at the start).
//! - **O** (or the pad's North): the overlay on or off.
//! - **Escape** quits natively.
//!
//! The touch controls (a ring and knob for the stick, a dark disc for the fire button) are
//! drawn with M2's `TouchDraw` over everything else, faint until touched.
//!
//! The overlay: the chosen deer drawn lighter, its window's outer edge (white, fainter as the
//! weight falls) and inner edge (yellow); hidden deer marked red; the bend cone round the
//! reticle (blue); magnetism's turn as pink dots from the reticle; bent arrows yellow; the
//! preset (three squares, Off, Gentle and Strong, the chosen one lit), mouse and lock-on as
//! squares at the top left. The reticle turns red while a target is chosen. The log (stdout
//! natively, the console on the web) reports each change, and every ten seconds the shots
//! fired, bent and hit.

pub mod draw;
pub mod hunt;

use draw::{DISC, Drawing, RING, TOUCH_LAYER, WHITE, round_image, touch_look};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::touch::{
    ButtonSpec, LookSpec, Place, Span, StickSpec, TouchConfig, TouchControls, TouchLayout,
};
use engine_platform::input::{
    ActionMap, Button, DeltaSource, InputEvent, InputFrame, Key, MouseButton, PadButton, PadSlot,
    Stick, StickSource,
};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::image::Image;
use engine_render::scene::Scene;
use engine_ui::touch::TouchDraw;
use hunt::{Hunt, HuntInput, Preset, RATE};

/// Touch ids: the move stick, the look zone, the fire button.
const TOUCH_MOVE: u32 = 1;
const TOUCH_LOOK: u32 = 2;
const TOUCH_FIRE: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    MouseLook,
    TouchLook,
    PadLook,
    KeyLook,
    PadMove,
    TouchMove,
    KeyMove,
    Fire,
    Off,
    Gentle,
    Strong,
    NextPreset,
    MouseAssist,
    LockOn,
    Overlay,
    Quit,
}

/// The scene as a host game.
pub struct Tuning {
    hunt: Hunt,
    drawing: Drawing,
    touch: TouchControls,
    /// The controls' drawing (M2, `docs/spec/ui.md`, "On-screen touch controls").
    touch_draw: TouchDraw,
    overlay: bool,
    quit: bool,
    echo: bool,
}

impl Tuning {
    pub fn new() -> Tuning {
        let mut touch = TouchControls::new(TouchConfig::new(1.0 / f64::from(RATE)));
        let layout = TouchLayout::new()
            .stick(StickSpec::floating(
                TOUCH_MOVE,
                Span::new(0.0, 0.3, 0.4, 1.0),
                Place {
                    anchor: (0.0, 1.0),
                    offset: (90.0, -90.0),
                },
                50.0,
            ))
            .button(ButtonSpec::new(
                TOUCH_FIRE,
                Place {
                    anchor: (1.0, 1.0),
                    offset: (-40.0, -40.0),
                },
                (72.0, 72.0),
            ))
            .look(LookSpec::new(TOUCH_LOOK, Span::new(0.4, 0.0, 1.0, 1.0)));
        touch.add_layout("hunt", layout);
        touch.set_layout("hunt");
        Tuning {
            hunt: Hunt::new(),
            drawing: Drawing::default(),
            touch,
            touch_draw: TouchDraw::new(touch_look(TOUCH_FIRE), TOUCH_LAYER),
            overlay: true,
            quit: false,
            echo: true,
        }
    }

    fn say(&self, line: &str) {
        if !self.echo {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        println!("{line}");
        #[cfg(target_arch = "wasm32")]
        web_sys::console::log_1(&line.into());
    }

    fn preset(&mut self, preset: Preset) {
        self.hunt.set_preset(preset);
        if self.hunt.settings.strength.mouse > 0.0 {
            self.hunt.set_mouse_assist(true);
        }
        self.say(&format!("assist {preset:?}"));
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning::new()
    }
}

impl Game for Tuning {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine aim assist tuning".into(),
            rate_hz: RATE,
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
        map.bind_delta(Action::MouseLook, DeltaSource::MouseMotion);
        map.bind_delta(Action::TouchLook, DeltaSource::Virtual(TOUCH_LOOK));
        map.bind_stick(
            Action::PadLook,
            StickSource::Pad {
                slot: PadSlot::Any,
                stick: Stick::Right,
                dead_zone: 0.15,
            },
        );
        map.bind_stick(
            Action::KeyLook,
            StickSource::Keys {
                left: Button::Key(Key::ArrowLeft),
                right: Button::Key(Key::ArrowRight),
                up: Button::Key(Key::ArrowUp),
                down: Button::Key(Key::ArrowDown),
            },
        );
        map.bind_stick(
            Action::PadMove,
            StickSource::Pad {
                slot: PadSlot::Any,
                stick: Stick::Left,
                dead_zone: 0.25,
            },
        );
        map.bind_stick(Action::TouchMove, StickSource::Virtual(TOUCH_MOVE));
        map.bind_stick(
            Action::KeyMove,
            StickSource::Keys {
                left: Button::Key(Key::KeyA),
                right: Button::Key(Key::KeyD),
                up: Button::Key(Key::KeyW),
                down: Button::Key(Key::KeyS),
            },
        );
        for fire in [
            Button::Mouse(MouseButton::Left),
            Button::Key(Key::Space),
            Button::Pad(PadSlot::Any, PadButton::RightTrigger),
            Button::Virtual(TOUCH_FIRE),
        ] {
            map.bind_button(Action::Fire, fire);
        }
        map.bind_button(Action::Off, Button::Key(Key::Digit1));
        map.bind_button(Action::Gentle, Button::Key(Key::Digit2));
        map.bind_button(Action::Strong, Button::Key(Key::Digit3));
        map.bind_button(
            Action::NextPreset,
            Button::Pad(PadSlot::Any, PadButton::Select),
        );
        map.bind_button(Action::MouseAssist, Button::Key(Key::KeyM));
        map.bind_button(Action::LockOn, Button::Key(Key::KeyL));
        map.bind_button(Action::LockOn, Button::Pad(PadSlot::Any, PadButton::West));
        map.bind_button(Action::Overlay, Button::Key(Key::KeyO));
        map.bind_button(Action::Overlay, Button::Pad(PadSlot::Any, PadButton::North));
        map.bind_button(Action::Quit, Button::Key(Key::Escape));
    }

    fn input(&mut self, event: InputEvent, map: &mut ActionMap<Action>) {
        self.touch.feed(event, map);
    }

    fn touch_controls(&mut self) -> Option<&mut TouchControls> {
        Some(&mut self.touch)
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.touch.step();
        // The controls as screen-pass sprites, once a step after its input, so a knob blends.
        self.drawing.scene.begin_step();
        self.touch_draw.sync(&mut self.drawing.scene, &self.touch);
        let pressed = |a: Action| input.presses(a) > 0;
        if pressed(Action::Off) {
            self.preset(Preset::Off);
        }
        if pressed(Action::Gentle) {
            self.preset(Preset::Gentle);
        }
        if pressed(Action::Strong) {
            self.preset(Preset::Strong);
        }
        if pressed(Action::NextPreset) {
            self.preset(self.hunt.preset.next());
        }
        if pressed(Action::MouseAssist) {
            let on = self.hunt.settings.strength.mouse == 0.0;
            self.hunt.set_mouse_assist(on);
            self.say(&format!("mouse assist {}", if on { "on" } else { "off" }));
        }
        if pressed(Action::LockOn) {
            let on = !self.hunt.settings.strength.lock_on;
            self.hunt.set_lock_on(on);
            self.say(&format!("lock-on {}", if on { "on" } else { "off" }));
        }
        if pressed(Action::Overlay) {
            self.overlay = !self.overlay;
        }
        if pressed(Action::Quit) {
            self.quit = true;
        }
        self.hunt.advance(&HuntInput {
            mouse_look: input.delta(Action::MouseLook),
            touch_look: input.delta(Action::TouchLook),
            pad_look: input.stick(Action::PadLook),
            key_look: input.stick(Action::KeyLook),
            pad_move: input.stick(Action::PadMove),
            touch_move: input.stick(Action::TouchMove),
            key_move: input.stick(Action::KeyMove),
            fire: pressed(Action::Fire),
        });
        if self.hunt.step.is_multiple_of(10 * RATE) {
            let h = &self.hunt;
            self.say(&format!(
                "{} s: {} shots, {} bent, {} hits; last steering class {:?}",
                h.step / RATE,
                h.fired,
                h.bent,
                h.hits,
                h.state.last_class
            ));
        }
    }

    fn draw(&mut self, _alpha: f64, viewport: &Viewport) {
        self.touch.set_viewport(viewport);
        self.drawing
            .draw(&self.hunt, (viewport.width, viewport.height), self.overlay);
    }

    fn scene(&self) -> Option<&Scene> {
        Some(&self.drawing.scene)
    }

    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    fn load(&mut self, graphics: &mut Graphics) {
        let mut atlas = AtlasBuilder::default();
        atlas.add(
            WHITE,
            Image::new((4, 4), vec![255; 64]).expect("a 4 by 4 image"),
        );
        atlas.add(DISC, round_image(0.0));
        atlas.add(RING, round_image(0.7));
        if let Err(e) = graphics.renderer.load_atlas(graphics.gpu, &atlas) {
            self.say(&format!("aim-tuning: {e}"));
        }
    }

    fn focus_changed(&mut self, _focused: bool) {}

    fn wants_quit(&self) -> bool {
        self.quit
    }

    fn mouse_look(&self) -> bool {
        true
    }
}

/// The web build's entry point.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    if let Err(error) = engine_host::run(Tuning::new()) {
        web_sys::console::error_1(&error.into());
    }
}
