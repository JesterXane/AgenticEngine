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
    map.bind_button(Act::Fire, Button::Virtual(1));
    map.bind_stick(Act::Move, StickSource::Virtual(2));
    map.bind_delta(Act::Aim, DeltaSource::Virtual(3));
    map.bind_delta(Act::Aim, DeltaSource::MouseMotion);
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
        // Virtual sources, deltas and taps (track G, M2 step 1).
        if step % 11 == 0 {
            events.push(VirtualDown { id: 1 });
        }
        if step % 11 == 5 {
            events.push(VirtualUp { id: 1 });
        }
        events.push(VirtualStick {
            id: 2,
            x: 1.0 - t,
            y: t * 0.5,
        });
        events.push(VirtualDelta {
            id: 3,
            dx: t * 3.0,
            dy: -t,
        });
        if step % 9 == 4 {
            events.push(MouseMotion { dx: 2.0, dy: t });
        }
        if step % 40 == 20 {
            events.push(VirtualTap {
                id: 3,
                x: t * 640.0,
                y: 100.0,
            });
            events.push(DeviceUsed {
                device: Device::Touch,
            });
        }
        frames.push(feed(&mut map, &events));
    }
    let actual = state_hash(&frames);
    // GOLDEN: re-recorded 2026-11-12, natively, and the Wasm build (Node) gives the same value.
    // The input frame gained last-device and press/release on Nov 9 (M1), and deltas and taps on
    // Nov 11 (M2 step 1: every frame now also hashes its delta and tap lists, and this script
    // gained virtual buttons, a virtual stick, deltas, mouse motion and taps).
    assert_eq!(actual, 0x628a_6d3d_8495_0718, "actual: {actual:#018x}");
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

// Virtual sources, the delta kind and taps (track G, M2 step 1; `DECISIONS.md`, "Track G wave
// 2: M2, M5, M6 rest, M7, M9 and M13": virtual sources at event time, and a delta action kind
// shared with mouse look). On-screen controls (`input::touch`) feed these events.

const FIRE: u32 = 1;
const STICK: u32 = 2;
const LOOK: u32 = 3;

fn v_down(id: u32) -> InputEvent {
    VirtualDown { id }
}
fn v_up(id: u32) -> InputEvent {
    VirtualUp { id }
}
fn v_stick(id: u32, x: f64, y: f64) -> InputEvent {
    VirtualStick { id, x, y }
}
fn v_delta(id: u32, dx: f64, dy: f64) -> InputEvent {
    VirtualDelta { id, dx, dy }
}

/// Fire on a key, a pad button and a virtual button; Move on a pad stick and a virtual stick;
/// Aim (a delta) on a virtual drag and mouse motion.
fn virtual_map() -> ActionMap<Act> {
    let mut map = ActionMap::new();
    map.bind_button(Act::Fire, Button::Key(KeyF));
    map.bind_button(Act::Fire, Button::Pad(PadSlot::Any, PadButton::South));
    map.bind_button(Act::Fire, Button::Virtual(FIRE));
    map.bind_stick(
        Act::Move,
        StickSource::Pad {
            slot: PadSlot::Any,
            stick: Stick::Left,
            dead_zone: 0.0,
        },
    );
    map.bind_stick(Act::Move, StickSource::Virtual(STICK));
    map.bind_delta(Act::Aim, DeltaSource::Virtual(LOOK));
    map.bind_delta(Act::Aim, DeltaSource::MouseMotion);
    map
}

