//! The host's debug keys (track A; `DECISIONS.md`, 2026-11-17, "Track A: the host catches F3"
//! and "Track A step 4"): F3 shows and hides the debug overlay; F4 pauses, F5 steps once while
//! paused, F6 cycles the speed. The runner catches them before the game's input, with
//! `debug-view` on.

#![cfg(feature = "debug-view")]

use engine_host::{Config, Game, GraphicsConfig, Runner};
use engine_platform::input::{ActionMap, InputEvent, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_testkit::clock::FakeClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Keeps every input event it is given, and counts its steps.
#[derive(Default)]
struct Heard {
    events: Vec<InputEvent>,
    steps: u32,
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

    fn step(&mut self, _: &InputFrame<()>) {
        self.steps += 1;
    }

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
fn the_game_never_hears_f3_but_hears_a_key_that_is_not_the_hosts() {
    let mut r = runner();
    r.handle(down(Key::F3, false));
    r.handle(down(Key::F3, true));
    r.handle(InputEvent::KeyUp { key: Key::F3 });
    // F8 is not the host's (F7 became the arc preview's, track C step 5).
    r.handle(down(Key::F8, false));
    r.handle(InputEvent::KeyUp { key: Key::F8 });
    assert_eq!(
        r.game().events,
        [down(Key::F8, false), InputEvent::KeyUp { key: Key::F8 }]
    );
}

// Step 4 (`DECISIONS.md`, 2026-11-17, "Track A step 4"): pause, frame-step and slow motion.

/// One fixed step at 60 Hz, in nanoseconds (rounded up, so whole steps land).
const STEP_NS: u64 = 16_666_667;

fn timed() -> (Runner<Heard, FakeClock>, FakeClock) {
    let clock = FakeClock::new(0);
    let mut r = Runner::new(Heard::default(), clock.clone(), 1280, 720);
    r.frame(); // the first frame starts the clock
    (r, clock)
}

/// Lets `steps` steps of real time pass, then runs a frame; the steps the game ran in it.
fn run(r: &mut Runner<Heard, FakeClock>, clock: &FakeClock, steps: u64) -> u32 {
    let before = r.game().steps;
    clock.advance(steps * STEP_NS);
    r.frame();
    r.game().steps - before
}

fn press(r: &mut Runner<Heard, FakeClock>, key: Key) {
    r.handle(down(key, false));
    r.handle(InputEvent::KeyUp { key });
}

#[test]
fn f4_pauses_the_steps_and_f4_again_resumes_without_catching_up() {
    let (mut r, clock) = timed();
    assert_eq!(run(&mut r, &clock, 4), 4);
    press(&mut r, Key::F4);
    assert!(r.debug_paused());
    assert_eq!(run(&mut r, &clock, 4), 0, "paused");
    press(&mut r, Key::F4);
    assert!(!r.debug_paused());
    assert_eq!(
        run(&mut r, &clock, 4),
        4,
        "the paused time is never caught up"
    );
}

#[test]
fn paused_the_draw_fraction_holds() {
    let (mut r, clock) = timed();
    clock.advance(STEP_NS + STEP_NS / 2);
    let before = r.frame().alpha;
    press(&mut r, Key::F4);
    clock.advance(STEP_NS / 3);
    assert_eq!(r.frame().alpha, before);
}

#[test]
fn f5_runs_one_step_per_press_while_paused_and_nothing_while_running() {
    let (mut r, clock) = timed();
    press(&mut r, Key::F4);
    press(&mut r, Key::F5);
    assert_eq!(run(&mut r, &clock, 4), 1, "one press, one step");
    press(&mut r, Key::F5);
    press(&mut r, Key::F5);
    assert_eq!(
        run(&mut r, &clock, 0),
        2,
        "two presses, two steps, with no time passing"
    );
    assert_eq!(run(&mut r, &clock, 4), 0, "then paused again");
    press(&mut r, Key::F4);
    press(&mut r, Key::F5);
    assert_eq!(run(&mut r, &clock, 4), 4, "running, F5 adds nothing");
}

#[test]
fn f6_cycles_the_speed_through_a_half_a_quarter_an_eighth_and_back() {
    let (mut r, clock) = timed();
    assert_eq!(r.debug_speed(), 1);
    press(&mut r, Key::F6);
    assert_eq!(r.debug_speed(), 2);
    assert_eq!(run(&mut r, &clock, 8), 4, "half speed");
    press(&mut r, Key::F6);
    assert_eq!(r.debug_speed(), 4);
    assert_eq!(run(&mut r, &clock, 16), 4, "a quarter");
    press(&mut r, Key::F6);
    assert_eq!(r.debug_speed(), 8);
    assert_eq!(run(&mut r, &clock, 32), 4, "an eighth");
    press(&mut r, Key::F6);
    assert_eq!(r.debug_speed(), 1);
    assert_eq!(run(&mut r, &clock, 4), 4, "full speed again");
}

#[test]
fn slowed_no_time_is_lost_across_frames() {
    // At an eighth, 4 frames of 3 steps' time each make 12 steps' time: one and a half steps.
    let (mut r, clock) = timed();
    for _ in 0..3 {
        press(&mut r, Key::F6);
    }
    let ran: u32 = (0..4).map(|_| run(&mut r, &clock, 3)).sum();
    assert_eq!(ran, 1);
    assert_eq!(
        run(&mut r, &clock, 4),
        1,
        "the half step carried, then half a step more"
    );
}

#[test]
fn the_game_never_hears_f4_f5_or_f6() {
    let mut r = runner();
    for key in [Key::F4, Key::F5, Key::F6] {
        r.handle(down(key, false));
        r.handle(down(key, true));
        r.handle(InputEvent::KeyUp { key });
    }
    assert!(r.game().events.is_empty(), "{:?}", r.game().events);
}

#[test]
fn held_keys_repeats_do_nothing() {
    let mut r = runner();
    r.handle(down(Key::F4, false));
    r.handle(down(Key::F4, true));
    assert!(
        r.debug_paused(),
        "one press, one pause; the repeat didn't resume"
    );
    r.handle(down(Key::F6, false));
    r.handle(down(Key::F6, true));
    assert_eq!(r.debug_speed(), 2);
}

// Track C step 5 (`DECISIONS.md`, 2026-11-18, "Track C step 5, the arc preview"): F7 toggles the
// controller's arc preview, which the game draws with the overlay.

#[test]
fn f7_flips_the_arc_preview_and_the_game_never_hears_it() {
    let mut r = runner();
    assert!(!r.debug_arcs());
    r.handle(down(Key::F7, false));
    assert!(r.debug_arcs());
    r.handle(down(Key::F7, true));
    r.handle(InputEvent::KeyUp { key: Key::F7 });
    assert!(r.debug_arcs(), "a repeat or a release changes nothing");
    r.handle(down(Key::F7, false));
    assert!(!r.debug_arcs());
    assert!(r.game().events.is_empty(), "{:?}", r.game().events);
    assert!(!r.debug_shown(), "F7 leaves the overlay as it was");
}

/// Track D+Q step 6c (`DECISIONS.md`, 2026-11-30, "Track D+Q step 6, the agent tools and the rough
/// report"): a game can ask for the overlay (an agent's `debug.view`), shown with F3 or without it.
struct Wants(bool);

impl Game for Wants {
    type Action = ();

    fn config(&self) -> Config {
        Heard::default().config()
    }

    fn bind(&self, _: &mut ActionMap<()>) {}

    fn step(&mut self, _: &InputFrame<()>) {}

    fn draw(&mut self, _: f64, _: &Viewport) {}

    fn focus_changed(&mut self, _: bool) {}

    fn debug_view(&self) -> bool {
        self.0
    }
}

#[test]
fn a_game_can_ask_for_the_overlay() {
    let shown = |wants| Runner::new(Wants(wants), FakeClock::new(0), 1280, 720).debug_shown();
    assert!(shown(true), "asked for, it shows without F3");
    assert!(!shown(false), "not asked for, it waits for F3");
}
