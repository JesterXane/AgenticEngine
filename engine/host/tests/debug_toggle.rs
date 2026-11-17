//! F3 shows and hides the debug overlay (track A; `DECISIONS.md`, 2026-11-17, "Track A: the
//! host catches F3"): the runner catches it before the game's input, with `debug-view` on.

#![cfg(feature = "debug-view")]

use engine_host::{Config, Game, GraphicsConfig, Runner};
use engine_platform::input::{ActionMap, InputEvent, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_testkit::clock::FakeClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Keeps every input event it is given.
#[derive(Default)]
struct Heard {
    events: Vec<InputEvent>,
}

impl Game for Heard {
    type Action = ();

    fn config(&self) -> Config {
        Config {
            title: "heard".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: 960.0,
                height: 540.0,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, _: &mut ActionMap<()>) {}

    fn input(&mut self, event: InputEvent, _: &mut ActionMap<()>) {
        self.events.push(event);
    }

    fn step(&mut self, _: &InputFrame<()>) {}

    fn draw(&mut self, _: f64, _: &Viewport) {}

    fn focus_changed(&mut self, _: bool) {}
}

fn runner() -> Runner<Heard, FakeClock> {
    Runner::new(Heard::default(), FakeClock::new(0), 1280, 720)
}

fn down(key: Key, repeat: bool) -> InputEvent {
    InputEvent::KeyDown { key, repeat }
}

#[test]
fn the_overlay_starts_hidden_and_each_f3_press_flips_it() {
    let mut r = runner();
    assert!(!r.debug_shown());
    r.handle(down(Key::F3, false));
    assert!(r.debug_shown());
    r.handle(InputEvent::KeyUp { key: Key::F3 });
    assert!(r.debug_shown(), "a release changes nothing");
    r.handle(down(Key::F3, false));
    assert!(!r.debug_shown());
}

#[test]
fn a_held_f3s_repeats_flip_nothing() {
    let mut r = runner();
    r.handle(down(Key::F3, false));
    r.handle(down(Key::F3, true));
    r.handle(down(Key::F3, true));
    assert!(r.debug_shown());
}

#[test]
fn the_game_never_hears_f3_but_hears_every_other_key() {
    let mut r = runner();
    r.handle(down(Key::F3, false));
    r.handle(down(Key::F3, true));
    r.handle(InputEvent::KeyUp { key: Key::F3 });
    r.handle(down(Key::F4, false));
    r.handle(InputEvent::KeyUp { key: Key::F4 });
    assert_eq!(
        r.game().events,
        [down(Key::F4, false), InputEvent::KeyUp { key: Key::F4 }]
    );
}
