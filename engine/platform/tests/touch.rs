//! On-screen touch controls (track G, M2 step 2; `DECISIONS.md`, "Track G wave 2: M2, M5, M6
//! rest, M7, M9 and M13"; design `docs/design/g-controls-fpview.md`, M2-Q1 to Q6): fingers
//! claimed at event time and turned into virtual sources, checked through the `ActionMap`'s
//! frames. Written before the code; not yet run.

use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_platform::input::touch::*;
use engine_platform::input::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Move,
    Aim,
    Fire,
    Jump,
    Crouch,
    /// Bound to `Button::Touch`: what a finger in the world does.
    Poke,
    /// Bound to a key, to show other devices pass through.
    Pause,
}

impl StateHash for Act {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

const MOVE: u32 = 1;
const FIRE: u32 = 2;
const JUMP: u32 = 3;
const CROUCH: u32 = 4;
const LOOK: u32 = 5;

const VIEW: Area = Area::new(0.0, 0.0, 800.0, 400.0);
const STEP: f64 = 1.0 / 60.0;

/// The left half of the view, and the right half.
const LEFT: Span = Span::new(0.0, 0.0, 0.5, 1.0);
const RIGHT: Span = Span::new(0.5, 0.0, 1.0, 1.0);

/// A floating stick in the left half (radius 64, dead zone 0.25, so 40 px is exactly half);
/// Fire at (700..780, 300..380); Jump at (600..680, 300..380), which fingers can slide onto;
/// Crouch, a toggle, at (720..780, 20..80); and a look zone over the right half.
fn walk() -> TouchLayout {
    TouchLayout::new()
        .stick(StickSpec::floating(
            MOVE,
            LEFT,
            Place::new((0.0, 1.0), (40.0, -40.0)),
            64.0,
        ))
        .button(ButtonSpec::new(
            FIRE,
            Place::new((1.0, 1.0), (-20.0, -20.0)),
            (80.0, 80.0),
        ))
        .button(
            ButtonSpec::new(JUMP, Place::new((1.0, 1.0), (-120.0, -20.0)), (80.0, 80.0)).slide_on(),
        )
        .button(
            ButtonSpec::new(CROUCH, Place::new((1.0, 0.0), (-20.0, 20.0)), (60.0, 60.0)).toggle(),
        )
        .look(LookSpec::new(LOOK, RIGHT))
}

fn controls_with(layout: TouchLayout) -> TouchControls {
    let mut controls = TouchControls::new(TouchConfig::new(STEP));
    controls.set_view(VIEW, VIEW);
    controls.add_layout("walk", layout);
    controls.set_layout("walk");
    controls
}

fn controls() -> TouchControls {
    controls_with(walk())
}

fn map() -> ActionMap<Act> {
    let mut map = ActionMap::new();
    map.bind_stick(Act::Move, StickSource::Virtual(MOVE));
    map.bind_delta(Act::Aim, DeltaSource::Virtual(LOOK));
    map.bind_button(Act::Fire, Button::Virtual(FIRE));
    map.bind_button(Act::Jump, Button::Virtual(JUMP));
    map.bind_button(Act::Crouch, Button::Virtual(CROUCH));
    map.bind_button(Act::Poke, Button::Touch);
    map.bind_button(Act::Pause, Button::Key(Key::Escape));
    map
}

fn down(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerDown {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x,
        y,
    }
}

fn moved(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerMoved {
        id,
        kind: PointerKind::Touch,
        x,
        y,
    }
}

fn up(id: u64, x: f64, y: f64) -> InputEvent {
    InputEvent::PointerUp {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x,
        y,
    }
}

fn gone(id: u64) -> InputEvent {
    InputEvent::PointerGone { id }
}

/// One step as the host and game run it: the step's events go through the controls into the
/// map, the map gives the step's frame, then the controls take their own step.
fn feed(
    controls: &mut TouchControls,
    map: &mut ActionMap<Act>,
    events: &[InputEvent],
) -> InputFrame<Act> {
    for &event in events {
        controls.feed(event, map);
    }
    controls.flush_into(map);
    let frame = map.take_step();
    controls.step();
    frame
}

/// What the controls pass on for `events`.
fn passed(controls: &mut TouchControls, events: &[InputEvent]) -> Vec<InputEvent> {
    let mut out = Vec::new();
    for &event in events {
        controls.handle(event, &mut out);
    }
    out
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-12 && (a.1 - b.1).abs() < 1e-12
}

const HELD: ButtonState = ButtonState {
    held: true,
    presses: 0,
    releases: 0,
};
const PRESSED: ButtonState = ButtonState {
    held: true,
    presses: 1,
    releases: 0,
};
const RELEASED: ButtonState = ButtonState {
    held: false,
    presses: 0,
    releases: 1,
};
const IDLE: ButtonState = ButtonState {
    held: false,
    presses: 0,
    releases: 0,
};

// Passing through.

#[test]
fn without_a_layout_every_event_passes_unchanged() {
    let mut controls = TouchControls::new(TouchConfig::new(STEP));
    controls.set_view(VIEW, VIEW);
    let events = [
        down(1, 740.0, 340.0),
        moved(1, 741.0, 340.0),
        up(1, 741.0, 340.0),
        gone(1),
        InputEvent::Wheel { dx: 0.0, dy: 1.0 },
    ];
    assert_eq!(passed(&mut controls, &events), events);
    assert_eq!(controls.layout(), None);
}

#[test]
fn keys_pads_mice_and_pens_pass_unchanged() {
    let mut controls = controls();
    let events = [
        InputEvent::KeyDown {
            key: Key::Escape,
            repeat: false,
        },
        InputEvent::PadButtonDown {
            pad: 0,
            button: PadButton::South,
        },
        // A mouse and a pen pressing where Fire is: on-screen controls are for fingers.
        InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x: 740.0,
            y: 340.0,
        },
        InputEvent::PointerDown {
            id: 1,
            kind: PointerKind::Pen,
            button: MouseButton::Left,
            x: 740.0,
            y: 340.0,
        },
        InputEvent::PointerMoved {
            id: 0,
            kind: PointerKind::Mouse,
            x: 741.0,
            y: 340.0,
        },
        InputEvent::PointerGone { id: 0 },
    ];
    assert_eq!(passed(&mut controls, &events), events);
}

#[test]
fn a_finger_outside_every_control_belongs_to_the_world() {
    // A layout without a look zone: the right half's free space is the world.
    let layout = TouchLayout::new().button(ButtonSpec::new(
        FIRE,
        Place::new((1.0, 1.0), (-20.0, -20.0)),
        (80.0, 80.0),
    ));
    let mut controls = controls_with(layout);
    let mut map = map();
    let frame = feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
    assert_eq!(frame.button(Act::Poke), PRESSED);
    assert_eq!(frame.button(Act::Fire), IDLE);
    assert!(frame.pointer(1).is_some());
    assert_eq!(frame.pointer_presses().len(), 1);
    assert_eq!(controls.claim(1), Some(Claim::World));
    let frame = feed(&mut controls, &mut map, &[up(1, 500.0, 100.0), gone(1)]);
    assert_eq!(frame.button(Act::Poke), RELEASED);
    assert_eq!(controls.claim(1), None);
}

// Buttons.

#[test]
fn a_button_presses_on_touch_down_and_releases_on_lift() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(&mut controls, &mut map, &[down(1, 740.0, 340.0)]);
    assert_eq!(frame.button(Act::Fire), PRESSED, "down, not release");
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
    assert_eq!(feed(&mut controls, &mut map, &[]).button(Act::Fire), HELD);
    let frame = feed(&mut controls, &mut map, &[up(1, 740.0, 340.0), gone(1)]);
    assert_eq!(frame.button(Act::Fire), RELEASED);
}

#[test]
fn a_claimed_finger_is_never_a_pointer_and_never_matches_touch() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[down(1, 740.0, 340.0), moved(1, 742.0, 341.0)],
    );
    assert!(frame.pointers().is_empty());
    assert!(frame.pointer_presses().is_empty());
    assert_eq!(frame.button(Act::Poke), IDLE);
    let frame = feed(&mut controls, &mut map, &[up(1, 742.0, 341.0), gone(1)]);
    assert!(frame.pointers().is_empty());
    assert!(frame.pointer_presses().is_empty());
    assert_eq!(frame.button(Act::Poke), IDLE);
}

#[test]
fn a_claimed_finger_passes_no_pointer_events_on() {
    let mut controls = controls();
    let out = passed(
        &mut controls,
        &[
            down(1, 740.0, 340.0),
            moved(1, 742.0, 341.0),
            up(1, 742.0, 341.0),
        ],
    );
    assert!(
        out.iter().all(|e| !matches!(
            e,
            InputEvent::PointerDown { .. }
                | InputEvent::PointerMoved { .. }
                | InputEvent::PointerUp { .. }
        )),
        "{out:?}"
    );
    assert!(out.contains(&InputEvent::VirtualDown { id: FIRE }));
    assert!(out.contains(&InputEvent::VirtualUp { id: FIRE }));
}

#[test]
fn a_claimed_finger_counts_as_using_touch() {
    let mut controls = controls();
    let mut map = map();
    let key = InputEvent::KeyDown {
        key: Key::Escape,
        repeat: false,
    };
    assert_eq!(
        feed(&mut controls, &mut map, &[key]).last_device(),
        Some(Device::Keyboard)
    );
    // The thumb lands on the floating stick: no stick value yet, but touch was used.
    let frame = feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.last_device(), Some(Device::Touch));
}

