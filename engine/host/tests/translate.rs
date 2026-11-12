//! Translating winit and gilrs events into engine input events.

use engine_host::translate::{MOUSE_ID, PEN_ID, Translator, key_code, pad_axis, pad_button};
use engine_platform::input::{InputEvent, Key, MouseButton, PadAxis, PadButton, PointerKind};
use engine_platform::viewport::{Fit, Viewport, fit};
use std::str::FromStr;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;
use winit::dpi::PhysicalPosition;
use winit::event::{
    ButtonSource, ElementState, FingerId, KeyEvent, MouseButton as WinitMouseButton,
    MouseScrollDelta, PointerKind as WinitPointerKind, PointerSource, ScrollSource,
    TabletToolButton, TabletToolData, TabletToolKind, TouchPhase, WindowEvent,
};
use winit::keyboard::{
    Key as LogicalKey, KeyCode, KeyLocation, NativeKey, NativeKeyCode, PhysicalKey,
};

const LINE_PX: f64 = 40.0;

/// 1280x800 for a 960x540 game: drawn at (0, 40), 4/3 device pixels per logical pixel.
fn viewport() -> Viewport {
    fit(
        Fit::Fixed {
            width: 960.0,
            height: 540.0,
            max_scale: 4.0,
        },
        1280,
        800,
    )
}

fn translate(t: &mut Translator, event: WindowEvent) -> Option<InputEvent> {
    t.window_event(&event, &viewport(), LINE_PX)
}

fn keyboard(
    physical_key: PhysicalKey,
    state: ElementState,
    repeat: bool,
    synthetic: bool,
) -> WindowEvent {
    WindowEvent::KeyboardInput {
        device_id: None,
        event: KeyEvent {
            physical_key,
            logical_key: LogicalKey::Unidentified(NativeKey::Unidentified),
            text: None,
            location: KeyLocation::Standard,
            state,
            repeat,
            text_with_all_modifiers: None,
            key_without_modifiers: LogicalKey::Unidentified(NativeKey::Unidentified),
        },
        is_synthetic: synthetic,
    }
}

fn at(x: f64, y: f64) -> PhysicalPosition<f64> {
    PhysicalPosition::new(x, y)
}

fn finger(raw: usize) -> FingerId {
    FingerId::from_raw(raw)
}

#[test]
fn every_engine_key_has_a_winit_key_code() {
    for &key in Key::ALL {
        let code = KeyCode::from_str(key.code()).unwrap_or_else(|_| panic!("{}", key.code()));
        assert_eq!(key_code(code), Some(key));
    }
}

#[test]
fn keys_translate_by_physical_code() {
    let mut t = Translator::new();
    let a = PhysicalKey::Code(KeyCode::KeyA);
    assert_eq!(
        translate(&mut t, keyboard(a, ElementState::Pressed, false, false)),
        Some(InputEvent::KeyDown {
            key: Key::KeyA,
            repeat: false
        })
    );
    assert_eq!(
        translate(&mut t, keyboard(a, ElementState::Pressed, true, false)),
        Some(InputEvent::KeyDown {
            key: Key::KeyA,
            repeat: true
        })
    );
    assert_eq!(
        translate(&mut t, keyboard(a, ElementState::Released, false, false)),
        Some(InputEvent::KeyUp { key: Key::KeyA })
    );
    let unknown = PhysicalKey::Unidentified(NativeKeyCode::Unidentified);
    assert_eq!(
        translate(
            &mut t,
            keyboard(unknown, ElementState::Pressed, false, false)
        ),
        None
    );
}

#[test]
fn synthetic_key_events_are_ignored() {
    // winit sends synthetic presses for keys already held when a window gains focus; they
    // would count as new presses. Focus loss already releases everything.
    let mut t = Translator::new();
    let a = PhysicalKey::Code(KeyCode::KeyA);
    assert_eq!(
        translate(&mut t, keyboard(a, ElementState::Pressed, false, true)),
        None
    );
    assert_eq!(
        translate(&mut t, keyboard(a, ElementState::Released, false, true)),
        None
    );
}

