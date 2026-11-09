//! Input action map. The button cases port Meat Grinder's tests/input.test.js (master,
//! fefc334) from its single jump action to any number of actions; the browser-only cases
//! (blocking scroll and zoom) belong to the window host.

use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_platform::input::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Jump,
    Pause,
    Mute,
    Fire,
    Move,
    Aim,
    Throttle,
}

impl StateHash for Act {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

use InputEvent::*;
use Key::*;

fn down(key: Key) -> InputEvent {
    KeyDown { key, repeat: false }
}
fn repeat(key: Key) -> InputEvent {
    KeyDown { key, repeat: true }
}
fn up(key: Key) -> InputEvent {
    KeyUp { key }
}
fn touch_down(id: u64) -> InputEvent {
    PointerDown {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x: 1.0,
        y: 2.0,
    }
}
fn touch_up(id: u64) -> InputEvent {
    PointerUp {
        id,
        kind: PointerKind::Touch,
        button: MouseButton::Left,
        x: 1.0,
        y: 2.0,
    }
}
fn click(id: u64, button: MouseButton) -> InputEvent {
    PointerDown {
        id,
        kind: PointerKind::Mouse,
        button,
        x: 5.0,
        y: 6.0,
    }
}
fn unclick(id: u64, button: MouseButton) -> InputEvent {
    PointerUp {
        id,
        kind: PointerKind::Mouse,
        button,
        x: 5.0,
        y: 6.0,
    }
}

/// Meat Grinder's controls: Space, Up, W, left mouse and touch jump; P and Esc pause; M mutes.
fn meat_grinder() -> ActionMap<Act> {
    let mut map = ActionMap::new();
    for key in [Space, ArrowUp, KeyW] {
        map.bind_button(Act::Jump, Button::Key(key));
    }
    map.bind_button(Act::Jump, Button::Mouse(MouseButton::Left));
    map.bind_button(Act::Jump, Button::Touch);
    map.bind_button(Act::Pause, Button::Key(KeyP));
    map.bind_button(Act::Pause, Button::Key(Escape));
    map.bind_button(Act::Mute, Button::Key(KeyM));
    map
}

fn feed(map: &mut ActionMap<Act>, events: &[InputEvent]) -> InputFrame<Act> {
    for &event in events {
        map.handle(event);
    }
    map.take_step()
}

#[test]
fn nothing_is_held_or_pressed_at_start() {
    let frame = meat_grinder().take_step();
    assert_eq!(frame.button(Act::Jump), ButtonState::default());
    assert!(!frame.held(Act::Jump));
    assert_eq!(frame.presses(Act::Jump), 0);
}

#[test]
fn every_bound_source_presses_and_holds_the_action() {
    let sources = [
        vec![down(Space)],
        vec![down(ArrowUp)],
        vec![down(KeyW)],
        vec![click(1, MouseButton::Left)],
        vec![touch_down(7)],
    ];
    for events in sources {
        let frame = feed(&mut meat_grinder(), &events);
        assert!(frame.held(Act::Jump), "{events:?}");
        assert_eq!(frame.presses(Act::Jump), 1, "{events:?}");
    }
}

#[test]
fn other_keys_and_buttons_do_nothing() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[
            down(KeyA),
            click(1, MouseButton::Right),
            click(1, MouseButton::Middle),
        ],
    );
    assert!(!frame.held(Act::Jump));
    assert_eq!(frame.presses(Act::Jump), 0);
}

#[test]
fn each_new_press_counts_once_and_auto_repeat_adds_nothing() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[down(Space), repeat(Space), repeat(Space), down(Space)],
    );
    assert_eq!(frame.presses(Act::Jump), 1);
}

#[test]
fn auto_repeat_then_one_key_up_releases() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[down(Space), repeat(Space), up(Space)]);
    assert!(!frame.held(Act::Jump));
    assert_eq!(
        frame.button(Act::Jump),
        ButtonState {
            held: false,
            presses: 1,
            releases: 1
        }
    );
}