#[test]
fn a_tap_on_a_button_shorter_than_a_step_still_counts() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[down(1, 740.0, 340.0), up(1, 740.0, 340.0), gone(1)],
    );
    assert_eq!(
        frame.button(Act::Fire),
        ButtonState {
            held: false,
            presses: 1,
            releases: 1
        }
    );
}

#[test]
fn two_fingers_on_one_button_are_one_press_held_until_both_lift() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[down(1, 740.0, 340.0), down(2, 710.0, 310.0)],
    );
    assert_eq!(frame.button(Act::Fire), PRESSED);
    assert_eq!(
        feed(&mut controls, &mut map, &[up(1, 740.0, 340.0)]).button(Act::Fire),
        HELD
    );
    assert_eq!(
        feed(&mut controls, &mut map, &[up(2, 710.0, 310.0)]).button(Act::Fire),
        RELEASED
    );
}

#[test]
fn a_finger_sliding_off_its_button_holds_it_until_it_lifts() {
    let mut controls = controls();
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 740.0, 340.0)]);
    // Off Fire, across the look zone: still Fire's finger, so no look and no poke.
    let frame = feed(&mut controls, &mut map, &[moved(1, 500.0, 100.0)]);
    assert_eq!(frame.button(Act::Fire), HELD);
    assert_eq!(frame.delta(Act::Aim), (0.0, 0.0));
    assert_eq!(frame.button(Act::Poke), IDLE);
    let frame = feed(&mut controls, &mut map, &[up(1, 500.0, 100.0)]);
    assert_eq!(frame.button(Act::Fire), RELEASED);
}

#[test]
fn sliding_onto_a_button_presses_it_only_if_the_button_allows() {
    let mut controls = controls();
    let mut map = map();
    // Crouch's finger slides down onto Fire (no slide-on), then along onto Jump (slide-on).
    feed(&mut controls, &mut map, &[down(1, 750.0, 50.0)]);
    let frame = feed(&mut controls, &mut map, &[moved(1, 740.0, 340.0)]);
    assert_eq!(frame.button(Act::Fire), IDLE, "Fire doesn't take slides");
    let frame = feed(&mut controls, &mut map, &[moved(1, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), PRESSED);
    assert_eq!(feed(&mut controls, &mut map, &[]).button(Act::Jump), HELD);
    // Leaving Jump releases it; the finger is still Crouch's.
    let frame = feed(&mut controls, &mut map, &[moved(1, 640.0, 200.0)]);
    assert_eq!(frame.button(Act::Jump), RELEASED);
    assert_eq!(controls.claim(1), Some(Claim::Button(CROUCH)));
    // Back on, then lifting while over it releases it too.
    feed(&mut controls, &mut map, &[moved(1, 640.0, 340.0)]);
    let frame = feed(&mut controls, &mut map, &[up(1, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), RELEASED);
}

#[test]
fn a_stick_thumb_or_a_look_finger_never_slides_onto_a_button() {
    let mut controls = controls();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[down(1, 100.0, 300.0), down(2, 500.0, 100.0)],
    );
    let frame = feed(
        &mut controls,
        &mut map,
        &[moved(1, 640.0, 340.0), moved(2, 640.0, 340.0)],
    );
    assert_eq!(frame.button(Act::Jump), IDLE);
}

#[test]
fn a_world_finger_slides_onto_a_slide_on_button() {
    let layout = TouchLayout::new().button(
        ButtonSpec::new(JUMP, Place::new((1.0, 1.0), (-120.0, -20.0)), (80.0, 80.0)).slide_on(),
    );
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
    let frame = feed(&mut controls, &mut map, &[moved(1, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), PRESSED);
    assert_eq!(
        frame.button(Act::Poke),
        HELD,
        "it is still the world's finger"
    );
    let frame = feed(&mut controls, &mut map, &[up(1, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), RELEASED);
}

#[test]
fn a_toggle_button_turns_on_with_one_tap_and_off_with_the_next() {
    let mut controls = controls();
    let mut map = map();
    let tap = [down(1, 750.0, 50.0), up(1, 750.0, 50.0), gone(1)];
    assert_eq!(
        feed(&mut controls, &mut map, &tap).button(Act::Crouch),
        PRESSED,
        "held after the finger lifted"
    );
    assert_eq!(feed(&mut controls, &mut map, &[]).button(Act::Crouch), HELD);
    let tap = [down(2, 750.0, 50.0), up(2, 750.0, 50.0), gone(2)];
    assert_eq!(
        feed(&mut controls, &mut map, &tap).button(Act::Crouch),
        RELEASED
    );
}

// Sticks.

#[test]
fn a_floating_stick_starts_where_the_thumb_lands() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Stick(MOVE)));
    assert_eq!(
        frame.stick(Act::Move),
        (0.0, 0.0),
        "at rest under the thumb"
    );
    // In the dead zone (16 of 64 is exactly 0.25).
    let frame = feed(&mut controls, &mut map, &[moved(1, 116.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    // 40 of 64 is 0.625, which the 0.25 dead zone rescales to exactly a half.
    let frame = feed(&mut controls, &mut map, &[moved(1, 140.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (0.5, 0.0));
    // At its radius, and past it.
    let frame = feed(&mut controls, &mut map, &[moved(1, 164.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    let frame = feed(&mut controls, &mut map, &[moved(1, 100.0, 172.0)]);
    assert_eq!(
        frame.stick(Act::Move),
        (0.0, -1.0),
        "up is -y, clamped to 1"
    );
    // Lifting returns it to rest.
    let frame = feed(&mut controls, &mut map, &[up(1, 100.0, 172.0), gone(1)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(controls.claim(1), None);
}

#[test]
fn a_floating_stick_keeps_its_base_past_the_radius() {
    let mut controls = controls();
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    feed(&mut controls, &mut map, &[moved(1, 228.0, 300.0)]);
    // Back 80 px: still 48 from the base, so still pushed right.
    let frame = feed(&mut controls, &mut map, &[moved(1, 148.0, 300.0)]);
    let (x, y) = frame.stick(Act::Move);
    assert!(close((x, y), ((0.75 - 0.25) / 0.75, 0.0)), "{x}, {y}");
}

#[test]
fn a_following_stick_drags_its_base_along_past_the_radius() {
    let layout = TouchLayout::new().stick(StickSpec::following(
        MOVE,
        LEFT,
        Place::new((0.0, 1.0), (40.0, -40.0)),
        64.0,
    ));
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    let frame = feed(&mut controls, &mut map, &[moved(1, 228.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    // The base followed to 164, so coming back 80 px is 16 px left of it: the dead zone.
    let frame = feed(&mut controls, &mut map, &[moved(1, 148.0, 300.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    let frame = feed(&mut controls, &mut map, &[moved(1, 100.0, 300.0)]);
    assert_eq!(
        frame.stick(Act::Move),
        (-1.0, 0.0),
        "reversed in one radius"
    );
}

#[test]
fn a_fixed_stick_takes_touches_inside_its_radius_and_measures_from_its_centre() {
    // The base's box is 128 square with its bottom-left 40 in from the corner: centre (104, 296).
    let layout = TouchLayout::new().stick(StickSpec::fixed(
        MOVE,
        Place::new((0.0, 1.0), (40.0, -40.0)),
        64.0,
    ));
    let mut controls = controls_with(layout);
    let mut map = map();
    // Outside the radius: the world's.
    let frame = feed(&mut controls, &mut map, &[down(1, 104.0, 200.0)]);
    assert_eq!(controls.claim(1), Some(Claim::World));
    assert_eq!(frame.button(Act::Poke), PRESSED);
    // Inside, 40 px right of the centre: half at once.
    let frame = feed(&mut controls, &mut map, &[down(2, 144.0, 296.0)]);
    assert_eq!(controls.claim(2), Some(Claim::Stick(MOVE)));
    assert_eq!(frame.stick(Act::Move), (0.5, 0.0));
    let frame = feed(&mut controls, &mut map, &[moved(2, 104.0, 360.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 1.0));
}

#[test]
fn a_stick_has_one_thumb_and_a_second_finger_goes_on_down_the_order() {
    // The look zone covers everything here, under the stick's zone.
    let layout = TouchLayout::new()
        .stick(StickSpec::floating(
            MOVE,
            LEFT,
            Place::new((0.0, 1.0), (40.0, -40.0)),
            64.0,
        ))
        .look(LookSpec::new(LOOK, Span::FULL));
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[down(1, 100.0, 300.0), down(2, 200.0, 300.0)],
    );
    assert_eq!(controls.claim(1), Some(Claim::Stick(MOVE)));
    assert_eq!(controls.claim(2), Some(Claim::Look(LOOK)));
    // Once the thumb lifts, the stick is free again.
    feed(&mut controls, &mut map, &[up(1, 100.0, 300.0), gone(1)]);
    feed(&mut controls, &mut map, &[down(3, 120.0, 300.0)]);
    assert_eq!(controls.claim(3), Some(Claim::Stick(MOVE)));
}

#[test]
fn stick_values_dont_repeat_while_unchanged() {
    let mut controls = controls();
    let out = passed(
        &mut controls,
        &[
            down(1, 100.0, 300.0),
            moved(1, 228.0, 300.0),
            moved(1, 356.0, 300.0),
        ],
    );
    let sticks: Vec<&InputEvent> = out
        .iter()
        .filter(|e| matches!(e, InputEvent::VirtualStick { .. }))
        .collect();
    assert_eq!(
        sticks,
        [&InputEvent::VirtualStick {
            id: MOVE,
            x: 1.0,
            y: 0.0
        }],
        "resting on landing and full twice: one change"
    );
}

// Looking and taps.

#[test]
fn dragging_in_the_look_zone_gives_the_motion_of_each_step() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Look(LOOK)));
    assert_eq!(frame.delta(Act::Aim), (0.0, 0.0));
    let frame = feed(
        &mut controls,
        &mut map,
        &[moved(1, 510.0, 96.0), moved(1, 525.0, 90.0)],
    );
    assert_eq!(frame.delta(Act::Aim), (25.0, -10.0));
    assert_eq!(
        feed(&mut controls, &mut map, &[]).delta(Act::Aim),
        (0.0, 0.0)
    );
    // The lift's own position counts as the last move.
    let frame = feed(&mut controls, &mut map, &[up(1, 520.0, 90.0), gone(1)]);
    assert_eq!(frame.delta(Act::Aim), (-5.0, 0.0));
    assert!(frame.taps().is_empty(), "a drag is not a tap");
}

#[test]
fn two_thumbs_at_once_move_and_look() {
    let mut controls = controls();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[down(1, 100.0, 300.0), down(2, 500.0, 100.0)],
    );
    let frame = feed(
        &mut controls,
        &mut map,
        &[moved(1, 100.0, 236.0), moved(2, 530.0, 100.0)],
    );
    assert_eq!(frame.stick(Act::Move), (0.0, -1.0));
    assert_eq!(frame.delta(Act::Aim), (30.0, 0.0));
    // The stick thumb lifts; the look finger carries on.
    let frame = feed(
        &mut controls,
        &mut map,
        &[up(1, 100.0, 236.0), gone(1), moved(2, 540.0, 105.0)],
    );
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.delta(Act::Aim), (10.0, 5.0));
}

#[test]
fn two_thumbs_at_once_move_and_fire() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            moved(1, 164.0, 300.0),
            down(2, 740.0, 340.0),
        ],
    );
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    assert_eq!(frame.button(Act::Fire), PRESSED);
    let frame = feed(&mut controls, &mut map, &[up(2, 740.0, 340.0), gone(2)]);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0), "the stick is untouched");
    assert_eq!(frame.button(Act::Fire), RELEASED);
}

#[test]
fn a_short_still_touch_in_the_look_zone_is_a_tap_where_it_landed() {
    let mut controls = controls();
    let mut map = map();
    // Shorter than a step.
    let frame = feed(
        &mut controls,
        &mut map,
        &[down(1, 500.0, 100.0), up(1, 500.0, 100.0), gone(1)],
    );
    assert_eq!(
        frame.taps(),
        [Tap {
            id: LOOK,
            x: 500.0,
            y: 100.0
        }]
    );
    // Over a few steps, wobbling less than the slop (10 points by default).
    feed(&mut controls, &mut map, &[down(2, 600.0, 200.0)]);
    feed(&mut controls, &mut map, &[moved(2, 606.0, 200.0)]);
    let frame = feed(&mut controls, &mut map, &[up(2, 606.0, 208.0), gone(2)]);
    assert_eq!(
        frame.taps(),
        [Tap {
            id: LOOK,
            x: 600.0,
            y: 200.0
        }],
        "where it landed"
    );
}

#[test]
fn a_touch_that_moves_past_the_slop_is_not_a_tap_even_if_it_comes_back() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[
            down(1, 500.0, 100.0),
            moved(1, 511.0, 100.0),
            moved(1, 500.0, 100.0),
            up(1, 500.0, 100.0),
        ],
    );
    assert!(frame.taps().is_empty());
}

#[test]
fn a_touch_held_longer_than_the_tap_time_is_not_a_tap() {
    // 0.1 s at 60 steps a second is 6 steps.
    let config = TouchConfig {
        tap_seconds: 0.1,
        ..TouchConfig::new(STEP)
    };
    let lift_after = |steps: u32| {
        let mut controls = TouchControls::new(config);
        controls.set_view(VIEW, VIEW);
        controls.add_layout("walk", walk());
        controls.set_layout("walk");
        let mut map = map();
        feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
        for _ in 1..steps {
            feed(&mut controls, &mut map, &[]);
        }
        feed(&mut controls, &mut map, &[up(1, 500.0, 100.0)])
            .taps()
            .len()
    };
    assert_eq!(lift_after(6), 1, "lifted 6 steps after landing");
    assert_eq!(lift_after(7), 0);
}

#[test]
fn a_tap_on_a_stick_or_a_button_is_no_tap_event() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            up(1, 100.0, 300.0),
            down(2, 740.0, 340.0),
            up(2, 740.0, 340.0),
        ],
    );
    assert!(frame.taps().is_empty());
}

// Cancelled touches and focus.

#[test]
fn a_cancelled_finger_releases_what_it_held_without_a_tap() {
    let mut controls = controls();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            moved(1, 164.0, 300.0),
            down(2, 740.0, 340.0),
            down(3, 500.0, 100.0),
        ],
    );
    let frame = feed(&mut controls, &mut map, &[gone(1), gone(2), gone(3)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.button(Act::Fire), RELEASED);
    assert!(frame.taps().is_empty(), "a cancelled touch, not a tap");
    assert_eq!(controls.claim(1), None);
    // The stick is free for the next thumb.
    feed(&mut controls, &mut map, &[down(4, 100.0, 300.0)]);
    assert_eq!(controls.claim(4), Some(Claim::Stick(MOVE)));
}

