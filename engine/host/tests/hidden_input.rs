//! The web's hidden input, its logic without a page (track G; `DECISIONS.md`, 2026-11-15,
//! "Track G, text input as built, and the web keyboard"): a transparent input over the field
//! being edited, focused by the canvas's own tap handler when a tap lands on a field, whose
//! key, `beforeinput` and composition events become the engine's text input.

use engine_host::hidden_input::{
    CssArea, Handled, KeyDown, TapFocus, before_input, composition_end, composition_update,
    css_area, key_down, key_up, tap_lands,
};
use engine_host::text_entry::DeviceArea;
use engine_platform::input::{InputEvent, Key, TextEdit};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn text(s: &str) -> Vec<InputEvent> {
    s.chars().map(|ch| InputEvent::Text { ch }).collect()
}

fn press(code: &'static str, key: &'static str) -> KeyDown<'static> {
    KeyDown {
        code,
        key,
        ctrl: false,
        meta: false,
        alt: false,
        composing: false,
        repeat: false,
    }
}

#[test]
fn a_field_in_window_pixels_is_placed_in_css_pixels_over_the_canvas() {
    let device = DeviceArea {
        x: 400.0,
        y: 200.0,
        width: 320.0,
        height: 40.0,
    };
    // Two device pixels per CSS pixel, the canvas 8 CSS pixels from the page's left and 16 down.
    assert_eq!(
        css_area(device, 2.0, (8.0, 16.0)),
        CssArea {
            x: 208.0,
            y: 116.0,
            width: 160.0,
            height: 20.0,
        }
    );
    // A scale factor that isn't above 0 counts as 1.
    assert_eq!(css_area(device, 0.0, (0.0, 0.0)).width, 320.0);
}

#[test]
fn a_tap_lands_on_a_field_inside_its_area() {
    let areas = [
        CssArea {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 20.0,
        },
        CssArea {
            x: 10.0,
            y: 50.0,
            width: 100.0,
            height: 20.0,
        },
    ];
    assert!(tap_lands(&areas, 10.0, 10.0), "left and top edges in");
    assert!(tap_lands(&areas, 60.0, 60.0));
    assert!(!tap_lands(&areas, 110.0, 20.0), "right edge out");
    assert!(!tap_lands(&areas, 60.0, 40.0), "between them");
    assert!(!tap_lands(&[], 60.0, 20.0));
}

#[test]
fn typed_text_comes_from_beforeinput_and_is_kept_out_of_the_input() {
    assert_eq!(
        before_input("insertText", Some("a"), false),
        Handled {
            events: text("a"),
            prevent: true
        }
    );
    assert_eq!(
        before_input("insertText", Some("é!"), false).events,
        text("é!")
    );
    assert_eq!(
        before_input("insertFromPaste", Some("Ann"), false).events,
        text("Ann")
    );
    assert_eq!(
        before_input("insertText", None, false),
        Handled {
            events: vec![],
            prevent: true
        }
    );
}

#[test]
fn a_phone_keyboards_deletes_are_edits() {
    for kind in ["deleteContentBackward", "deleteWordBackward"] {
        assert_eq!(
            before_input(kind, None, false),
            Handled {
                events: vec![InputEvent::Edit {
                    edit: TextEdit::Backspace
                }],
                prevent: true
            },
            "{kind}"
        );
    }
    for kind in ["deleteContentForward", "deleteWordForward"] {
        assert_eq!(
            before_input(kind, None, false).events,
            [InputEvent::Edit {
                edit: TextEdit::Delete
            }],
            "{kind}"
        );
    }
}

#[test]
fn composition_inputs_are_left_to_the_composition_events() {
    for kind in [
        "insertCompositionText",
        "deleteCompositionText",
        "insertFromComposition",
    ] {
        assert_eq!(
            before_input(kind, Some("ka"), false),
            Handled {
                events: vec![],
                prevent: false
            },
            "{kind}: the browser shows it in the input; the composition events carry it"
        );
    }
    assert_eq!(
        before_input("insertText", Some("か"), true),
        Handled {
            events: vec![],
            prevent: false
        },
        "an insert during a composition is the composition's"
    );
}

#[test]
fn other_inputs_change_nothing() {
    for kind in ["insertLineBreak", "insertReplacementText", "historyUndo"] {
        assert_eq!(
            before_input(kind, Some("x"), false),
            Handled {
                events: vec![],
                prevent: true
            },
            "{kind}"
        );
    }
}