#[test]
fn the_mouse_moves_and_clicks_in_logical_coordinates() {
    let mut t = Translator::new();
    assert_eq!(
        translate(
            &mut t,
            WindowEvent::PointerMoved {
                device_id: None,
                position: at(640.0, 400.0),
                primary: true,
                source: PointerSource::Mouse,
            }
        ),
        Some(InputEvent::PointerMoved {
            id: MOUSE_ID,
            kind: PointerKind::Mouse,
            x: 480.0,
            y: 270.0
        })
    );
    for (state, button) in [
        (ElementState::Pressed, WinitMouseButton::Right),
        (ElementState::Released, WinitMouseButton::Right),
    ] {
        let event = translate(
            &mut t,
            WindowEvent::PointerButton {
                device_id: None,
                state,
                position: at(0.0, 40.0),
                primary: true,
                button: ButtonSource::Mouse(button),
                is_macos_activation_click: false,
            },
        );
        let expected = match state {
            ElementState::Pressed => InputEvent::PointerDown {
                id: MOUSE_ID,
                kind: PointerKind::Mouse,
                button: MouseButton::Right,
                x: 0.0,
                y: 0.0,
            },
            ElementState::Released => InputEvent::PointerUp {
                id: MOUSE_ID,
                kind: PointerKind::Mouse,
                button: MouseButton::Right,
                x: 0.0,
                y: 0.0,
            },
        };
        assert_eq!(event, Some(expected));
    }
}

#[test]
fn every_named_mouse_button_maps_and_extra_buttons_are_dropped() {
    let mut t = Translator::new();
    let pairs = [
        (WinitMouseButton::Left, Some(MouseButton::Left)),
        (WinitMouseButton::Right, Some(MouseButton::Right)),
        (WinitMouseButton::Middle, Some(MouseButton::Middle)),
        (WinitMouseButton::Back, Some(MouseButton::Back)),
        (WinitMouseButton::Forward, Some(MouseButton::Forward)),
        (WinitMouseButton::Button6, None),
    ];
    for (winit_button, expected) in pairs {
        let event = translate(
            &mut t,
            WindowEvent::PointerButton {
                device_id: None,
                state: ElementState::Pressed,
                position: at(0.0, 0.0),
                primary: true,
                button: ButtonSource::Mouse(winit_button),
                is_macos_activation_click: false,
            },
        );
        let button = event.map(|e| match e {
            InputEvent::PointerDown { button, .. } => button,
            other => panic!("{other:?}"),
        });
        assert_eq!(button, expected, "{winit_button:?}");
    }
}

#[test]
fn the_mouse_leaving_the_window_is_gone() {
    let mut t = Translator::new();
    assert_eq!(
        translate(
            &mut t,
            WindowEvent::PointerLeft {
                device_id: None,
                position: None,
                primary: true,
                kind: WinitPointerKind::Mouse,
            }
        ),
        Some(InputEvent::PointerGone { id: MOUSE_ID })
    );
}

#[test]
fn each_touch_gets_its_own_id_until_it_leaves() {
    let mut t = Translator::new();
    let enter = |raw| WindowEvent::PointerEntered {
        device_id: None,
        position: at(640.0, 400.0),
        primary: true,
        kind: WinitPointerKind::Touch(finger(raw)),
    };
    let press = |raw, state| WindowEvent::PointerButton {
        device_id: None,
        state,
        position: at(640.0, 400.0),
        primary: true,
        button: ButtonSource::Touch {
            finger_id: finger(raw),
            force: None,
        },
        is_macos_activation_click: false,
    };
    let leave = |raw| WindowEvent::PointerLeft {
        device_id: None,
        position: None,
        primary: true,
        kind: WinitPointerKind::Touch(finger(raw)),
    };

    let Some(InputEvent::PointerMoved {
        id: first,
        kind: PointerKind::Touch,
        x,
        y,
    }) = translate(&mut t, enter(7))
    else {
        panic!("entering reports the position");
    };
    assert_eq!((x, y), (480.0, 270.0));
    assert!(first != MOUSE_ID && first != PEN_ID);
    let Some(InputEvent::PointerMoved { id: second, .. }) = translate(&mut t, enter(8)) else {
        panic!()
    };
    assert_ne!(first, second);

    assert_eq!(
        translate(&mut t, press(7, ElementState::Pressed)),
        Some(InputEvent::PointerDown {
            id: first,
            kind: PointerKind::Touch,
            button: MouseButton::Left,
            x: 480.0,
            y: 270.0
        })
    );
    let moved = translate(
        &mut t,
        WindowEvent::PointerMoved {
            device_id: None,
            position: at(0.0, 40.0),
            primary: true,
            source: PointerSource::Touch {
                finger_id: finger(7),
                force: None,
            },
        },
    );
    assert_eq!(
        moved,
        Some(InputEvent::PointerMoved {
            id: first,
            kind: PointerKind::Touch,
            x: 0.0,
            y: 0.0
        })
    );
    assert!(matches!(
        translate(&mut t, press(7, ElementState::Released)),
        Some(InputEvent::PointerUp { id, .. }) if id == first
    ));
    assert_eq!(
        translate(&mut t, leave(7)),
        Some(InputEvent::PointerGone { id: first })
    );
    assert_eq!(translate(&mut t, leave(7)), None, "already gone");

    // The system may reuse a finger id after it leaves; it is a new touch.
    let Some(InputEvent::PointerMoved { id: again, .. }) = translate(&mut t, enter(7)) else {
        panic!()
    };
    assert!(again != first && again != second);
}