#[test]
fn focus_loss_releases_everything_and_held_fingers_do_nothing_until_they_lift() {
    let mut controls = controls();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            moved(1, 164.0, 300.0),
            down(2, 740.0, 340.0),
            down(3, 750.0, 50.0),
            up(3, 750.0, 50.0),
        ],
    );
    let frame = feed(&mut controls, &mut map, &[InputEvent::FocusLost]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.button(Act::Fire), RELEASED);
    assert_eq!(frame.button(Act::Crouch), RELEASED, "toggles too");
    // The thumb is still down when focus returns: it does nothing more.
    let frame = feed(
        &mut controls,
        &mut map,
        &[moved(1, 100.0, 236.0), moved(2, 640.0, 340.0)],
    );
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.button(Act::Fire), IDLE);
    assert_eq!(frame.button(Act::Jump), IDLE);
    assert!(
        frame.pointers().is_empty(),
        "nor does it turn into a pointer"
    );
    assert_eq!(controls.claim(1), Some(Claim::Dropped));
    // After lifting, the next touch works as usual, and Crouch starts from off.
    feed(&mut controls, &mut map, &[up(1, 100.0, 236.0), gone(1)]);
    let frame = feed(&mut controls, &mut map, &[down(4, 750.0, 50.0)]);
    assert_eq!(frame.button(Act::Crouch), PRESSED);
}

// Who gets a finger.

#[test]
fn the_ui_comes_first_a_finger_landing_on_a_reserved_area_is_left_alone() {
    let mut controls = controls();
    let mut map = map();
    // A UI button drawn over Fire's corner.
    controls.set_reserved(&[Area::new(730.0, 330.0, 70.0, 70.0)]);
    let frame = feed(&mut controls, &mut map, &[down(1, 740.0, 340.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Ui));
    assert_eq!(frame.button(Act::Fire), IDLE);
    assert_eq!(frame.pointer_presses().len(), 1, "the UI sees its press");
    // It stays the UI's: sliding onto Jump doesn't press it.
    let frame = feed(&mut controls, &mut map, &[moved(1, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), IDLE);
    assert_eq!(frame.pointer(1).map(|p| (p.x, p.y)), Some((640.0, 340.0)));
    // The rest of Fire still works, and a reservation made later doesn't take a held finger.
    feed(&mut controls, &mut map, &[down(2, 710.0, 310.0)]);
    controls.set_reserved(&[VIEW]);
    let frame = feed(&mut controls, &mut map, &[]);
    assert_eq!(frame.button(Act::Fire), HELD);
}

#[test]
fn buttons_come_before_sticks_and_sticks_before_the_look_zone() {
    // Everything overlaps: a button inside the stick's zone, and the look zone over it all.
    let layout = TouchLayout::new()
        .look(LookSpec::new(LOOK, Span::FULL))
        .stick(StickSpec::floating(
            MOVE,
            LEFT,
            Place::new((0.0, 1.0), (40.0, -40.0)),
            64.0,
        ))
        .button(ButtonSpec::new(
            FIRE,
            Place::new((0.0, 0.0), (20.0, 20.0)),
            (80.0, 80.0),
        ));
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 60.0, 60.0),
            down(2, 100.0, 300.0),
            down(3, 300.0, 300.0),
        ],
    );
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
    assert_eq!(controls.claim(2), Some(Claim::Stick(MOVE)));
    assert_eq!(controls.claim(3), Some(Claim::Look(LOOK)));
}

#[test]
fn of_two_overlapping_buttons_the_earlier_in_the_layout_wins() {
    let layout = TouchLayout::new()
        .button(ButtonSpec::new(
            FIRE,
            Place::new((0.0, 0.0), (0.0, 0.0)),
            (100.0, 100.0),
        ))
        .button(ButtonSpec::new(
            JUMP,
            Place::new((0.0, 0.0), (50.0, 0.0)),
            (100.0, 100.0),
        ));
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 75.0, 50.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
}

// Layouts.