#[test]
fn a_press_and_release_inside_one_step_still_counts() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[down(Space), up(Space)]);
    assert!(!frame.held(Act::Jump));
    assert_eq!(frame.presses(Act::Jump), 1);
}

#[test]
fn held_until_every_held_source_is_released() {
    let mut map = meat_grinder();
    assert!(feed(&mut map, &[down(Space), down(KeyW)]).held(Act::Jump));
    assert!(feed(&mut map, &[up(Space)]).held(Act::Jump));
    assert!(!feed(&mut map, &[up(KeyW)]).held(Act::Jump));
}

#[test]
fn a_second_source_counts_as_a_new_press() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[down(Space), down(KeyW)]);
    assert_eq!(frame.presses(Act::Jump), 2);
}

#[test]
fn key_up_for_a_key_never_pressed_changes_nothing() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[up(Space), down(Space)]);
    assert_eq!(
        frame.button(Act::Jump),
        ButtonState {
            held: true,
            presses: 1,
            releases: 0
        }
    );
}

#[test]
fn a_click_holds_and_lifting_releases() {
    let mut map = meat_grinder();
    assert!(feed(&mut map, &[click(1, MouseButton::Left)]).held(Act::Jump));
    assert!(!feed(&mut map, &[unclick(1, MouseButton::Left)]).held(Act::Jump));
}

#[test]
fn a_second_finger_counts_and_both_must_lift() {
    let mut map = meat_grinder();
    assert_eq!(
        feed(&mut map, &[touch_down(1), touch_down(2)]).presses(Act::Jump),
        2
    );
    assert!(feed(&mut map, &[touch_up(1)]).held(Act::Jump));
    assert!(!feed(&mut map, &[touch_up(2)]).held(Act::Jump));
}

#[test]
fn a_cancelled_pointer_releases() {
    let mut map = meat_grinder();
    feed(&mut map, &[touch_down(3)]);
    let frame = feed(&mut map, &[PointerGone { id: 3 }]);
    assert_eq!(
        frame.button(Act::Jump),
        ButtonState {
            held: false,
            presses: 0,
            releases: 1
        }
    );
    assert!(frame.pointers().is_empty());
}

#[test]
fn a_key_and_a_pointer_together_hold_until_both_release() {
    let mut map = meat_grinder();
    feed(&mut map, &[down(Space), touch_down(1)]);
    assert!(feed(&mut map, &[up(Space)]).held(Act::Jump));
    assert!(!feed(&mut map, &[touch_up(1)]).held(Act::Jump));
}

#[test]
fn losing_focus_releases_everything_and_keys_work_after() {
    let mut map = meat_grinder();
    feed(
        &mut map,
        &[down(Space), touch_down(1), click(2, MouseButton::Left)],
    );
    let frame = feed(&mut map, &[FocusLost]);
    assert!(!frame.held(Act::Jump));
    assert_eq!(frame.releases(Act::Jump), 3);
    assert!(
        frame
            .pointers()
            .iter()
            .all(|p| p.kind != PointerKind::Touch)
    );
    // The key was released by the blur, so pressing it again is a new press.
    let frame = feed(&mut map, &[down(Space)]);
    assert!(frame.held(Act::Jump));
    assert_eq!(frame.presses(Act::Jump), 1);
}

#[test]
fn utility_actions_count_separately_and_never_jump() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[down(KeyP), up(KeyP), down(Escape), down(KeyM)]);
    assert_eq!(frame.presses(Act::Pause), 2);
    assert_eq!(frame.presses(Act::Mute), 1);
    assert_eq!(frame.presses(Act::Jump), 0);
}