#[test]
fn a_pen_is_one_pointer_with_contact_and_barrel_buttons() {
    let mut t = Translator::new();
    let pen = PointerSource::TabletTool {
        kind: TabletToolKind::Pen,
        data: TabletToolData::default(),
    };
    assert_eq!(
        translate(
            &mut t,
            WindowEvent::PointerMoved {
                device_id: None,
                position: at(640.0, 400.0),
                primary: true,
                source: pen,
            }
        ),
        Some(InputEvent::PointerMoved {
            id: PEN_ID,
            kind: PointerKind::Pen,
            x: 480.0,
            y: 270.0
        })
    );
    for (tool_button, expected) in [
        (TabletToolButton::Contact, MouseButton::Left),
        (TabletToolButton::Barrel, MouseButton::Right),
    ] {
        let event = translate(
            &mut t,
            WindowEvent::PointerButton {
                device_id: None,
                state: ElementState::Pressed,
                position: at(640.0, 400.0),
                primary: true,
                button: ButtonSource::TabletTool {
                    kind: TabletToolKind::Pen,
                    button: tool_button,
                    data: TabletToolData::default(),
                },
                is_macos_activation_click: false,
            },
        );
        assert_eq!(
            event,
            Some(InputEvent::PointerDown {
                id: PEN_ID,
                kind: PointerKind::Pen,
                button: expected,
                x: 480.0,
                y: 270.0
            })
        );
    }
}

#[test]
fn unknown_pointers_are_dropped() {
    let mut t = Translator::new();
    assert_eq!(
        translate(
            &mut t,
            WindowEvent::PointerMoved {
                device_id: None,
                position: at(0.0, 0.0),
                primary: true,
                source: PointerSource::Unknown,
            }
        ),
        None
    );
}

fn wheel(delta: MouseScrollDelta) -> WindowEvent {
    WindowEvent::MouseWheel {
        device_id: None,
        delta,
        phase: TouchPhase::Moved,
        source: ScrollSource::Wheel,
    }
}

#[test]
fn the_wheel_is_in_logical_pixels_with_the_browsers_sign() {
    let mut t = Translator::new();
    // winit: positive moves the content down, which is scrolling up.
    assert_eq!(
        translate(&mut t, wheel(MouseScrollDelta::LineDelta(0.0, 1.0))),
        Some(InputEvent::Wheel {
            dx: 0.0,
            dy: -LINE_PX
        })
    );
    // Pixel deltas scale like pointer positions (4/3 device pixels per logical one).
    assert_eq!(
        translate(&mut t, wheel(MouseScrollDelta::PixelDelta(at(8.0, -16.0)))),
        Some(InputEvent::Wheel { dx: -6.0, dy: 12.0 })
    );
}