#[test]
fn controls_sit_on_the_safe_rectangle_in_points() {
    let mut controls = controls();
    // Fire is index 1 of walk(): 80 square, 20 in from the bottom-right corner.
    assert_eq!(controls.area(1), Some(Area::new(700.0, 300.0, 80.0, 80.0)));
    // The stick's resting box, and the look zone (a part of the whole view).
    assert_eq!(controls.area(0), Some(Area::new(40.0, 232.0, 128.0, 128.0)));
    assert_eq!(controls.area(4), Some(Area::new(400.0, 0.0, 400.0, 400.0)));
    assert_eq!(controls.area(5), None);
    // A notch on the right and a home bar below: anchored controls move in; zones don't.
    controls.set_view(VIEW, Area::new(0.0, 0.0, 760.0, 380.0));
    assert_eq!(controls.area(1), Some(Area::new(660.0, 280.0, 80.0, 80.0)));
    assert_eq!(controls.area(4), Some(Area::new(400.0, 0.0, 400.0, 400.0)));
    // Two logical pixels to the point, and the player's UI scale of 1.5: three times the size
    // and the offset, still from the safe corner.
    controls.set_point(2.0);
    controls.set_scale(1.5);
    assert_eq!(controls.area(1), Some(Area::new(460.0, 80.0, 240.0, 240.0)));
}

#[test]
fn stick_radius_and_tap_slop_scale_with_the_point() {
    let mut controls = controls();
    controls.set_point(2.0);
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 100.0, 200.0)]);
    // The radius is 128 logical pixels now, so 80 is 0.625: a half.
    let frame = feed(&mut controls, &mut map, &[moved(1, 180.0, 200.0)]);
    assert_eq!(frame.stick(Act::Move), (0.5, 0.0));
    // 15 px is within the 20 px slop.
    let frame = feed(
        &mut controls,
        &mut map,
        &[
            down(2, 500.0, 100.0),
            moved(2, 515.0, 100.0),
            up(2, 515.0, 100.0),
        ],
    );
    assert_eq!(frame.taps().len(), 1);
}

#[test]
fn switching_layouts_mid_touch_keeps_controls_the_new_layout_also_has() {
    let mut controls = controls();
    // "aim" keeps the stick and the look zone, drops Fire, Jump and Crouch.
    controls.add_layout(
        "aim",
        TouchLayout::new()
            .stick(StickSpec::floating(
                MOVE,
                LEFT,
                Place::new((0.0, 1.0), (40.0, -40.0)),
                64.0,
            ))
            .look(LookSpec::new(LOOK, RIGHT)),
    );
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            moved(1, 164.0, 300.0),
            down(2, 740.0, 340.0),
            down(3, 750.0, 50.0),
            up(3, 750.0, 50.0),
        ],
    );
    controls.set_layout("aim");
    assert_eq!(controls.layout(), Some("aim"));
    let frame = feed(&mut controls, &mut map, &[]);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0), "the stick never let go");
    assert_eq!(frame.button(Act::Fire), RELEASED, "its button is gone");
    assert_eq!(frame.button(Act::Crouch), RELEASED, "and so is the toggle");
    // The stick still follows its thumb from the same base.
    let frame = feed(&mut controls, &mut map, &[moved(1, 100.0, 236.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, -1.0));
    // Fire's finger now sits in aim's look zone, but it does nothing until it lifts.
    assert_eq!(controls.claim(2), Some(Claim::Dropped));
    let frame = feed(&mut controls, &mut map, &[moved(2, 700.0, 300.0)]);
    assert_eq!(frame.delta(Act::Aim), (0.0, 0.0));
    assert!(frame.pointers().is_empty());
    let frame = feed(&mut controls, &mut map, &[up(2, 700.0, 300.0), gone(2)]);
    assert!(frame.taps().is_empty());
    feed(&mut controls, &mut map, &[down(4, 700.0, 300.0)]);
    assert_eq!(controls.claim(4), Some(Claim::Look(LOOK)));
}

#[test]
fn a_layout_switchs_releases_reach_the_map_before_the_next_event_or_on_flush() {
    let mut controls = controls();
    controls.add_layout("empty", TouchLayout::new());
    let mut out = passed(&mut controls, &[down(1, 740.0, 340.0)]);
    out.clear();
    controls.set_layout("empty");
    controls.flush(&mut out);
    assert_eq!(out, [InputEvent::VirtualUp { id: FIRE }]);
    // Or ahead of whatever event comes next.
    controls.set_layout("walk");
    let mut out = passed(&mut controls, &[down(2, 740.0, 340.0)]);
    out.clear();
    controls.set_layout("empty");
    let key = InputEvent::KeyUp { key: Key::Escape };
    assert_eq!(
        passed(&mut controls, &[key]),
        [InputEvent::VirtualUp { id: FIRE }, key]
    );
}

#[test]
fn clearing_the_layout_releases_everything_and_fingers_pass_again() {
    let mut controls = controls();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[down(1, 100.0, 300.0), moved(1, 164.0, 300.0)],
    );
    controls.clear_layout();
    assert_eq!(controls.layout(), None);
    let frame = feed(&mut controls, &mut map, &[]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    let frame = feed(&mut controls, &mut map, &[down(2, 740.0, 340.0)]);
    assert_eq!(frame.button(Act::Poke), PRESSED);
    assert_eq!(frame.button(Act::Fire), IDLE);
}

#[test]
fn setting_the_layout_it_already_has_changes_nothing() {
    let mut controls = controls();
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 740.0, 340.0)]);
    controls.set_layout("walk");
    assert_eq!(feed(&mut controls, &mut map, &[]).button(Act::Fire), HELD);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "no touch layout named \"swim\"")]
fn an_unknown_layout_name_is_a_mistake() {
    controls().set_layout("swim");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "step_seconds must be above 0")]
fn a_step_of_no_length_is_rejected() {
    TouchControls::new(TouchConfig::new(0.0));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "dead_zone must be in [0, 1)")]
fn a_stick_dead_zone_of_1_is_rejected() {
    controls().add_layout(
        "bad",
        TouchLayout::new().stick(
            StickSpec::fixed(MOVE, Place::new((0.0, 1.0), (40.0, -40.0)), 64.0).dead_zone(1.0),
        ),
    );
}

// What is drawn (M2 step 3): engine-ui draws from this.

#[test]
fn drawn_lists_sticks_and_buttons_in_layout_order_and_no_look_zones() {
    let controls = controls();
    assert_eq!(
        controls.drawn(),
        [
            // A stick at rest is faded (step 4); buttons are full until they sit idle.
            Drawn::Stick {
                id: MOVE,
                base: (104.0, 296.0),
                knob: (104.0, 296.0),
                radius: 64.0,
                held: false,
                opacity: Fade::REST_OPACITY,
            },
            Drawn::Button {
                id: FIRE,
                area: Area::new(700.0, 300.0, 80.0, 80.0),
                pressed: false,
                opacity: 1.0,
            },
            Drawn::Button {
                id: JUMP,
                area: Area::new(600.0, 300.0, 80.0, 80.0),
                pressed: false,
                opacity: 1.0,
            },
            Drawn::Button {
                id: CROUCH,
                area: Area::new(720.0, 20.0, 60.0, 60.0),
                pressed: false,
                opacity: 1.0,
            },
        ]
    );
    assert_eq!(TouchControls::new(TouchConfig::new(STEP)).drawn(), []);
}

#[test]
fn a_held_stick_is_drawn_at_its_thumb_with_the_knob_kept_inside_the_radius() {
    let mut controls = controls();
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    let stick = |controls: &TouchControls| controls.drawn()[0];
    assert!(matches!(
        stick(&controls),
        Drawn::Stick {
            id: MOVE,
            base: (100.0, 300.0),
            knob: (100.0, 300.0),
            radius: 64.0,
            held: true,
            ..
        }
    ));
    feed(&mut controls, &mut map, &[moved(1, 132.0, 300.0)]);
    assert!(matches!(
        stick(&controls),
        Drawn::Stick {
            knob: (132.0, 300.0),
            ..
        }
    ));
    // Past the radius the knob stops at it; the base hasn't moved.
    feed(&mut controls, &mut map, &[moved(1, 228.0, 300.0)]);
    assert!(matches!(
        stick(&controls),
        Drawn::Stick {
            base: (100.0, 300.0),
            knob: (164.0, 300.0),
            ..
        }
    ));
    // At rest it is back at its place.
    feed(&mut controls, &mut map, &[up(1, 228.0, 300.0)]);
    assert!(matches!(
        stick(&controls),
        Drawn::Stick {
            base: (104.0, 296.0),
            knob: (104.0, 296.0),
            held: false,
            ..
        }
    ));
}

#[test]
fn pressed_buttons_and_toggles_that_are_on_are_drawn_pressed() {
    let mut controls = controls();
    let mut map = map();
    let pressed = |controls: &TouchControls| -> Vec<bool> {
        controls
            .drawn()
            .iter()
            .filter_map(|d| match d {
                Drawn::Button { pressed, .. } => Some(*pressed),
                Drawn::Stick { .. } => None,
            })
            .collect()
    };
    // Fire held, and Crouch tapped on.
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 740.0, 340.0),
            down(2, 750.0, 50.0),
            up(2, 750.0, 50.0),
        ],
    );
    assert_eq!(pressed(&controls), [true, false, true]);
    // Fire's finger slides onto Jump, which takes slides.
    feed(&mut controls, &mut map, &[moved(1, 640.0, 340.0)]);
    assert_eq!(pressed(&controls), [true, true, true]);
    feed(&mut controls, &mut map, &[up(1, 640.0, 340.0)]);
    assert_eq!(pressed(&controls), [false, false, true]);
}

// Replays.