#[test]
fn holding_a_key_is_one_press_across_steps() {
    let mut map = meat_grinder();
    assert_eq!(feed(&mut map, &[down(KeyP)]).presses(Act::Pause), 1);
    assert_eq!(feed(&mut map, &[repeat(KeyP)]).presses(Act::Pause), 0);
    assert!(feed(&mut map, &[]).held(Act::Pause));
}

#[test]
fn presses_go_to_the_first_step_only() {
    let mut map = meat_grinder();
    map.handle(down(Space));
    assert_eq!(map.take_step().presses(Act::Jump), 1);
    let second = map.take_step();
    assert_eq!(second.presses(Act::Jump), 0);
    assert!(second.held(Act::Jump));
}

#[test]
fn unbound_actions_read_as_idle() {
    let frame = meat_grinder().take_step();
    assert_eq!(frame.button(Act::Fire), ButtonState::default());
    assert_eq!(frame.axis(Act::Throttle), 0.0);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
}

// Gamepads.

fn pad_down(pad: u32, button: PadButton) -> InputEvent {
    PadButtonDown { pad, button }
}
fn pad_up(pad: u32, button: PadButton) -> InputEvent {
    PadButtonUp { pad, button }
}
fn pad_axis(pad: u32, axis: PadAxis, value: f64) -> InputEvent {
    PadAxisMoved { pad, axis, value }
}

#[test]
fn pad_slots_any_and_index() {
    let mut map = ActionMap::new();
    map.bind_button(Act::Jump, Button::Pad(PadSlot::Any, PadButton::South));
    map.bind_button(Act::Fire, Button::Pad(PadSlot::Index(1), PadButton::South));
    let frame = feed(&mut map, &[pad_down(0, PadButton::South)]);
    assert!(frame.held(Act::Jump));
    assert!(!frame.held(Act::Fire));
    let frame = feed(&mut map, &[pad_down(1, PadButton::South)]);
    assert!(frame.held(Act::Fire));
    assert_eq!(
        frame.presses(Act::Jump),
        1,
        "pad 1's press also counts for Any"
    );
}

#[test]
fn a_disconnected_pad_releases_its_buttons_and_axes() {
    let mut map = ActionMap::new();
    map.bind_button(Act::Jump, Button::Pad(PadSlot::Any, PadButton::South));
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::RightTrigger,
            dead_zone: 0.1,
        },
    );
    feed(
        &mut map,
        &[
            pad_down(0, PadButton::South),
            pad_axis(0, PadAxis::RightTrigger, 1.0),
        ],
    );
    let frame = feed(&mut map, &[PadDisconnected { pad: 0 }]);
    assert_eq!(
        frame.button(Act::Jump),
        ButtonState {
            held: false,
            presses: 0,
            releases: 1
        }
    );
    assert_eq!(frame.axis(Act::Throttle), 0.0);
    // A button-up for the gone pad changes nothing.
    assert_eq!(
        feed(&mut map, &[pad_up(0, PadButton::South)]).releases(Act::Jump),
        0
    );
}

// Dead zones (Josh Sutphin, "Doing Thumbstick Dead Zones Right", 2013:
// https://www.gamedeveloper.com/business/doing-thumbstick-dead-zones-right).

#[test]
fn dead_zone_1d_zeroes_below_and_rescales_above() {
    assert_eq!(dead_zone_1d(0.2, 0.25), 0.0);
    assert_eq!(dead_zone_1d(-0.2, 0.25), 0.0);
    assert_eq!(dead_zone_1d(0.25, 0.25), 0.0);
    assert_eq!(dead_zone_1d(1.0, 0.25), 1.0);
    assert_eq!(dead_zone_1d(-1.0, 0.25), -1.0);
    assert_eq!(dead_zone_1d(0.625, 0.25), 0.5);
    assert_eq!(dead_zone_1d(-0.625, 0.25), -0.5);
    assert_eq!(dead_zone_1d(1.2, 0.25), 1.0, "clamped to 1");
    assert_eq!(dead_zone_1d(0.5, 0.0), 0.5, "no dead zone");
}