#[test]
fn a_still_wheel_axis_is_positive_zero() {
    // -0.0 equals 0.0 but hashes differently, which would break replay hashes.
    let mut t = Translator::new();
    let Some(InputEvent::Wheel { dx, dy }) =
        translate(&mut t, wheel(MouseScrollDelta::LineDelta(0.0, -0.0)))
    else {
        panic!()
    };
    assert_eq!(dx.to_bits(), 0.0f64.to_bits());
    assert_eq!(dy.to_bits(), 0.0f64.to_bits());
}

#[test]
fn other_window_events_are_not_input() {
    let mut t = Translator::new();
    assert_eq!(translate(&mut t, WindowEvent::CloseRequested), None);
    assert_eq!(translate(&mut t, WindowEvent::Focused(false)), None);
}

#[test]
fn gamepad_buttons_map_to_standard_gamepad_positions() {
    use gilrs::Button as G;
    let pairs = [
        (G::South, PadButton::South),
        (G::East, PadButton::East),
        (G::West, PadButton::West),
        (G::North, PadButton::North),
        (G::LeftTrigger, PadButton::LeftShoulder),
        (G::RightTrigger, PadButton::RightShoulder),
        (G::LeftTrigger2, PadButton::LeftTrigger),
        (G::RightTrigger2, PadButton::RightTrigger),
        (G::Select, PadButton::Select),
        (G::Start, PadButton::Start),
        (G::LeftThumb, PadButton::LeftStick),
        (G::RightThumb, PadButton::RightStick),
        (G::DPadUp, PadButton::DPadUp),
        (G::DPadDown, PadButton::DPadDown),
        (G::DPadLeft, PadButton::DPadLeft),
        (G::DPadRight, PadButton::DPadRight),
        (G::Mode, PadButton::Home),
    ];
    for (g, expected) in pairs {
        assert_eq!(pad_button(g), Some(expected), "{g:?}");
    }
    for g in [G::C, G::Z, G::Unknown] {
        assert_eq!(pad_button(g), None, "{g:?}");
    }
}

#[test]
fn stick_axes_map_with_up_negative() {
    use gilrs::Axis as A;
    // gilrs reports stick up as positive on every platform; the engine's up is -1.
    assert_eq!(pad_axis(A::LeftStickX, 0.5), Some((PadAxis::LeftX, 0.5)));
    assert_eq!(pad_axis(A::LeftStickY, 0.5), Some((PadAxis::LeftY, -0.5)));
    assert_eq!(
        pad_axis(A::RightStickX, -1.0),
        Some((PadAxis::RightX, -1.0))
    );
    assert_eq!(pad_axis(A::RightStickY, -1.0), Some((PadAxis::RightY, 1.0)));
    let Some((_, centered)) = pad_axis(A::LeftStickY, 0.0) else {
        panic!()
    };
    assert_eq!(centered.to_bits(), 0.0f64.to_bits(), "no -0.0");
    // The d-pad arrives as buttons (gilrs's dpad filter); Z axes are not stick axes.
    for a in [A::DPadX, A::DPadY, A::LeftZ, A::RightZ, A::Unknown] {
        assert_eq!(pad_axis(a, 1.0), None, "{a:?}");
    }
}

/// A clamped web canvas (`engine_render::scale::clamp_side`) is drawn into at a fraction of the
/// page's device pixels: pointer positions are scaled down to it before the viewport.
#[test]
fn pointer_positions_follow_a_clamped_surface() {
    let mut t = Translator::new();
    t.set_surface_scale(0.5);
    assert_eq!(
        translate(
            &mut t,
            WindowEvent::PointerMoved {
                device_id: None,
                position: at(1280.0, 800.0),
                primary: true,
                source: PointerSource::Mouse,
            }
        ),
        Some(InputEvent::PointerMoved {
            id: MOUSE_ID,
            kind: PointerKind::Mouse,
            x: 480.0,
            y: 270.0
        })
    );
}

// A touch lost mid-press (track G, M2 step 7; design `docs/design/g-controls-fpview.md`,
// M2-Q10): a finger that leaves without lifting must let go of the on-screen control it held,
// or a stick would stay pushed. winit reports it as `PointerLeft`.