/// Ten seconds of two thumbs: the left circles the stick, the right
/// drags to look, with taps, Fire presses, a cancelled touch and a layout switch on the way.
/// GOLDEN: recorded 2026-11-12 natively; the Wasm build (Node) gives the same value.
#[test]
fn golden_hash_of_a_scripted_two_thumb_session() {
    let mut controls = controls();
    controls.add_layout(
        "aim",
        TouchLayout::new()
            .stick(StickSpec::following(
                MOVE,
                LEFT,
                Place::new((0.0, 1.0), (40.0, -40.0)),
                64.0,
            ))
            .look(LookSpec::new(LOOK, RIGHT)),
    );
    let mut map = map();
    let mut frames = Vec::new();
    let mut next_id = 10u64;
    let (mut fire, mut tap) = (None, None);
    for step in 0..600u32 {
        let t = step as f64 / 600.0;
        let mut events = Vec::new();
        if step == 0 {
            events.push(down(1, 100.0, 300.0));
            events.push(down(2, 500.0, 100.0));
        }
        // The left thumb sweeps a diamond around its base; the right drifts across.
        let phase = (step % 120) as f64 / 30.0;
        let (sx, sy) = match phase as u32 {
            0 => (phase, 1.0 - phase),
            1 => (2.0 - phase, 1.0 - phase),
            2 => (2.0 - phase, phase - 3.0),
            _ => (phase - 4.0, phase - 3.0),
        };
        events.push(moved(1, 100.0 + sx * 90.0, 300.0 + sy * 90.0));
        events.push(moved(2, 500.0 + t * 250.0, 100.0 + (step % 40) as f64));
        if step % 45 == 10 {
            next_id += 1;
            fire = Some(next_id);
            events.push(down(next_id, 740.0, 340.0));
        }
        if step % 45 == 25
            && let Some(id) = fire.take()
        {
            // Every other Fire finger is cancelled rather than lifted.
            if step % 90 == 25 {
                events.push(gone(id));
            } else {
                events.push(up(id, 742.0, 338.0));
                events.push(gone(id));
            }
        }
        if step % 70 == 30 {
            next_id += 1;
            tap = Some(next_id);
            events.push(down(next_id, 450.0 + t * 100.0, 250.0));
        }
        if step % 70 == 33
            && let Some(id) = tap.take()
        {
            events.push(up(id, 452.0 + t * 100.0, 251.0));
            events.push(gone(id));
        }
        if step == 300 {
            controls.set_layout("aim");
        }
        if step == 450 {
            controls.set_layout("walk");
        }
        frames.push(feed(&mut controls, &mut map, &events));
    }
    let actual = state_hash(&frames);
    assert_eq!(actual, 0x2696_db1c_19df_7a69, "actual: {actual:#018x}");
}

// Hiding (M2 step 4; design M2-Q8): by the last device, at rest, and by the game's context.

/// Fades that take exactly four steps (a quarter each), a resting opacity of a half, and
/// buttons that dim after ten idle steps: exact numbers to check against.
fn fading() -> TouchControls {
    let config = TouchConfig {
        fade: Fade {
            rest_opacity: 0.5,
            idle_seconds: 10.0 * STEP,
            fade_seconds: 4.0 * STEP,
        },
        ..TouchConfig::new(STEP)
    };
    let mut controls = TouchControls::new(config);
    controls.set_view(VIEW, VIEW);
    controls.add_layout("walk", walk());
    controls.set_layout("walk");
    controls
}

/// The opacity of the stick (the first control) and of Fire (the second).
fn opacities(controls: &TouchControls) -> (f64, f64) {
    let opacity = |d: &Drawn| match *d {
        Drawn::Stick { opacity, .. } | Drawn::Button { opacity, .. } => opacity,
    };
    let drawn = controls.drawn();
    (opacity(&drawn[0]), opacity(&drawn[1]))
}

fn key_down() -> InputEvent {
    InputEvent::KeyDown {
        key: Key::Escape,
        repeat: false,
    }
}

fn pad_down() -> InputEvent {
    InputEvent::PadButtonDown {
        pad: 0,
        button: PadButton::South,
    }
}

#[test]
fn controls_show_at_first_with_the_stick_at_its_resting_opacity() {
    let controls = fading();
    assert!(!controls.hidden());
    assert_eq!(controls.visibility(), 1.0);
    assert_eq!(controls.last_device(), None);
    assert_eq!(opacities(&controls), (0.5, 1.0));
}

#[test]
fn a_pad_press_hides_the_controls_over_the_fade() {
    let mut controls = fading();
    let mut map = map();
    feed(&mut controls, &mut map, &[pad_down()]);
    assert!(controls.hidden());
    assert_eq!(controls.last_device(), Some(Device::Gamepad));
    // One step of the four has passed.
    assert_eq!(controls.visibility(), 0.75);
    assert_eq!(opacities(&controls), (0.375, 0.75));
    feed(&mut controls, &mut map, &[]);
    assert_eq!(controls.visibility(), 0.5);
    feed(&mut controls, &mut map, &[]);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(controls.visibility(), 0.0);
    assert_eq!(opacities(&controls), (0.0, 0.0));
    feed(&mut controls, &mut map, &[]);
    assert_eq!(controls.visibility(), 0.0, "and stays");
}

#[test]
fn keys_mice_and_pad_sticks_hide_too_and_a_drifting_stick_or_a_release_does_not() {
    let hides = |event: InputEvent| {
        let mut controls = fading();
        let mut map = map();
        feed(&mut controls, &mut map, &[event]);
        controls.hidden()
    };
    assert!(hides(key_down()));
    assert!(hides(InputEvent::PointerMoved {
        id: 0,
        kind: PointerKind::Mouse,
        x: 1.0,
        y: 1.0,
    }));
    assert!(hides(InputEvent::Wheel { dx: 0.0, dy: 1.0 }));
    assert!(hides(InputEvent::PadAxisMoved {
        pad: 0,
        axis: PadAxis::LeftX,
        value: 0.9,
    }));
    assert!(!hides(InputEvent::PadAxisMoved {
        pad: 0,
        axis: PadAxis::LeftX,
        value: 0.1,
    }));
    assert!(!hides(InputEvent::KeyUp { key: Key::Escape }));
    assert!(!hides(down(1, 500.0, 100.0)));
}

#[test]
fn the_touch_that_brings_hidden_controls_back_also_acts() {
    let mut controls = fading();
    let mut map = map();
    feed(&mut controls, &mut map, &[pad_down()]);
    for _ in 0..5 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(controls.visibility(), 0.0);
    // Fire, though it can't be seen; and a thumb where the stick's zone is.
    let frame = feed(
        &mut controls,
        &mut map,
        &[
            down(1, 740.0, 340.0),
            down(2, 100.0, 300.0),
            moved(2, 164.0, 300.0),
        ],
    );
    assert_eq!(frame.button(Act::Fire), PRESSED);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    assert_eq!(frame.last_device(), Some(Device::Touch));
    assert!(!controls.hidden());
    assert_eq!(controls.visibility(), 0.25, "fading back in");
    for _ in 0..3 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(controls.visibility(), 1.0);
    assert_eq!(
        opacities(&controls),
        (1.0, 1.0),
        "the held stick is at full too"
    );
}

#[test]
fn a_stick_brightens_while_held_and_fades_back_at_rest() {
    let mut controls = fading();
    let mut map = map();
    feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    assert_eq!(opacities(&controls).0, 0.75);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).0, 1.0);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).0, 1.0);
    feed(&mut controls, &mut map, &[up(1, 100.0, 300.0), gone(1)]);
    assert_eq!(opacities(&controls).0, 0.75);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).0, 0.5);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(
        opacities(&controls).0,
        0.5,
        "no lower than its resting opacity"
    );
}

#[test]
fn buttons_dim_after_sitting_idle_and_any_finger_brings_them_back() {
    let mut controls = fading();
    let mut map = map();
    for _ in 0..9 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(opacities(&controls).1, 1.0, "nine idle steps: not yet");
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).1, 0.75, "the tenth starts the fade");
    feed(&mut controls, &mut map, &[]);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).1, 0.5);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).1, 0.5, "dimmed, not hidden");
    // A finger in the look zone, nowhere near a button; even a tap shorter than a step.
    feed(
        &mut controls,
        &mut map,
        &[down(1, 500.0, 100.0), up(1, 500.0, 100.0), gone(1)],
    );
    assert_eq!(opacities(&controls).1, 0.75);
    feed(&mut controls, &mut map, &[]);
    assert_eq!(opacities(&controls).1, 1.0);
    // While any finger is down they never dim.
    feed(&mut controls, &mut map, &[down(2, 500.0, 100.0)]);
    for _ in 0..30 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(opacities(&controls).1, 1.0);
}

#[test]
fn a_fade_time_of_zero_switches_at_once() {
    let config = TouchConfig {
        fade: Fade {
            rest_opacity: 0.25,
            idle_seconds: f64::INFINITY,
            fade_seconds: 0.0,
        },
        ..TouchConfig::new(STEP)
    };
    let mut controls = TouchControls::new(config);
    controls.set_view(VIEW, VIEW);
    controls.add_layout("walk", walk());
    controls.set_layout("walk");
    let mut map = map();
    assert_eq!(opacities(&controls), (0.25, 1.0));
    feed(&mut controls, &mut map, &[down(1, 100.0, 300.0)]);
    assert_eq!(opacities(&controls), (1.0, 1.0));
    feed(&mut controls, &mut map, &[up(1, 100.0, 300.0), key_down()]);
    assert_eq!(opacities(&controls), (0.0, 0.0));
    for _ in 0..600 {
        feed(&mut controls, &mut map, &[]);
    }
    feed(&mut controls, &mut map, &[down(2, 500.0, 100.0)]);
    assert_eq!(
        opacities(&controls),
        (0.25, 1.0),
        "never idle with an endless idle time"
    );
}

