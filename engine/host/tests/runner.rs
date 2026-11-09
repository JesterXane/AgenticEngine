//! The runner: clock, pacer, action map, fit and focus, without a window.

use engine_host::{Config, Game, GraphicsConfig, Runner};
use engine_platform::input::{ActionMap, Button, InputEvent, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport, fit};
use engine_testkit::clock::FakeClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MS: u64 = 1_000_000;
const STEP_NS: u64 = 16_666_667;
const FIT: Fit = Fit::Fixed {
    width: 960.0,
    height: 540.0,
    max_scale: 4.0,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    Jump,
}

#[derive(Debug, PartialEq)]
enum Call {
    Step { jump_presses: u32, jump_held: bool },
    Draw { alpha: f64, viewport: Viewport },
    Focus(bool),
    Presented,
}

#[derive(Default)]
struct Recorder {
    calls: Vec<Call>,
    quit: bool,
}

impl Recorder {
    fn steps(&self) -> Vec<&Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::Step { .. }))
            .collect()
    }
}

impl Game for Recorder {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "recorder".into(),
            rate_hz: 60,
            max_frame_ns: 250 * MS,
            max_steps: 8,
            fit: FIT,
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        map.bind_button(Action::Jump, Button::Key(Key::Space));
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.calls.push(Call::Step {
            jump_presses: input.presses(Action::Jump),
            jump_held: input.held(Action::Jump),
        });
    }

    fn draw(&mut self, alpha: f64, viewport: &Viewport) {
        self.calls.push(Call::Draw {
            alpha,
            viewport: *viewport,
        });
    }

    fn focus_changed(&mut self, focused: bool) {
        self.calls.push(Call::Focus(focused));
    }

    fn after_present(&mut self) {
        self.calls.push(Call::Presented);
    }

    fn wants_quit(&self) -> bool {
        self.quit
    }
}

fn runner() -> (Runner<Recorder, FakeClock>, FakeClock) {
    let clock = FakeClock::new(1_000 * MS);
    (
        Runner::new(Recorder::default(), clock.clone(), 1280, 720),
        clock,
    )
}

fn space_down() -> InputEvent {
    InputEvent::KeyDown {
        key: Key::Space,
        repeat: false,
    }
}

#[test]
fn each_frame_runs_the_due_steps_then_draws() {
    let (mut r, clock) = runner();
    r.frame();
    clock.advance(2 * STEP_NS + STEP_NS / 2);
    let frame = r.frame();
    assert_eq!(frame.steps, 2);
    let calls = &r.game().calls;
    assert_eq!(calls.len(), 4, "draw, step, step, draw: {calls:?}");
    assert!(matches!(calls[0], Call::Draw { alpha, .. } if alpha == 0.0));
    assert!(matches!(calls[1], Call::Step { .. }));
    assert!(matches!(calls[2], Call::Step { .. }));
    assert!(matches!(calls[3], Call::Draw { alpha, .. } if alpha == frame.alpha));
    assert_eq!(r.dt(), 1.0 / 60.0);
}

#[test]
fn input_goes_through_the_games_bindings() {
    let (mut r, clock) = runner();
    r.frame();
    r.handle(space_down());
    clock.advance(2 * STEP_NS);
    r.frame();
    assert_eq!(
        r.game().steps(),
        [
            &Call::Step {
                jump_presses: 1,
                jump_held: true
            },
            &Call::Step {
                jump_presses: 0,
                jump_held: true
            }
        ],
        "the press goes to the frame's first step"
    );
}

#[test]
fn draws_get_the_fitted_viewport_and_resizes_refit_it() {
    let (mut r, _clock) = runner();
    assert_eq!(*r.viewport(), fit(FIT, 1280, 720));
    r.resize(1280, 800);
    assert_eq!(*r.viewport(), fit(FIT, 1280, 800));
    r.frame();
    assert_eq!(
        r.game().calls.last(),
        Some(&Call::Draw {
            alpha: 0.0,
            viewport: fit(FIT, 1280, 800)
        })
    );
}

#[test]
fn losing_focus_tells_the_game_releases_input_and_stops_stepping() {
    let (mut r, clock) = runner();
    r.frame();
    r.handle(space_down());
    clock.advance(STEP_NS);
    r.frame();
    assert!(r.is_focused());
    r.set_focused(false);
    assert!(!r.is_focused());
    assert_eq!(r.game().calls.last(), Some(&Call::Focus(false)));
    clock.advance(10 * STEP_NS);
    assert_eq!(r.frame().steps, 0);
    assert_eq!(r.game().steps().len(), 1);
    assert!(
        matches!(r.game().calls.last(), Some(Call::Draw { .. })),
        "it still draws, so the game can show its pause screen"
    );

    r.set_focused(true);
    assert_eq!(r.game().calls.last(), Some(&Call::Focus(true)));
    clock.advance(1_000 * MS);
    assert_eq!(r.frame().steps, 0, "the paused time is not caught up");
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(
        r.game().steps().last(),
        Some(&&Call::Step {
            jump_presses: 0,
            jump_held: false
        }),
        "focus loss released the key"
    );
}

#[test]
fn repeated_focus_reports_are_ignored() {
    let (mut r, _clock) = runner();
    r.set_focused(true);
    r.set_focused(false);
    r.set_focused(false);
    let focus_calls = r
        .game()
        .calls
        .iter()
        .filter(|c| matches!(c, Call::Focus(_)))
        .count();
    assert_eq!(focus_calls, 1);
}

#[test]
fn the_runner_reports_the_games_quit_request_and_config() {
    let (mut r, _clock) = runner();
    assert!(!r.wants_quit());
    r.game_mut().quit = true;
    assert!(r.wants_quit());
    assert_eq!(r.config().title, "recorder");
}

#[test]
fn after_presenting_the_host_tells_the_game_so_it_can_flush_its_saves() {
    let (mut r, clock) = runner();
    clock.advance(STEP_NS);
    r.frame();
    assert!(
        !r.game().calls.contains(&Call::Presented),
        "a frame alone isn't presented"
    );
    r.after_present();
    assert_eq!(r.game().calls.last(), Some(&Call::Presented));
}

#[test]
fn the_safe_area_reaches_the_games_viewport_and_survives_a_resize() {
    use engine_platform::viewport::{Insets, SafeArea};
    let (mut r, _clock) = runner();
    assert_eq!(r.viewport().safe, Insets::ZERO);
    // 1280x720 shows the 960x540 view at 4/3 device pixels per logical pixel, with no bars.
    let notch = SafeArea {
        left: 88,
        ..SafeArea::ZERO
    };
    r.set_safe_area(notch);
    assert_eq!(r.viewport().safe.left, 66.0);
    r.frame();
    let drawn = r.game().calls.iter().rev().find_map(|c| match c {
        Call::Draw { viewport, .. } => Some(*viewport),
        _ => None,
    });
    assert_eq!(drawn.unwrap().safe.left, 66.0);
    r.resize(1920, 1080);
    assert_eq!(
        r.viewport().safe.left,
        44.0,
        "2 device pixels per logical pixel"
    );
    assert_eq!(
        r.viewport(),
        &fit(FIT, 1920, 1080).with_safe_area((1920, 1080), notch)
    );
}