#[test]
fn the_composition_is_the_inputs_value_with_its_selection() {
    assert_eq!(
        composition_update("ka", Some((2, 2))),
        [
            InputEvent::ComposeClear,
            InputEvent::ComposeChar { ch: 'k' },
            InputEvent::ComposeChar { ch: 'a' },
            InputEvent::ComposeCaret { start: 2, end: 2 },
        ]
    );
    // The selection is in UTF-16 units: 𝒜 is two, so its end is character 1.
    assert_eq!(
        composition_update("𝒜b", Some((2, 3))),
        [
            InputEvent::ComposeClear,
            InputEvent::ComposeChar { ch: '𝒜' },
            InputEvent::ComposeChar { ch: 'b' },
            InputEvent::ComposeCaret { start: 1, end: 2 },
        ]
    );
    assert_eq!(composition_update("", None), [InputEvent::ComposeClear]);
}

#[test]
fn a_composition_ends_in_typed_text() {
    let mut expected = vec![InputEvent::ComposeClear];
    expected.extend(text("かな"));
    assert_eq!(composition_end("かな"), expected);
    assert_eq!(composition_end(""), [InputEvent::ComposeClear]);
}

#[test]
fn editing_keys_are_edits_and_their_default_is_stopped() {
    let cases = [
        ("Backspace", TextEdit::Backspace),
        ("Delete", TextEdit::Delete),
        ("ArrowLeft", TextEdit::Left),
        ("ArrowRight", TextEdit::Right),
        ("Home", TextEdit::Home),
        ("End", TextEdit::End),
    ];
    for (key, edit) in cases {
        assert_eq!(
            key_down(KeyDown {
                repeat: true,
                ..press(key, key)
            }),
            Handled {
                events: vec![InputEvent::Edit { edit }],
                prevent: true
            },
            "{key}, repeats included; stopped, so no beforeinput repeats it"
        );
    }
}

#[test]
fn a_key_that_types_is_left_to_beforeinput() {
    assert_eq!(
        key_down(press("KeyA", "a")),
        Handled {
            events: vec![],
            prevent: false
        }
    );
    assert_eq!(
        key_down(KeyDown {
            alt: true,
            ctrl: true,
            ..press("KeyE", "€")
        })
        .events,
        [],
        "AltGr types"
    );
}

#[test]
fn other_keys_go_to_the_game_as_keys() {
    for (code, key, engine) in [
        ("Enter", "Enter", Key::Enter),
        ("Escape", "Escape", Key::Escape),
        ("Tab", "Tab", Key::Tab),
        ("ArrowUp", "ArrowUp", Key::ArrowUp),
        ("ArrowDown", "ArrowDown", Key::ArrowDown),
    ] {
        assert_eq!(
            key_down(press(code, key)),
            Handled {
                events: vec![InputEvent::KeyDown {
                    key: engine,
                    repeat: false
                }],
                prevent: true
            },
            "{key}"
        );
    }
    // A shortcut is a key, and keeps its default so paste still pastes.
    assert_eq!(
        key_down(KeyDown {
            ctrl: true,
            ..press("KeyV", "v")
        }),
        Handled {
            events: vec![InputEvent::KeyDown {
                key: Key::KeyV,
                repeat: false
            }],
            prevent: false
        }
    );
    assert_eq!(
        key_down(KeyDown {
            meta: true,
            ..press("KeyV", "v")
        })
        .events,
        [InputEvent::KeyDown {
            key: Key::KeyV,
            repeat: false
        }]
    );
    assert_eq!(key_up("KeyA"), [InputEvent::KeyUp { key: Key::KeyA }]);
    assert_eq!(key_up("NoSuchKey"), []);
}

#[test]
fn keys_during_a_composition_and_unidentified_keys_are_the_browsers() {
    let nothing = Handled {
        events: vec![],
        prevent: false,
    };
    assert_eq!(
        key_down(KeyDown {
            composing: true,
            ..press("Backspace", "Backspace")
        }),
        nothing
    );
    assert_eq!(key_down(press("KeyA", "Process")), nothing);
    // Android keyboards report keys as "Unidentified"; their beforeinput says what they did.
    assert_eq!(key_down(press("", "Unidentified")), nothing);
}

#[test]
fn a_tap_keeps_the_input_until_a_step_could_start_editing() {
    let mut focus = TapFocus::new();
    // Nothing tapped: an input holding focus that isn't wanted is let go.
    assert!(focus.release(false));
    assert!(!focus.release(true), "wanted: kept");
    focus.tapped();
    assert!(!focus.release(false), "the tap's step hasn't run yet");
    focus.stepped(0);
    assert!(
        !focus.release(false),
        "a frame with no step changes nothing"
    );
    focus.stepped(2);
    assert!(
        focus.release(false),
        "a step ran and the game still wants no text (a drag, not a tap)"
    );
    focus.tapped();
    focus.stepped(1);
    assert!(!focus.release(true), "the tap started editing");
    assert!(focus.release(false), "and editing ended later");
}