#[test]
fn the_game_turns_the_controls_off_and_on_by_context() {
    let mut controls = fading();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 100.0, 300.0),
            moved(1, 164.0, 300.0),
            down(2, 740.0, 340.0),
        ],
    );
    // A menu opens.
    controls.set_enabled(false);
    assert!(!controls.enabled());
    assert!(controls.hidden());
    let frame = feed(&mut controls, &mut map, &[]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.button(Act::Fire), RELEASED);
    assert_eq!(controls.claim(1), Some(Claim::Dropped));
    // Off, nothing is claimed: a new finger where Fire was is the world's (or the UI's).
    let frame = feed(&mut controls, &mut map, &[down(3, 740.0, 340.0)]);
    assert_eq!(controls.claim(3), Some(Claim::World));
    assert_eq!(frame.button(Act::Poke), PRESSED);
    assert_eq!(frame.button(Act::Fire), IDLE);
    // Nor does it slide onto Jump.
    let frame = feed(&mut controls, &mut map, &[moved(3, 640.0, 340.0)]);
    assert_eq!(frame.button(Act::Jump), IDLE);
    for _ in 0..4 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(
        opacities(&controls),
        (0.0, 0.0),
        "faded out, still the same layout"
    );
    assert_eq!(controls.layout(), Some("walk"));
    // The menu closes: they fade back, and a finger still down from before stays as it was.
    controls.set_enabled(true);
    assert!(!controls.hidden());
    let frame = feed(&mut controls, &mut map, &[moved(3, 740.0, 340.0)]);
    assert_eq!(controls.claim(3), Some(Claim::World));
    assert_eq!(frame.button(Act::Fire), IDLE);
    assert_eq!(controls.visibility(), 0.25);
    let frame = feed(&mut controls, &mut map, &[down(4, 710.0, 310.0)]);
    assert_eq!(frame.button(Act::Fire), PRESSED);
}

#[test]
fn turned_off_controls_stay_hidden_whatever_the_device() {
    let mut controls = fading();
    let mut map = map();
    controls.set_enabled(false);
    feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
    assert!(controls.hidden());
    controls.set_enabled(true);
    feed(&mut controls, &mut map, &[key_down()]);
    assert!(controls.hidden(), "now by the keyboard");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "rest_opacity must be in [0, 1]")]
fn a_resting_opacity_above_1_is_rejected() {
    TouchControls::new(TouchConfig {
        fade: Fade {
            rest_opacity: 1.5,
            ..Fade::DEFAULT
        },
        ..TouchConfig::new(STEP)
    });
}

#[test]
fn the_controls_hash_their_state() {
    let run = |events: &[InputEvent]| {
        let mut controls = fading();
        let mut map = map();
        feed(&mut controls, &mut map, events);
        state_hash(&controls)
    };
    let idle = run(&[]);
    assert_eq!(idle, run(&[]));
    assert_ne!(idle, run(&[down(1, 100.0, 300.0)]), "a held stick");
    assert_ne!(idle, run(&[key_down()]), "hidden, mid-fade");
    assert_ne!(
        run(&[down(1, 740.0, 340.0)]),
        run(&[down(1, 741.0, 340.0)]),
        "where a finger is"
    );
    assert_ne!(
        idle,
        run(&[down(1, 750.0, 50.0), up(1, 750.0, 50.0)]),
        "a toggle left on"
    );
    let mut off = fading();
    off.set_enabled(false);
    let mut on = fading();
    assert_ne!(state_hash(&off), state_hash(&on));
    on.add_layout("empty", TouchLayout::new());
    on.set_layout("empty");
    assert_ne!(state_hash(&fading()), state_hash(&on), "the layout's name");
}

/// Ten seconds of touch and pad use by turns, so the controls hide and return, with the game
/// turning them off for a while: the controls' own state each step, and the frames.
/// GOLDEN: recorded 2026-11-12 natively; the Wasm build (Node) gives the same value.
#[test]
fn golden_hash_of_hiding_and_fading() {
    let mut controls = fading();
    let mut map = map();
    let mut hashes: Vec<u64> = Vec::new();
    let mut next_id = 1u64;
    let mut thumb = None;
    for step in 0..600u32 {
        let t = step as f64 / 600.0;
        let mut events = Vec::new();
        match step % 150 {
            0 => {
                next_id += 1;
                thumb = Some(next_id);
                events.push(down(next_id, 100.0, 300.0));
            }
            1..=59 => {
                if let Some(id) = thumb {
                    events.push(moved(id, 100.0 + (step % 150) as f64, 300.0 - t * 50.0));
                }
            }
            60 => {
                if let Some(id) = thumb.take() {
                    events.push(up(id, 160.0, 300.0));
                    events.push(gone(id));
                }
            }
            90 => events.push(pad_down()),
            120 => events.push(key_down()),
            _ => {}
        }
        if step % 37 == 5 {
            next_id += 1;
            events.push(down(next_id, 740.0, 340.0));
            events.push(up(next_id, 740.0, 340.0));
        }
        if step == 200 {
            controls.set_enabled(false);
        }
        if step == 260 {
            controls.set_enabled(true);
        }
        let frame = feed(&mut controls, &mut map, &events);
        hashes.push(state_hash(&frame));
        hashes.push(state_hash(&controls));
    }
    let actual = state_hash(&hashes);
    assert_eq!(actual, 0xf0f6_0320_bde2_3377, "actual: {actual:#018x}");
}

// Sizes in points and the 44 point floor (M2 step 5; design M2-Q9).

#[test]
fn a_44_point_button_covers_44_points_of_screen_whatever_the_fit() {
    use engine_platform::viewport::{Fit, IntegerFill, fit};
    let fixed = Fit::Fixed {
        width: 960.0,
        height: 540.0,
        max_scale: 4.0,
    };
    let tall = Fit::FixedHeight {
        height: 1080.0,
        min_aspect: 4.0 / 3.0,
        max_aspect: 21.0 / 9.0,
        max_scale: 4.0,
    };
    let pixel_art = Fit::Integer {
        width: 320.0,
        height: 180.0,
        fill: IntegerFill::Bars,
    };
    // The fit, the surface in device pixels, and the window's scale factor (device pixels
    // per point).
    let cases = [
        (fixed, (1920, 1080), 1.0),
        (fixed, (1920, 1080), 2.0),
        (tall, (2556, 1179), 3.0),
        (pixel_art, (1920, 1200), 1.5),
    ];
    for (shape, (width, height), scale_factor) in cases {
        let viewport = fit(shape, width, height).with_scale_factor(scale_factor);
        let mut controls = TouchControls::new(TouchConfig::new(STEP));
        controls.set_viewport(&viewport);
        controls.add_layout(
            "play",
            TouchLayout::new().button(ButtonSpec::new(
                FIRE,
                Place::new((1.0, 1.0), (0.0, 0.0)),
                (44.0, 44.0),
            )),
        );
        controls.set_layout("play");
        let area = controls.area(0).unwrap();
        let on_screen = area.width * viewport.display_scale;
        assert!(
            (on_screen - 44.0 * scale_factor).abs() < 1e-9,
            "{shape:?} at {scale_factor}: {on_screen} device pixels"
        );
    }
}

#[test]
fn the_check_lists_frequent_controls_under_44_points() {
    let place = Place::new((0.0, 0.0), (0.0, 0.0));
    let layout = TouchLayout::new()
        .button(ButtonSpec::new(FIRE, place, (43.0, 60.0)))
        .button(ButtonSpec::new(JUMP, place, (44.0, 44.0)))
        .button(ButtonSpec::new(CROUCH, place, (20.0, 30.0)).occasional())
        .stick(StickSpec::fixed(MOVE, place, 21.0))
        .stick(StickSpec::fixed(MOVE, place, 22.0))
        .stick(StickSpec::fixed(MOVE, place, 10.0).occasional())
        // Occasional controls of 28 points and more pass (a stick of radius 14 is 28 across).
        .button(ButtonSpec::new(CROUCH, place, (28.0, 43.0)).occasional())
        .stick(StickSpec::fixed(MOVE, place, 14.0).occasional())
        .look(LookSpec::new(LOOK, Span::FULL));
    assert_eq!(
        layout.too_small(),
        [
            TooSmall {
                index: 0,
                id: FIRE,
                size: (43.0, 60.0),
                floor: 44.0,
            },
            // An occasional control has its own, lower floor (owner's answer, Nov 11).
            TooSmall {
                index: 2,
                id: CROUCH,
                size: (20.0, 30.0),
                floor: 28.0,
            },
            // A stick's size is its diameter.
            TooSmall {
                index: 3,
                id: MOVE,
                size: (42.0, 42.0),
                floor: 44.0,
            },
            TooSmall {
                index: 5,
                id: MOVE,
                size: (20.0, 20.0),
                floor: 28.0,
            },
        ]
    );
    assert_eq!(walk().too_small(), []);
    assert_eq!(MIN_FREQUENT_POINTS, 44.0);
    assert_eq!(MIN_OCCASIONAL_POINTS, 28.0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "an occasional one 28")]
