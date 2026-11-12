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

// The input hook and on-screen controls (track G, M2; `DECISIONS.md`, 2026-11-11, "Track G,
// M2 on-screen controls as built": the game trait gains one optional method that receives
// each input event; a game with touch controls owns them and feeds events through them, and
// the host flushes the controls before each step).

use engine_platform::input::touch::{
    Area, ButtonSpec, Claim, Place, TouchConfig, TouchControls, TouchLayout,
};
use engine_platform::input::{MouseButton, PointerKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Touch {
    /// On the on-screen button.
    Fire,
    /// Any finger the controls leave to the world.
    Poke,
}

const FIRE: u32 = 1;

/// A game with one on-screen button, Fire, 100 points square in the view's bottom-right
/// corner (860..960, 440..540). It records every event its hook is given, and each step's
/// Fire and Poke.
struct Thumbs {
    controls: TouchControls,
    seen: Vec<InputEvent>,
    steps: Vec<(ButtonState, bool)>,
    /// Clears the controls' layout during this step (counted from 1), with no event after.
    clear_at: Option<usize>,
}

use engine_platform::input::ButtonState;

impl Thumbs {
    fn new() -> Thumbs {
        let mut controls = TouchControls::new(TouchConfig::new(1.0 / 60.0));
        let view = Area::new(0.0, 0.0, 960.0, 540.0);
        controls.set_view(view, view);
        controls.add_layout(
            "play",
            TouchLayout::new().button(ButtonSpec::new(
                FIRE,
                Place::new((1.0, 1.0), (0.0, 0.0)),
                (100.0, 100.0),
            )),
        );
        controls.set_layout("play");
        Thumbs {
            controls,
            seen: Vec::new(),
            steps: Vec::new(),
            clear_at: None,
        }
    }
}

impl Game for Thumbs {
    type Action = Touch;

    fn config(&self) -> Config {
        Config {
            title: "thumbs".into(),
            rate_hz: 60,
            max_frame_ns: 250 * MS,
            max_steps: 8,
            fit: FIT,
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Touch>) {
        map.bind_button(Touch::Fire, Button::Virtual(FIRE));
        map.bind_button(Touch::Poke, Button::Touch);
    }

    fn input(&mut self, event: InputEvent, map: &mut ActionMap<Touch>) {
        self.seen.push(event);
        self.controls.feed(event, map);
    }

    fn touch_controls(&mut self) -> Option<&mut TouchControls> {
        Some(&mut self.controls)
    }

    fn step(&mut self, input: &InputFrame<Touch>) {
        self.steps
            .push((input.button(Touch::Fire), input.held(Touch::Poke)));
        self.controls.step();
        if self.clear_at == Some(self.steps.len()) {
            self.controls.clear_layout();
        }
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn focus_changed(&mut self, _focused: bool) {}
}

fn thumbs() -> (Runner<Thumbs, FakeClock>, FakeClock) {
    let clock = FakeClock::new(1_000 * MS);
    let mut runner = Runner::new(Thumbs::new(), clock.clone(), 1920, 1080);
    runner.frame();
    (runner, clock)
}

fn finger_down(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerDown {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x,
        y,
    }
}

fn finger_up(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerUp {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x,
        y,
    }
}

const FIRE_PRESSED: ButtonState = ButtonState {
    held: true,
    presses: 1,
    releases: 0,
};
const FIRE_HELD: ButtonState = ButtonState {
    held: true,
    presses: 0,
    releases: 0,
};
const FIRE_RELEASED: ButtonState = ButtonState {
    held: false,
    presses: 0,
    releases: 1,
};

#[test]
fn a_game_is_given_each_event_on_its_way_to_the_map() {
    let (mut r, clock) = thumbs();
    let events = [
        space_down(),
        finger_down(1, 900.0, 500.0),
        finger_down(2, 100.0, 100.0),
    ];
    for event in events {
        r.handle(event);
    }
    assert_eq!(r.game().seen, events, "every event, in order");
    clock.advance(STEP_NS);
    r.frame();
    // The game's controls took the first finger and left the second to the world.
    assert_eq!(r.game().steps, [(FIRE_PRESSED, true)]);
    assert_eq!(r.game().controls.claim(1), Some(Claim::Button(FIRE)));
    assert_eq!(r.game().controls.claim(2), Some(Claim::World));
    r.handle(finger_up(1, 900.0, 500.0));
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(r.game().steps[1], (FIRE_RELEASED, true));
}

#[test]
fn losing_focus_goes_through_the_games_hook_too() {
    let (mut r, clock) = thumbs();
    r.handle(finger_down(1, 900.0, 500.0));
    clock.advance(STEP_NS);
    r.frame();
    r.set_focused(false);
    assert_eq!(r.game().seen.last(), Some(&InputEvent::FocusLost));
    assert_eq!(
        r.game().controls.claim(1),
        Some(Claim::Dropped),
        "so the controls let go with the map"
    );
    r.set_focused(true);
    clock.advance(STEP_NS);
    r.frame();
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(r.game().steps.last(), Some(&(FIRE_RELEASED, false)));
}

#[test]
fn the_host_flushes_the_games_controls_before_each_step() {
    let (mut r, clock) = thumbs();
    r.game_mut().clear_at = Some(2);
    r.handle(finger_down(1, 900.0, 500.0));
    // Three steps with no further event. During the second the game drops its layout, which
    // leaves Fire's release waiting inside the controls; the third step's frame has it.
    for _ in 0..3 {
        clock.advance(STEP_NS);
        r.frame();
    }
    assert_eq!(
        r.game().steps,
        [
            (FIRE_PRESSED, false),
            (FIRE_HELD, false),
            (FIRE_RELEASED, false)
        ]
    );
}

#[test]
fn several_steps_in_one_frame_are_each_flushed() {
    let (mut r, clock) = thumbs();
    r.game_mut().clear_at = Some(1);
    r.handle(finger_down(1, 900.0, 500.0));
    clock.advance(2 * STEP_NS);
    assert_eq!(r.frame().steps, 2);
    assert_eq!(
        r.game().steps,
        [(FIRE_PRESSED, false), (FIRE_RELEASED, false)],
        "the release made in the first step reaches the second, in the same frame"
    );
}

// The window's scale factor (track G, M2: sizes in points; `DECISIONS.md`, 2026-11-11,
// "Track G, M2 on-screen controls as built"). The host reads winit's scale factor and the
// runner fits it into the viewport, like the safe area.

#[test]
fn a_point_is_one_logical_pixel_until_the_host_reports_a_scale_factor() {
    let (r, _clock) = runner();
    assert_eq!(r.scale_factor(), None);
    assert_eq!(r.viewport().point, 1.0);
}

#[test]
fn the_scale_factor_reaches_the_games_viewport_and_survives_resizes_and_the_safe_area() {
    use engine_platform::viewport::SafeArea;
    let (mut r, _clock) = runner();
    // 1280x720 shows the 960x540 view at 4/3 device pixels per logical pixel: at 2 device
    // pixels to the point, a point is 1.5 logical pixels.
    r.set_scale_factor(2.0);
    assert_eq!(r.scale_factor(), Some(2.0));
    assert!((r.viewport().point - 1.5).abs() < 1e-12);
    r.frame();
    let drawn = r.game().calls.iter().rev().find_map(|c| match c {
        Call::Draw { viewport, .. } => Some(*viewport),
        _ => None,
    });
    assert_eq!(drawn.unwrap().point, r.viewport().point);
    r.resize(1920, 1080);
    assert_eq!(r.viewport().point, 1.0, "2 device pixels per logical pixel");
    let notch = SafeArea {
        left: 88,
        ..SafeArea::ZERO
    };
    r.set_safe_area(notch);
    assert_eq!(
        r.viewport(),
        &fit(FIT, 1920, 1080)
            .with_safe_area((1920, 1080), notch)
            .with_scale_factor(2.0)
    );
    // A factor that makes no sense leaves a point at one logical pixel.
    r.set_scale_factor(0.0);
    assert_eq!(r.viewport().point, 1.0);
    r.resize(1280, 720);
    assert_eq!(r.viewport().point, 1.0);
}

#[test]
fn a_games_controls_are_sized_in_points_from_the_runners_viewport() {
    let (mut r, _clock) = thumbs();
    // 1920x1080 shows the view at 2 device pixels per logical pixel; at 3 to the point, a
    // point is 1.5 logical pixels, so the 100 point Fire is 150 logical pixels: 300 device
    // pixels, which is 100 points.
    r.set_scale_factor(3.0);
    let viewport = *r.viewport();
    r.game_mut().controls.set_viewport(&viewport);
    assert_eq!(
        r.game().controls.area(0),
        Some(Area::new(810.0, 390.0, 150.0, 150.0))
    );
}