#[test]
fn dead_zone_2d_is_scaled_radial() {
    assert_eq!(dead_zone_2d(0.1, 0.1, 0.25), (0.0, 0.0));
    // Magnitude 0.625 along x rescales to 0.5, keeping the direction.
    assert_eq!(dead_zone_2d(0.625, 0.0, 0.25), (0.5, 0.0));
    let (x, y) = dead_zone_2d(0.375, -0.5, 0.25);
    // |(0.375, -0.5)| = 0.625 -> 0.5, same direction (0.6, -0.8).
    assert!(
        (x - 0.3).abs() < 1e-15 && (y + 0.4).abs() < 1e-15,
        "{x}, {y}"
    );
    // Unlike a per-axis dead zone, a small y survives when x is large (no cardinal snap).
    let (_, y) = dead_zone_2d(0.9, 0.1, 0.25);
    assert!(y > 0.0);
    // Corners above magnitude 1 are clamped to 1.
    let (x, y) = dead_zone_2d(1.0, 1.0, 0.25);
    assert!(((x * x + y * y) - 1.0).abs() < 1e-15);
}

// Axes and sticks.

#[test]
fn a_key_pair_axis_is_minus_one_zero_or_one_and_opposites_cancel() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Keys {
            negative: Button::Key(KeyS),
            positive: Button::Key(KeyW),
        },
    );
    assert_eq!(feed(&mut map, &[down(KeyW)]).axis(Act::Throttle), 1.0);
    assert_eq!(feed(&mut map, &[down(KeyS)]).axis(Act::Throttle), 0.0);
    assert_eq!(feed(&mut map, &[up(KeyW)]).axis(Act::Throttle), -1.0);
}

#[test]
fn the_largest_magnitude_source_wins() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Keys {
            negative: Button::Key(KeyS),
            positive: Button::Key(KeyW),
        },
    );
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::LeftY,
            dead_zone: 0.0,
        },
    );
    assert_eq!(
        feed(&mut map, &[pad_axis(0, PadAxis::LeftY, -0.5)]).axis(Act::Throttle),
        -0.5
    );
    assert_eq!(
        feed(&mut map, &[down(KeyW)]).axis(Act::Throttle),
        1.0,
        "key beats a half stick"
    );
    assert_eq!(feed(&mut map, &[up(KeyW)]).axis(Act::Throttle), -0.5);
}

#[test]
fn pad_slot_any_takes_the_pad_pushed_furthest() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::LeftX,
            dead_zone: 0.0,
        },
    );
    let frame = feed(
        &mut map,
        &[
            pad_axis(0, PadAxis::LeftX, 0.3),
            pad_axis(1, PadAxis::LeftX, -0.6),
        ],
    );
    assert_eq!(frame.axis(Act::Throttle), -0.6);
}

#[test]
fn pad_axes_use_their_bindings_dead_zone() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::RightTrigger,
            dead_zone: DEFAULT_DEAD_ZONE,
        },
    );
    assert_eq!(
        feed(&mut map, &[pad_axis(0, PadAxis::RightTrigger, 0.2)]).axis(Act::Throttle),
        0.0
    );
    assert_eq!(
        feed(&mut map, &[pad_axis(0, PadAxis::RightTrigger, 0.625)]).axis(Act::Throttle),
        0.5
    );
}

#[test]
fn key_sticks_are_unit_length_on_diagonals() {
    let mut map = ActionMap::new();
    map.bind_stick(
        Act::Move,
        StickSource::Keys {
            left: Button::Key(KeyA),
            right: Button::Key(KeyD),
            up: Button::Key(KeyW),
            down: Button::Key(KeyS),
        },
    );
    assert_eq!(feed(&mut map, &[down(KeyD)]).stick(Act::Move), (1.0, 0.0));
    assert_eq!(
        feed(&mut map, &[up(KeyD), down(KeyW)]).stick(Act::Move),
        (0.0, -1.0),
        "up is -y"
    );
    let (x, y) = feed(&mut map, &[down(KeyD)]).stick(Act::Move);
    assert!(((x * x + y * y) - 1.0).abs() < 1e-15 && x > 0.0 && y < 0.0);
}