#[test]
fn virtual_presses_count_like_keys() {
    let mut map = virtual_map();
    let frame = feed(&mut map, &[v_down(FIRE)]);
    assert_eq!(
        frame.button(Act::Fire),
        ButtonState {
            held: true,
            presses: 1,
            releases: 0
        }
    );
    // Held across steps without counting again, and a second down of a held source is nothing.
    let frame = feed(&mut map, &[v_down(FIRE)]);
    assert_eq!(
        frame.button(Act::Fire),
        ButtonState {
            held: true,
            presses: 0,
            releases: 0
        }
    );
    let frame = feed(&mut map, &[v_up(FIRE)]);
    assert_eq!(
        frame.button(Act::Fire),
        ButtonState {
            held: false,
            presses: 0,
            releases: 1
        }
    );
    // A press and release inside one step still counts.
    let frame = feed(&mut map, &[v_down(FIRE), v_up(FIRE)]);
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
fn another_virtual_id_does_nothing() {
    let mut map = virtual_map();
    let frame = feed(
        &mut map,
        &[v_down(99), v_stick(98, 1.0, 0.0), v_delta(97, 5.0, 5.0)],
    );
    assert_eq!(frame.button(Act::Fire), ButtonState::default());
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(frame.delta(Act::Aim), (0.0, 0.0));
}

#[test]
fn a_virtual_button_and_a_key_hold_until_both_release() {
    let mut map = virtual_map();
    assert_eq!(
        feed(&mut map, &[down(KeyF), v_down(FIRE)]).presses(Act::Fire),
        2
    );
    assert!(feed(&mut map, &[up(KeyF)]).held(Act::Fire));
    assert!(!feed(&mut map, &[v_up(FIRE)]).held(Act::Fire));
}

#[test]
fn virtual_buttons_drive_key_pair_axes_and_key_sticks() {
    let mut map = ActionMap::new();
    map.bind_axis(
        Act::Throttle,
        AxisSource::Keys {
            negative: Button::Virtual(10),
            positive: Button::Virtual(11),
        },
    );
    map.bind_stick(
        Act::Move,
        StickSource::Keys {
            left: Button::Virtual(20),
            right: Button::Virtual(21),
            up: Button::Virtual(22),
            down: Button::Virtual(23),
        },
    );
    let frame = feed(&mut map, &[v_down(11), v_down(21)]);
    assert_eq!(frame.axis(Act::Throttle), 1.0);
    assert_eq!(frame.stick(Act::Move), (1.0, 0.0));
    let frame = feed(&mut map, &[v_down(10), v_up(21), v_down(22)]);
    assert_eq!(frame.axis(Act::Throttle), 0.0, "opposites cancel");
    assert_eq!(frame.stick(Act::Move), (0.0, -1.0));
}

#[test]
fn a_virtual_stick_keeps_its_value_until_it_changes() {
    let mut map = virtual_map();
    assert_eq!(
        feed(&mut map, &[v_stick(STICK, 0.5, -0.25)]).stick(Act::Move),
        (0.5, -0.25)
    );
    assert_eq!(feed(&mut map, &[]).stick(Act::Move), (0.5, -0.25));
    assert_eq!(
        feed(&mut map, &[v_stick(STICK, 0.0, 0.0)]).stick(Act::Move),
        (0.0, 0.0)
    );
}

#[test]
fn the_largest_stick_wins_across_virtual_and_pad() {
    let mut map = virtual_map();
    let frame = feed(
        &mut map,
        &[pad_axis(0, PadAxis::LeftX, 0.5), v_stick(STICK, 0.0, 0.75)],
    );
    assert_eq!(
        frame.stick(Act::Move),
        (0.0, 0.75),
        "the virtual stick is further"
    );
    let frame = feed(&mut map, &[pad_axis(0, PadAxis::LeftX, -1.0)]);
    assert_eq!(frame.stick(Act::Move), (-1.0, 0.0), "now the pad is");
    let frame = feed(&mut map, &[pad_axis(0, PadAxis::LeftX, 0.0)]);
    assert_eq!(frame.stick(Act::Move), (0.0, 0.75));
}

#[test]
fn a_virtual_stick_is_clamped_to_length_1_and_bad_values_are_zero() {
    let mut map = virtual_map();
    let (x, y) = feed(&mut map, &[v_stick(STICK, 3.0, 4.0)]).stick(Act::Move);
    assert!(
        (x - 0.6).abs() < 1e-15 && (y - 0.8).abs() < 1e-15,
        "{x}, {y}"
    );
    for (x, y) in [(f64::NAN, 0.0), (0.0, f64::INFINITY)] {
        assert_eq!(
            feed(&mut map, &[v_stick(STICK, x, y)]).stick(Act::Move),
            (0.0, 0.0)
        );
    }
}

#[test]
fn deltas_sum_within_a_step_and_restart_each_step() {
    let mut map = virtual_map();
    let frame = feed(
        &mut map,
        &[v_delta(LOOK, 3.0, -1.0), v_delta(LOOK, 2.0, 0.5)],
    );
    assert_eq!(frame.delta(Act::Aim), (5.0, -0.5));
    assert_eq!(
        map.take_step().delta(Act::Aim),
        (0.0, 0.0),
        "each step has its own"
    );
}

#[test]
fn deltas_from_different_sources_add() {
    let mut map = virtual_map();
    let frame = feed(
        &mut map,
        &[v_delta(LOOK, 3.0, 1.0), MouseMotion { dx: -1.0, dy: 4.0 }],
    );
    assert_eq!(frame.delta(Act::Aim), (2.0, 5.0));
}

#[test]
fn a_delta_source_bound_twice_to_an_action_counts_once() {
    let mut map = virtual_map();
    map.bind_delta(Act::Aim, DeltaSource::Virtual(LOOK));
    assert_eq!(
        feed(&mut map, &[v_delta(LOOK, 3.0, 1.0)]).delta(Act::Aim),
        (3.0, 1.0)
    );
}

#[test]
fn one_delta_source_can_drive_two_actions() {
    let mut map = virtual_map();
    map.bind_delta(Act::Throttle, DeltaSource::Virtual(LOOK));
    let frame = feed(&mut map, &[v_delta(LOOK, 3.0, 1.0)]);
    assert_eq!(frame.delta(Act::Aim), (3.0, 1.0));
    assert_eq!(frame.delta(Act::Throttle), (3.0, 1.0));
}

#[test]
fn an_unbound_delta_reads_zero_and_bad_deltas_are_dropped() {
    let mut map = virtual_map();
    assert_eq!(map.take_step().delta(Act::Jump), (0.0, 0.0));
    let frame = feed(
        &mut map,
        &[
            v_delta(LOOK, f64::NAN, 1.0),
            v_delta(LOOK, 1.0, 1.0),
            MouseMotion {
                dx: f64::INFINITY,
                dy: 0.0,
            },
        ],
    );
    assert_eq!(frame.delta(Act::Aim), (1.0, 1.0));
}

#[test]
fn focus_loss_releases_virtual_sources() {
    let mut map = virtual_map();
    feed(&mut map, &[v_down(FIRE), v_stick(STICK, 1.0, 0.0)]);
    let frame = feed(
        &mut map,
        &[
            v_delta(LOOK, 9.0, 9.0),
            MouseMotion { dx: 1.0, dy: 1.0 },
            FocusLost,
        ],
    );
    assert_eq!(
        frame.button(Act::Fire),
        ButtonState {
            held: false,
            presses: 0,
            releases: 1
        }
    );
    assert_eq!(frame.stick(Act::Move), (0.0, 0.0));
    assert_eq!(
        frame.delta(Act::Aim),
        (0.0, 0.0),
        "motion from before the blur is dropped, not played on return"
    );
    // The control is still held on screen after the blur; pressing it again is a new press.
    let frame = feed(&mut map, &[v_down(FIRE)]);
    assert_eq!(frame.presses(Act::Fire), 1);
}

#[test]
fn virtual_sources_name_no_device_and_device_used_does() {
    let mut map = virtual_map();
    feed(&mut map, &[down(KeyF)]);
    let frame = feed(
        &mut map,
        &[
            v_down(FIRE),
            v_stick(STICK, 1.0, 0.0),
            v_delta(LOOK, 1.0, 1.0),
            VirtualTap {
                id: LOOK,
                x: 1.0,
                y: 1.0,
            },
        ],
    );
    assert_eq!(
        frame.last_device(),
        Some(Device::Keyboard),
        "whatever feeds a virtual source says which device it was"
    );
    let used = DeviceUsed {
        device: Device::Touch,
    };
    assert_eq!(feed(&mut map, &[used]).last_device(), Some(Device::Touch));
    let motion = MouseMotion { dx: 1.0, dy: 0.0 };
    assert_eq!(feed(&mut map, &[motion]).last_device(), Some(Device::Mouse));
}

#[test]
fn taps_are_listed_in_order_for_their_step() {
    let mut map = virtual_map();
    let frame = feed(
        &mut map,
        &[
            VirtualTap {
                id: LOOK,
                x: 10.0,
                y: 20.0,
            },
            VirtualTap {
                id: 7,
                x: 30.0,
                y: 40.0,
            },
        ],
    );
    assert_eq!(
        frame.taps(),
        [
            Tap {
                id: LOOK,
                x: 10.0,
                y: 20.0
            },
            Tap {
                id: 7,
                x: 30.0,
                y: 40.0
            },
        ]
    );
    assert!(map.take_step().taps().is_empty(), "each step has its own");
}

#[test]
fn frames_hash_their_deltas_and_taps() {
    let mut a = virtual_map();
    let mut b = virtual_map();
    a.handle(v_delta(LOOK, 1.0, 0.0));
    b.handle(v_delta(LOOK, 2.0, 0.0));
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    a.handle(VirtualTap {
        id: LOOK,
        x: 1.0,
        y: 2.0,
    });
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    assert_eq!(state_hash(&a.take_step()), state_hash(&b.take_step()));
}

#[test]
fn nothing_virtual_is_a_finger() {
    let mut map = meat_grinder();
    let frame = feed(
        &mut map,
        &[
            v_down(FIRE),
            VirtualTap {
                id: LOOK,
                x: 1.0,
                y: 2.0,
            },
        ],
    );
    assert!(frame.pointer_presses().is_empty());
    assert!(frame.pointers().is_empty());
    assert_eq!(
        frame.button(Act::Jump),
        ButtonState::default(),
        "Jump is bound to Touch, which a virtual source never matches"
    );
}

// Text input (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"): typed characters,
// editing keys and the input method's composition reach the frame in order, for a text field.

fn typed(text: &str) -> Vec<InputEvent> {
    text.chars().map(|ch| Text { ch }).collect()
}

fn edit(edit: TextEdit) -> InputEvent {
    Edit { edit }
}

fn composing(text: &str, caret: Option<(u32, u32)>) -> Vec<InputEvent> {
    let mut events = vec![ComposeClear];
    events.extend(text.chars().map(|ch| ComposeChar { ch }));
    if let Some((start, end)) = caret {
        events.push(ComposeCaret { start, end });
    }
    events
}

#[test]
fn typed_characters_and_edits_are_listed_in_order_for_their_step() {
    let mut map = meat_grinder();
    let mut events = typed("ab");
    events.push(edit(TextEdit::Backspace));
    events.extend(typed("é"));
    events.push(edit(TextEdit::Left));
    let frame = feed(&mut map, &events);
    assert_eq!(
        frame.text(),
        [
            TextInput::Char('a'),
            TextInput::Char('b'),
            TextInput::Edit(TextEdit::Backspace),
            TextInput::Char('é'),
            TextInput::Edit(TextEdit::Left),
        ]
    );
    assert!(map.take_step().text().is_empty(), "each step has its own");
}

#[test]
fn control_characters_are_not_text() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &typed("a\r\n\t\u{8}\u{7f}\u{0}b"));
    assert_eq!(frame.text(), [TextInput::Char('a'), TextInput::Char('b')]);
}