fn a_small_occasional_control_is_refused_too() {
    controls().add_layout(
        "bad",
        TouchLayout::new().button(
            ButtonSpec::new(FIRE, Place::new((0.0, 0.0), (0.0, 0.0)), (27.0, 40.0)).occasional(),
        ),
    );
}

/// A frequent 44 point button 20 points in from the bottom-right corner, an occasional 28
/// point one in the top-left corner, and a fixed stick of radius 22 in the bottom-left corner.
fn smallest() -> TouchLayout {
    TouchLayout::new()
        .button(ButtonSpec::new(
            FIRE,
            Place::new((1.0, 1.0), (-20.0, -20.0)),
            (44.0, 44.0),
        ))
        .button(
            ButtonSpec::new(CROUCH, Place::new((0.0, 0.0), (0.0, 0.0)), (28.0, 28.0)).occasional(),
        )
        .stick(StickSpec::fixed(
            MOVE,
            Place::new((0.0, 1.0), (0.0, 0.0)),
            22.0,
        ))
}

#[test]
fn the_floors_hold_after_the_players_ui_scale() {
    let mut controls = controls_with(smallest());
    let mut map = map();
    // At the smallest UI scale the offset shrinks (20 points become 15) but the controls
    // don't: they were already at their floors.
    controls.set_scale(0.75);
    assert_eq!(controls.area(0), Some(Area::new(741.0, 341.0, 44.0, 44.0)));
    assert_eq!(controls.area(1), Some(Area::new(0.0, 0.0, 28.0, 28.0)));
    assert_eq!(controls.area(2), Some(Area::new(0.0, 356.0, 44.0, 44.0)));
    // What is hit is what is drawn, and the stick's radius is held with its box: 22 pixels
    // from its centre at (22, 378) is still full.
    feed(&mut controls, &mut map, &[down(1, 742.0, 342.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
    feed(&mut controls, &mut map, &[down(2, 22.0, 378.0)]);
    let frame = feed(&mut controls, &mut map, &[moved(2, 44.0, 378.0)]);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    assert!(matches!(
        controls.drawn()[2],
        Drawn::Stick { radius: 22.0, .. }
    ));
    // The floors are in points: at two logical pixels to the point they are 88 and 56.
    controls.set_point(2.0);
    assert_eq!(controls.area(0), Some(Area::new(682.0, 282.0, 88.0, 88.0)));
    assert_eq!(controls.area(1), Some(Area::new(0.0, 0.0, 56.0, 56.0)));
    // A larger UI scale grows them as before.
    controls.set_point(1.0);
    controls.set_scale(1.5);
    assert_eq!(controls.area(0), Some(Area::new(704.0, 304.0, 66.0, 66.0)));
    assert_eq!(controls.area(1), Some(Area::new(0.0, 0.0, 42.0, 42.0)));
}

#[test]
fn a_control_above_its_floor_shrinks_with_the_ui_scale_only_down_to_it() {
    // walk()'s Fire is 80 points and Crouch 60.
    let mut controls = controls();
    controls.set_scale(0.75);
    assert_eq!(controls.area(1), Some(Area::new(725.0, 325.0, 60.0, 60.0)));
    assert_eq!(controls.area(3), Some(Area::new(740.0, 15.0, 45.0, 45.0)));
    // The player's own size and the UI scale together: 60 x 0.75 x 0.75 would be 33.75.
    let mut prefs = TouchPrefs::default();
    prefs.set_scale(ControlKind::Button, CROUCH, 0.75);
    controls.set_prefs(prefs);
    let held = controls.area(3).unwrap();
    assert!(
        (held.width - 44.0).abs() < 1e-9 && (held.x - 741.0).abs() < 1e-9 && held.y == 15.0,
        "{held:?}"
    );
    // Back at UI scale 1 the player's 0.75 is 45 points again: the floor held it, without
    // changing what the player chose.
    controls.set_scale(1.0);
    assert_eq!(controls.area(3), Some(Area::new(735.0, 20.0, 45.0, 45.0)));
    assert_eq!(controls.prefs().scale(ControlKind::Button, CROUCH), 0.75);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "at least 44 points")]
fn a_small_frequent_control_is_refused() {
    controls().add_layout(
        "bad",
        TouchLayout::new().button(ButtonSpec::new(
            FIRE,
            Place::new((0.0, 0.0), (0.0, 0.0)),
            (40.0, 40.0),
        )),
    );
}

#[test]
fn an_occasional_control_may_be_small() {
    let mut controls = controls();
    controls.add_layout(
        "small",
        TouchLayout::new().button(
            ButtonSpec::new(FIRE, Place::new((0.0, 0.0), (0.0, 0.0)), (28.0, 28.0)).occasional(),
        ),
    );
    controls.set_layout("small");
    assert_eq!(controls.area(0), Some(Area::new(0.0, 0.0, 28.0, 28.0)));
}

// The player's own layout (M2 step 6; design M2-Q7: move, resize, opacity, a left-handed
// mirror, reset, saved as bytes the game stores).

#[test]
fn fresh_prefs_change_nothing() {
    let controls = controls();
    assert_eq!(controls.prefs(), &TouchPrefs::default());
    assert_eq!(controls.area(1), Some(Area::new(700.0, 300.0, 80.0, 80.0)));
    assert_eq!(TouchPrefs::default().opacity(), 1.0);
    assert!(!TouchPrefs::default().mirror());
}

#[test]
fn moving_a_control_moves_what_is_drawn_and_what_is_hit() {
    let mut controls = controls();
    let mut map = map();
    controls.move_control(1, -30.0, -10.0);
    assert_eq!(controls.area(1), Some(Area::new(670.0, 290.0, 80.0, 80.0)));
    assert_eq!(
        controls.prefs().offset(ControlKind::Button, FIRE),
        (-30.0, -10.0)
    );
    // Its old right edge is no longer Fire; its new left edge is.
    feed(&mut controls, &mut map, &[down(1, 770.0, 340.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Look(LOOK)));
    feed(&mut controls, &mut map, &[down(2, 675.0, 300.0)]);
    assert_eq!(controls.claim(2), Some(Claim::Button(FIRE)));
    // Moves add up, and are kept in points: at two logical pixels to the point, a 30 pixel
    // drag is 15 points.
    controls.set_point(2.0);
    controls.move_control(1, 30.0, 0.0);
    assert_eq!(
        controls.prefs().offset(ControlKind::Button, FIRE),
        (-15.0, -10.0)
    );
}

#[test]
fn a_moved_control_stays_inside_the_view() {
    let mut controls = controls();
    controls.move_control(1, 500.0, 500.0);
    assert_eq!(controls.area(1), Some(Area::new(720.0, 320.0, 80.0, 80.0)));
    controls.move_control(1, -5000.0, -5000.0);
    assert_eq!(controls.area(1), Some(Area::new(0.0, 0.0, 80.0, 80.0)));
    // The stick's resting box too.
    controls.move_control(0, -500.0, 0.0);
    assert_eq!(controls.area(0), Some(Area::new(0.0, 232.0, 128.0, 128.0)));
    // A look zone isn't a control to move.
    controls.move_control(4, 10.0, 10.0);
    assert_eq!(controls.area(4), Some(Area::new(400.0, 0.0, 400.0, 400.0)));
}

#[test]
fn resizing_a_control_resizes_its_hit_area_about_its_anchor() {
    let mut controls = controls();
    let mut map = map();
    controls.resize_control(1, 1.5);
    // Fire is anchored at its bottom-right corner, 20 points in: it grows up and left.
    assert_eq!(
        controls.area(1),
        Some(Area::new(660.0, 260.0, 120.0, 120.0))
    );
    assert_eq!(controls.prefs().scale(ControlKind::Button, FIRE), 1.5);
    feed(&mut controls, &mut map, &[down(1, 665.0, 265.0)]);
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
    // A stick's radius grows with it: 80 logical pixels are now 0.625 of 128.
    controls.resize_control(0, 2.0);
    assert_eq!(controls.area(0), Some(Area::new(40.0, 104.0, 256.0, 256.0)));
    feed(&mut controls, &mut map, &[down(2, 100.0, 200.0)]);
    let frame = feed(&mut controls, &mut map, &[moved(2, 180.0, 200.0)]);
    assert_eq!(frame.stick(Act::Move), (0.5, 0.0));
}

#[test]
fn resizing_keeps_to_its_range_and_frequent_controls_to_44_points() {
    let mut controls = controls();
    controls.resize_control(1, 9.0);
    assert_eq!(
        controls.prefs().scale(ControlKind::Button, FIRE),
        TouchPrefs::SCALE.1
    );
    // Crouch is 60 points: the smallest it goes is 44, not half of 60.
    controls.resize_control(3, 0.1);
    let area = controls.area(3).unwrap();
    assert!((area.width - 44.0).abs() < 1e-9 && (area.height - 44.0).abs() < 1e-9);
    // An occasional control goes down to its own floor of 28 points, or to the range's end
    // where that comes first.
    controls.add_layout(
        "small",
        TouchLayout::new()
            .button(
                ButtonSpec::new(FIRE, Place::new((0.0, 0.0), (0.0, 0.0)), (40.0, 40.0))
                    .occasional(),
            )
            .button(
                ButtonSpec::new(JUMP, Place::new((0.0, 0.0), (0.0, 100.0)), (80.0, 80.0))
                    .occasional(),
            ),
    );
    controls.set_layout("small");
    controls.resize_control(0, 0.1);
    let area = controls.area(0).unwrap();
    assert!((area.width - 28.0).abs() < 1e-9 && (area.height - 28.0).abs() < 1e-9);
    controls.resize_control(1, 0.1);
    let side = 80.0 * TouchPrefs::SCALE.0;
    assert_eq!(controls.area(1), Some(Area::new(0.0, 100.0, side, side)));
}

#[test]
fn saved_sizes_below_the_floor_are_held_at_it() {
    // Bytes from a build whose Crouch was bigger: its 0.5 would make today's 60 points 30.
    let mut prefs = TouchPrefs::default();
    prefs.set_scale(ControlKind::Button, CROUCH, 0.5);
    let mut controls = controls();
    controls.set_prefs(prefs);
    let area = controls.area(3).unwrap();
    assert!((area.width - 44.0).abs() < 1e-9);
}

#[test]
fn the_mirror_swaps_left_and_right() {
    let mut controls = controls();
    let mut map = map();
    controls.move_control(1, -30.0, 0.0);
    let mut prefs = controls.prefs().clone();
    prefs.set_mirror(true);
    controls.set_prefs(prefs);
    // Fire was at 670..750 after its move; mirrored it is at 50..130. The stick rests on the
    // right, its zone is the right half, and the look zone the left.
    assert_eq!(controls.area(1), Some(Area::new(50.0, 300.0, 80.0, 80.0)));
    assert_eq!(
        controls.area(0),
        Some(Area::new(632.0, 232.0, 128.0, 128.0))
    );
    assert_eq!(controls.area(4), Some(Area::new(0.0, 0.0, 400.0, 400.0)));
    feed(
        &mut controls,
        &mut map,
        &[
            down(1, 60.0, 340.0),
            down(2, 700.0, 100.0),
            down(3, 300.0, 100.0),
        ],
    );
    assert_eq!(controls.claim(1), Some(Claim::Button(FIRE)));
    assert_eq!(controls.claim(2), Some(Claim::Stick(MOVE)));
    assert_eq!(controls.claim(3), Some(Claim::Look(LOOK)));
    // Dragging a mirrored control right moves it right on screen.
    controls.move_control(1, 10.0, 0.0);
    assert_eq!(controls.area(1), Some(Area::new(60.0, 300.0, 80.0, 80.0)));
}

#[test]
fn the_players_opacity_multiplies_every_control() {
    let mut controls = fading();
    let mut prefs = TouchPrefs::default();
    prefs.set_opacity(0.5);
    controls.set_prefs(prefs.clone());
    assert_eq!(opacities(&controls), (0.25, 0.5));
    prefs.set_opacity(0.0);
    assert_eq!(prefs.opacity(), TouchPrefs::OPACITY.0, "never invisible");
    prefs.set_opacity(7.0);
    assert_eq!(prefs.opacity(), 1.0);
    prefs.set_opacity(f64::NAN);
    assert_eq!(prefs.opacity(), 1.0);
}

#[test]
fn a_controls_prefs_follow_it_into_every_layout() {
    let mut controls = controls();
    controls.add_layout(
        "aim",
        TouchLayout::new().stick(StickSpec::floating(
            MOVE,
            LEFT,
            Place::new((0.0, 1.0), (40.0, -40.0)),
            64.0,
        )),
    );
    controls.move_control(0, 20.0, -20.0);
    controls.set_layout("aim");
    assert_eq!(controls.area(0), Some(Area::new(60.0, 212.0, 128.0, 128.0)));
}

#[test]
fn reset_returns_to_the_games_layout() {
    let mut controls = controls();
    controls.move_control(1, -30.0, -10.0);
    controls.resize_control(0, 1.5);
    let mut prefs = controls.prefs().clone();
    prefs.set_mirror(true);
    prefs.set_opacity(0.5);
    controls.set_prefs(prefs);
    controls.reset_prefs();
    assert_eq!(controls.prefs(), &TouchPrefs::default());
    assert_eq!(controls.area(1), Some(Area::new(700.0, 300.0, 80.0, 80.0)));
}

#[test]
fn prefs_round_trip_through_bytes() {
    let mut prefs = TouchPrefs::default();
    assert_eq!(
        TouchPrefs::from_bytes(&prefs.to_bytes()),
        Some(prefs.clone())
    );
    prefs.set_mirror(true);
    prefs.set_opacity(0.625);
    prefs.set_offset(ControlKind::Button, FIRE, (-30.5, 12.25));
    prefs.set_scale(ControlKind::Button, FIRE, 1.5);
    prefs.set_scale(ControlKind::Stick, MOVE, 0.75);
    let bytes = prefs.to_bytes();
    assert_eq!(TouchPrefs::from_bytes(&bytes), Some(prefs.clone()));
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "touch-prefs 1 1 0.625\nstick 1 0 0 0.75\nbutton 2 -30.5 12.25 1.5\n"
    );
}

#[test]
fn bytes_that_arent_prefs_are_refused_and_wild_values_are_clamped() {
    for bad in [
        &b""[..],
        b"hello",
        b"touch-prefs 2 0 1\n",
        b"touch-prefs 1 0\n",
        b"touch-prefs 1 2 1\n",
        b"touch-prefs 1 0 1\nknob 1 0 0 1\n",
        b"touch-prefs 1 0 1\nbutton 1 0 0\n",
        b"touch-prefs 1 0 1\nbutton 1 0 nan 1\n",
        b"touch-prefs 1 0 1\nbutton 1 0 0 1 9\n",
        b"\xff\xfe",
    ] {
        assert_eq!(TouchPrefs::from_bytes(bad), None, "{bad:?}");
    }
    let prefs = TouchPrefs::from_bytes(b"touch-prefs 1 0 55\nbutton 2 0 0 100\n").unwrap();
    assert_eq!(prefs.opacity(), 1.0);
    assert_eq!(prefs.scale(ControlKind::Button, FIRE), TouchPrefs::SCALE.1);
}

#[test]
fn while_editing_the_controls_claim_nothing_and_are_shown_in_full() {
    let mut controls = fading();
    let mut map = map();
    feed(
        &mut controls,
        &mut map,
        &[down(1, 100.0, 300.0), moved(1, 164.0, 300.0), key_down()],
    );
    for _ in 0..5 {
        feed(&mut controls, &mut map, &[]);
    }
    assert_eq!(opacities(&controls), (0.0, 0.0), "hidden by the keyboard");
    controls.set_editing(true);
    assert!(controls.editing());
    let frame = feed(&mut controls, &mut map, &[]);
    assert_eq!(
        frame.stick(Act::Move),
        (0.0, 0.0),
        "what was held is let go"
    );
    assert_eq!(
        opacities(&controls),
        (1.0, 1.0),
        "whatever the device or the fades"
    );
    // A finger on Fire is the edit screen's to drag, not a press.
    let frame = feed(&mut controls, &mut map, &[down(2, 740.0, 340.0)]);
    assert_eq!(controls.claim(2), Some(Claim::World));
    assert_eq!(frame.button(Act::Fire), IDLE);
    assert_eq!(frame.pointer_presses().len(), 1);
    // Which control is under a point: the topmost in claim order, look zones never.
    assert_eq!(controls.control_at((740.0, 340.0)), Some(1));
    assert_eq!(controls.control_at((104.0, 296.0)), Some(0));
    assert_eq!(controls.control_at((500.0, 100.0)), None);
    controls.set_editing(false);
    feed(&mut controls, &mut map, &[up(2, 740.0, 340.0), gone(2)]);
    let frame = feed(&mut controls, &mut map, &[down(3, 740.0, 340.0)]);
    assert_eq!(frame.button(Act::Fire), PRESSED);
}

// A finger the map saw arrive. The host reports a touch entering as a move before its press
// (winit's `PointerEntered`), so the map already knows the pointer when a control claims it.

#[test]
fn a_finger_seen_arriving_is_no_pointer_once_a_control_claims_it() {
    let mut controls = controls();
    let mut map = map();
    let frame = feed(&mut controls, &mut map, &[moved(1, 740.0, 340.0)]);
    assert!(frame.pointer(1).is_some(), "arrived, and nobody's yet");
    let frame = feed(&mut controls, &mut map, &[down(1, 740.0, 340.0)]);
    assert_eq!(frame.button(Act::Fire), PRESSED);
    assert!(frame.pointers().is_empty(), "the map forgot it");
    assert_eq!(frame.button(Act::Poke), IDLE);
    // Cancelled mid-press: the control lets go and nothing is left behind in the map.
    let frame = feed(&mut controls, &mut map, &[gone(1)]);
    assert_eq!(frame.button(Act::Fire), RELEASED);
    assert!(frame.pointers().is_empty());
    assert!(feed(&mut controls, &mut map, &[]).pointers().is_empty());
}

#[test]
fn a_finger_seen_arriving_that_nothing_claims_stays_a_pointer() {
    let layout = TouchLayout::new().button(ButtonSpec::new(
        FIRE,
        Place::new((1.0, 1.0), (-20.0, -20.0)),
        (80.0, 80.0),
    ));
    let mut controls = controls_with(layout);
    let mut map = map();
    feed(&mut controls, &mut map, &[moved(1, 500.0, 100.0)]);
    let frame = feed(&mut controls, &mut map, &[down(1, 500.0, 100.0)]);
    assert_eq!(frame.button(Act::Poke), PRESSED);
    assert_eq!(frame.pointer(1).map(|p| (p.x, p.y)), Some((500.0, 100.0)));
    let frame = feed(&mut controls, &mut map, &[gone(1)]);
    assert_eq!(frame.button(Act::Poke), RELEASED);
    assert!(frame.pointers().is_empty());
}