#[test]
fn pad_sticks_combine_x_and_y_through_the_radial_dead_zone() {
    let mut map = ActionMap::new();
    map.bind_stick(
        Act::Aim,
        StickSource::Pad {
            slot: PadSlot::Any,
            stick: Stick::Right,
            dead_zone: 0.25,
        },
    );
    let frame = feed(
        &mut map,
        &[
            pad_axis(0, PadAxis::RightX, 0.375),
            pad_axis(0, PadAxis::RightY, -0.5),
        ],
    );
    let (x, y) = frame.stick(Act::Aim);
    assert!(
        (x - 0.3).abs() < 1e-15 && (y + 0.4).abs() < 1e-15,
        "{x}, {y}"
    );
}

#[test]
fn losing_focus_zeroes_pad_axes() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::LeftX,
            dead_zone: 0.0,
        },
    );
    feed(&mut map, &[pad_axis(0, PadAxis::LeftX, 0.8)]);
    assert_eq!(feed(&mut map, &[FocusLost]).axis(Act::Throttle), 0.0);
}

// Pointers.

#[test]
fn pointers_report_logical_positions_and_buttons() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[PointerMoved {
            id: 1,
            kind: PointerKind::Mouse,
            x: 10.0,
            y: 20.0,
        }],
    );
    assert_eq!(
        frame.pointer(1),
        Some(&Pointer {
            id: 1,
            kind: PointerKind::Mouse,
            x: 10.0,
            y: 20.0,
            buttons: 0
        })
    );
    let frame = feed(&mut map, &[click(1, MouseButton::Right)]);
    let p = frame.pointer(1).unwrap();
    assert_eq!((p.x, p.y), (5.0, 6.0));
    assert_eq!(p.buttons, 1 << (MouseButton::Right as u8));
}

#[test]
fn a_mouse_stays_after_its_button_lifts_but_a_finger_does_not() {
    let mut map = meat_grinder();
    feed(&mut map, &[click(1, MouseButton::Left), touch_down(9)]);
    let frame = feed(&mut map, &[unclick(1, MouseButton::Left), touch_up(9)]);
    assert!(frame.pointer(1).is_some());
    assert!(frame.pointer(9).is_none());
}

#[test]
fn pointers_are_listed_by_id() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[touch_down(5), touch_down(2), touch_down(8)]);
    let ids: Vec<u64> = frame.pointers().iter().map(|p| p.id).collect();
    assert_eq!(ids, [2, 5, 8]);
}

#[test]
fn a_pen_counts_as_a_mouse_button() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[PointerDown {
            id: 4,
            kind: PointerKind::Pen,
            button: MouseButton::Left,
            x: 0.0,
            y: 0.0,
        }],
    );
    assert!(frame.held(Act::Jump));
}

#[test]
fn the_wheel_accumulates_per_step() {
    let mut map = meat_grinder();
    assert_eq!(
        feed(
            &mut map,
            &[Wheel { dx: 0.0, dy: 1.0 }, Wheel { dx: 0.5, dy: 2.0 }]
        )
        .wheel(),
        (0.5, 3.0)
    );
    assert_eq!(map.take_step().wheel(), (0.0, 0.0));
}

// Replays.

#[test]
fn frames_hash_their_contents() {
    let mut a = meat_grinder();
    let mut b = meat_grinder();
    assert_eq!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    a.handle(down(Space));
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
}