use engine_platform::input::touch::{
    Area, ButtonSpec, Claim, Place, TouchConfig, TouchControls, TouchLayout,
};
use engine_platform::input::{ActionMap, Button, ButtonState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Held {
    /// The on-screen button.
    Fire,
    /// A finger the controls leave to the world.
    Poke,
}

#[test]
fn a_touch_that_leaves_mid_press_lets_go_of_what_it_held() {
    const FIRE: u32 = 1;
    let mut t = Translator::new();
    // Fire is 100 points square in the middle of the 960x540 view: (430..530, 220..320).
    let mut controls = TouchControls::new(TouchConfig::new(1.0 / 60.0));
    let view = Area::new(0.0, 0.0, 960.0, 540.0);
    controls.set_view(view, view);
    controls.add_layout(
        "play",
        TouchLayout::new().button(ButtonSpec::new(
            FIRE,
            Place::new((0.5, 0.5), (0.0, 0.0)),
            (100.0, 100.0),
        )),
    );
    controls.set_layout("play");
    let mut map = ActionMap::new();
    map.bind_button(Held::Fire, Button::Virtual(FIRE));
    map.bind_button(Held::Poke, Button::Touch);

    // Device (640, 400) is logical (480, 270), on Fire; device (100, 100) is off it.
    let enter = |raw, x, y| WindowEvent::PointerEntered {
        device_id: None,
        position: at(x, y),
        primary: true,
        kind: WinitPointerKind::Touch(finger(raw)),
    };
    let press = |raw, x, y| WindowEvent::PointerButton {
        device_id: None,
        state: ElementState::Pressed,
        position: at(x, y),
        primary: true,
        button: ButtonSource::Touch {
            finger_id: finger(raw),
            force: None,
        },
        is_macos_activation_click: false,
    };
    let leave = |raw| WindowEvent::PointerLeft {
        device_id: None,
        position: None,
        primary: true,
        kind: WinitPointerKind::Touch(finger(raw)),
    };
    // What the host does with each window event: translate it, then pass it through the
    // game's controls into the map. Gives the engine's id for the finger.
    let mut host = |controls: &mut TouchControls, map: &mut ActionMap<Held>, event| {
        let event = translate(&mut t, event).expect("an input event");
        controls.feed(event, map);
        match event {
            InputEvent::PointerMoved { id, .. }
            | InputEvent::PointerDown { id, .. }
            | InputEvent::PointerGone { id } => id,
            other => panic!("{other:?}"),
        }
    };

    let on_fire = host(&mut controls, &mut map, enter(7, 640.0, 400.0));
    host(&mut controls, &mut map, press(7, 640.0, 400.0));
    let in_world = host(&mut controls, &mut map, enter(8, 100.0, 100.0));
    host(&mut controls, &mut map, press(8, 100.0, 100.0));
    let frame = map.take_step();
    controls.step();
    assert_eq!(controls.claim(on_fire), Some(Claim::Button(FIRE)));
    assert_eq!(controls.claim(in_world), Some(Claim::World));
    assert!(frame.held(Held::Fire) && frame.held(Held::Poke));
    assert!(
        frame.pointer(on_fire).is_none(),
        "a claimed finger is no pointer"
    );
    assert!(frame.pointer(in_world).is_some());

    // Both touches are cancelled: no release, they just leave.
    assert_eq!(host(&mut controls, &mut map, leave(7)), on_fire);
    assert_eq!(host(&mut controls, &mut map, leave(8)), in_world);
    let frame = map.take_step();
    controls.step();
    let released = ButtonState {
        held: false,
        presses: 0,
        releases: 1,
    };
    assert_eq!(frame.button(Held::Fire), released);
    assert_eq!(frame.button(Held::Poke), released);
    assert!(frame.pointers().is_empty(), "nothing is left behind");
    assert_eq!(controls.claim(on_fire), None);
    assert_eq!(controls.claim(in_world), None);

    // The system reuses the finger's id for the next touch, which presses Fire afresh.
    let again = host(&mut controls, &mut map, enter(7, 640.0, 400.0));
    assert_ne!(again, on_fire);
    host(&mut controls, &mut map, press(7, 640.0, 400.0));
    let frame = map.take_step();
    assert_eq!(frame.presses(Held::Fire), 1);
    assert!(frame.held(Held::Fire));
}