#[test]
fn text_presses_no_button_and_names_no_device() {
    let mut map = meat_grinder();
    feed(&mut map, &[down(KeyF)]);
    let mut events = typed(" x");
    events.push(edit(TextEdit::Backspace));
    events.extend(composing("ka", Some((2, 2))));
    let frame = feed(&mut map, &events);
    assert_eq!(frame.button(Act::Jump), ButtonState::default());
    assert_eq!(
        frame.last_device(),
        Some(Device::Keyboard),
        "text names no device: a phone's keyboard must not read as a hardware one"
    );
    let mut map = meat_grinder();
    let frame = feed(&mut map, &typed("x"));
    assert_eq!(frame.last_device(), None);
}

#[test]
fn the_composition_is_the_latest_one_sent_and_stays_until_it_changes() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &composing("か", Some((1, 1))));
    assert_eq!(
        frame.composition(),
        &Composition {
            text: "か".into(),
            caret: Some((1, 1)),
        }
    );
    let frame = map.take_step();
    assert_eq!(
        frame.composition().text,
        "か",
        "it stays like a stick's value"
    );
    let mut events = composing("k", Some((1, 1)));
    events.extend(composing("ka", None));
    let frame = feed(&mut map, &events);
    assert_eq!(
        frame.composition(),
        &Composition {
            text: "ka".into(),
            caret: None,
        },
        "a composition sent without a caret hides it"
    );
}