/// Recorded from the native build on 2026-10-30; the Wasm run checks both builds agree.
#[test]
fn golden_hash_of_a_scripted_session() {
    let mut map = meat_grinder();
    map.bind_stick(
        Act::Move,
        StickSource::Pad {
            slot: PadSlot::Any,
            stick: Stick::Left,
            dead_zone: DEFAULT_DEAD_ZONE,
        },
    );
    map.bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Index(0),
            axis: PadAxis::RightTrigger,
            dead_zone: 0.1,
        },
    );
    let mut frames = Vec::new();
    for step in 0..600u32 {
        let t = step as f64 / 600.0;
        let mut events = vec![
            pad_axis(0, PadAxis::LeftX, t * 2.0 - 1.0),
            pad_axis(0, PadAxis::LeftY, 1.0 - t * 1.5),
            pad_axis(0, PadAxis::RightTrigger, t),
            PointerMoved {
                id: 1,
                kind: PointerKind::Mouse,
                x: t * 640.0,
                y: 360.0 - t * 100.0,
            },
        ];
        if step % 7 == 0 {
            events.push(down(Space));
        }
        if step % 7 == 3 {
            events.push(up(Space));
        }
        if step % 50 == 10 {
            events.push(touch_down(100 + step as u64));
        }
        frames.push(feed(&mut map, &events));
    }
    let actual = state_hash(&frames);
    // GOLDEN: re-record on first run (input gained last-device and press/release, Nov 9)
    assert_eq!(actual, 0, "actual: {actual:#018x}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "dead_zone must be in [0, 1)")]
fn a_dead_zone_of_1_or_more_is_rejected() {
    ActionMap::<Act>::new().bind_axis(
        Act::Throttle,
        AxisSource::Pad {
            slot: PadSlot::Any,
            axis: PadAxis::LeftX,
            dead_zone: 1.0,
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "dead_zone must be in [0, 1)")]
fn a_negative_stick_dead_zone_is_rejected() {
    ActionMap::<Act>::new().bind_stick(
        Act::Aim,
        StickSource::Pad {
            slot: PadSlot::Any,
            stick: Stick::Left,
            dead_zone: -0.1,
        },
    );
}

#[test]
fn auto_repeat_after_losing_focus_is_not_a_new_press() {
    // The key is still physically down after the blur released it; its auto-repeat must not
    // count as pressing it again.
    let mut map = meat_grinder();
    feed(&mut map, &[down(Space), FocusLost]);
    let frame = feed(&mut map, &[repeat(Space), repeat(Space)]);
    assert_eq!(frame.button(Act::Jump), ButtonState::default());
}

// The last device and pointer presses per step (track G, M1 input, Nov 9).

#[test]
fn nothing_has_been_used_at_start() {
    let mut map = meat_grinder();
    let frame = map.take_step();
    assert_eq!(frame.last_device(), None);
    assert!(frame.pointer_presses().is_empty());
}

#[test]
fn the_last_device_is_whatever_was_used_last_and_stays() {
    let mut map = meat_grinder();
    assert_eq!(
        feed(&mut map, &[down(Space)]).last_device(),
        Some(Device::Keyboard)
    );
    assert_eq!(
        feed(&mut map, &[]).last_device(),
        Some(Device::Keyboard),
        "it stays"
    );
    let pad = PadButtonDown {
        pad: 0,
        button: PadButton::South,
    };
    assert_eq!(feed(&mut map, &[pad]).last_device(), Some(Device::Gamepad));
    assert_eq!(
        feed(&mut map, &[click(0, MouseButton::Left)]).last_device(),
        Some(Device::Mouse)
    );
    assert_eq!(
        feed(&mut map, &[touch_down(9)]).last_device(),
        Some(Device::Touch)
    );
    let pen = PointerMoved {
        id: 1,
        kind: PointerKind::Pen,
        x: 0.0,
        y: 0.0,
    };
    assert_eq!(feed(&mut map, &[pen]).last_device(), Some(Device::Pen));
    assert_eq!(
        feed(&mut map, &[Wheel { dx: 0.0, dy: 1.0 }]).last_device(),
        Some(Device::Mouse)
    );
    // Within one step, the latest wins.
    assert_eq!(
        feed(&mut map, &[pad, down(KeyW)]).last_device(),
        Some(Device::Keyboard)
    );
}

#[test]
fn releases_and_resting_sticks_dont_change_the_last_device() {
    let mut map = meat_grinder();
    feed(&mut map, &[down(Space)]);
    let pad_up = PadButtonUp {
        pad: 0,
        button: PadButton::South,
    };
    assert_eq!(
        feed(&mut map, &[pad_up]).last_device(),
        Some(Device::Keyboard)
    );
    // A stick drifting inside the default dead zone isn't the player picking up the pad.
    let drift = pad_axis(0, PadAxis::LeftX, DEFAULT_DEAD_ZONE / 2.0);
    assert_eq!(
        feed(&mut map, &[drift]).last_device(),
        Some(Device::Keyboard)
    );
    let push = pad_axis(0, PadAxis::LeftX, 0.9);
    assert_eq!(feed(&mut map, &[push]).last_device(), Some(Device::Gamepad));
    feed(&mut map, &[down(KeyW), up(KeyW)]);
    assert_eq!(
        feed(&mut map, &[unclick(0, MouseButton::Left)]).last_device(),
        Some(Device::Keyboard),
        "a release isn't a use"
    );
}

#[test]
fn pointer_presses_and_releases_are_listed_in_order_for_their_step() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[
            click(0, MouseButton::Left),
            unclick(0, MouseButton::Left),
            touch_down(7),
        ],
    );
    assert_eq!(
        frame.pointer_presses(),
        [
            PointerPress {
                id: 0,
                kind: PointerKind::Mouse,
                button: MouseButton::Left,
                x: 5.0,
                y: 6.0,
                down: true,
            },
            PointerPress {
                id: 0,
                kind: PointerKind::Mouse,
                button: MouseButton::Left,
                x: 5.0,
                y: 6.0,
                down: false,
            },
            PointerPress {
                id: 7,
                kind: PointerKind::Touch,
                button: MouseButton::Left,
                x: 1.0,
                y: 2.0,
                down: true,
            },
        ]
    );
    assert!(
        map.take_step().pointer_presses().is_empty(),
        "each step's own"
    );
}