#[test]
fn typed_text_ends_the_composition() {
    let mut map = meat_grinder();
    feed(&mut map, &composing("ka", Some((2, 2))));
    let mut events = vec![ComposeClear];
    events.extend(typed("か"));
    let frame = feed(&mut map, &events);
    assert_eq!(frame.composition(), &Composition::default());
    assert_eq!(frame.text(), [TextInput::Char('か')]);
    // Even without a clear first: committed text replaces what was being composed.
    feed(&mut map, &composing("ka", Some((2, 2))));
    let frame = feed(&mut map, &typed("か"));
    assert!(frame.composition().text.is_empty());
}

#[test]
fn a_composition_caret_is_kept_within_its_text() {
    let mut map = meat_grinder();
    let frame = feed(&mut map, &composing("ab", Some((5, 1))));
    assert_eq!(
        frame.composition().caret,
        Some((1, 2)),
        "ordered, then clamped"
    );
    let frame = feed(&mut map, &composing("ab", Some((9, 9))));
    assert_eq!(frame.composition().caret, Some((2, 2)));
}

#[test]
fn focus_loss_ends_the_composition_and_keeps_text_already_typed() {
    let mut map = meat_grinder();
    let mut events = typed("a");
    events.extend(composing("ka", Some((2, 2))));
    events.push(FocusLost);
    let frame = feed(&mut map, &events);
    assert_eq!(frame.text(), [TextInput::Char('a')]);
    assert_eq!(frame.composition(), &Composition::default());
}