#[test]
fn a_tap_inside_one_step_is_still_seen() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &[touch_down(3), touch_up(3)]);
    assert!(
        frame.pointers().is_empty(),
        "the finger is gone by the step"
    );
    let downs: Vec<bool> = frame.pointer_presses().iter().map(|p| p.down).collect();
    assert_eq!(downs, [true, false]);
}

#[test]
fn a_pointer_gone_without_lifting_lists_no_release() {
    let mut map = meat_grinder();
    feed(&mut map, &[touch_down(3)]);
    let frame = feed(&mut map, &[PointerGone { id: 3 }]);
    assert!(
        frame.pointer_presses().is_empty(),
        "a cancelled touch, not a tap"
    );
}

#[test]
fn frames_hash_their_last_device_and_presses() {
    let mut a = meat_grinder();
    let mut b = meat_grinder();
    a.handle(down(KeyX));
    a.handle(up(KeyX));
    b.handle(PadButtonDown {
        pad: 0,
        button: PadButton::North,
    });
    b.handle(PadButtonUp {
        pad: 0,
        button: PadButton::North,
    });
    // Neither presses a bound action, so only the last device differs.
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    a.handle(click(0, MouseButton::Right));
    b.handle(click(0, MouseButton::Right));
    b.handle(unclick(0, MouseButton::Right));
    a.handle(unclick(0, MouseButton::Right));
    assert_eq!(
        state_hash(&a.take_step()),
        state_hash(&b.take_step()),
        "the same presses in the same order"
    );
}