#[test]
fn frames_hash_their_text_and_composition() {
    let mut a = meat_grinder();
    let mut b = meat_grinder();
    let quiet = state_hash(&a.take_step());
    assert_eq!(quiet, state_hash(&b.take_step()));
    a.handle(Text { ch: 'a' });
    b.handle(Text { ch: 'b' });
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    a.handle(Edit {
        edit: TextEdit::Delete,
    });
    b.handle(Edit {
        edit: TextEdit::Backspace,
    });
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    for event in composing("ka", Some((2, 2))) {
        a.handle(event);
    }
    assert_ne!(state_hash(&a.take_step()), state_hash(&b.take_step()));
    for event in composing("", None) {
        a.handle(event);
    }
    assert_eq!(
        state_hash(&a.take_step()),
        quiet,
        "a frame with no text hashes as before text input existed, so earlier goldens hold"
    );
}

#[test]
fn a_scripted_name_replays_to_the_same_frames() {
    let script = |map: &mut ActionMap<Act>| {
        let mut hashes = Vec::new();
        let steps: Vec<Vec<InputEvent>> = vec![
            typed("Wil"),
            composing("l", Some((1, 1))),
            vec![ComposeClear, Text { ch: 'l' }],
            vec![edit(TextEdit::Home), edit(TextEdit::Delete)],
            typed("w"),
        ];
        for events in &steps {
            hashes.push(state_hash(&feed(map, events)));
        }
        hashes
    };
    assert_eq!(script(&mut meat_grinder()), script(&mut meat_grinder()));
}

/// Track L step 2 (`DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs"): the buttons bound to an
/// action, in bound order, for a button prompt to show.
#[test]
fn an_actions_buttons_are_read_back_in_bound_order() {
    let mut map: ActionMap<Act> = ActionMap::new();
    map.bind_button(Act::Jump, Button::Key(Key::Space));
    map.bind_button(Act::Pause, Button::Key(Key::Escape));
    map.bind_button(Act::Jump, Button::Pad(PadSlot::Any, PadButton::South));
    map.bind_button(Act::Jump, Button::Key(Key::KeyW));
    assert_eq!(
        map.buttons_of(Act::Jump),
        [
            Button::Key(Key::Space),
            Button::Pad(PadSlot::Any, PadButton::South),
            Button::Key(Key::KeyW),
        ]
    );
    assert_eq!(map.buttons_of(Act::Mute), []);
}
