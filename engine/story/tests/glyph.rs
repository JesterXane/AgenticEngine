//! Track L step 2, glyphs (`DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs"): a button's glyph
//! named by device and button; of an action's bindings, the first bound on the device; the game's
//! picture where it has one, else the engine's paper cap.

use engine_platform::input::{ActionMap, Button, Device, Key, MouseButton, PadButton, PadSlot};
use engine_story::glyph::{button_for, fallback, glyph_name};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Jump,
    Dash,
}

fn key(k: Key) -> Button {
    Button::Key(k)
}

fn pad(b: PadButton) -> Button {
    Button::Pad(PadSlot::Any, b)
}

#[test]
fn a_glyph_is_named_by_device_and_button() {
    assert_eq!(glyph_name(key(Key::Space)).unwrap(), "glyph/keyboard/space");
    assert_eq!(glyph_name(key(Key::KeyA)).unwrap(), "glyph/keyboard/key-a");
    assert_eq!(
        glyph_name(key(Key::ArrowLeft)).unwrap(),
        "glyph/keyboard/arrow-left"
    );
    assert_eq!(
        glyph_name(key(Key::Digit1)).unwrap(),
        "glyph/keyboard/digit1"
    );
    assert_eq!(
        glyph_name(pad(PadButton::South)).unwrap(),
        "glyph/pad/south"
    );
    assert_eq!(
        glyph_name(pad(PadButton::LeftShoulder)).unwrap(),
        "glyph/pad/left-shoulder"
    );
    assert_eq!(
        glyph_name(pad(PadButton::DPadUp)).unwrap(),
        "glyph/pad/d-pad-up"
    );
    assert_eq!(glyph_name(Button::Mouse(MouseButton::Left)), None);
    // Every key's and pad button's name is a valid asset name.
    for k in Key::ALL {
        engine_assets::Name::new(&glyph_name(key(*k)).unwrap()).unwrap();
    }
}

#[test]
fn of_several_bindings_the_first_bound_on_the_device_shows() {
    let mut map: ActionMap<Act> = ActionMap::new();
    map.bind_button(Act::Jump, key(Key::Space));
    map.bind_button(Act::Jump, pad(PadButton::South));
    map.bind_button(Act::Jump, key(Key::KeyW));
    map.bind_button(Act::Jump, pad(PadButton::North));
    map.bind_button(Act::Dash, key(Key::ShiftLeft));
    assert_eq!(
        button_for(&map, Act::Jump, Device::Keyboard),
        Some(key(Key::Space))
    );
    assert_eq!(
        button_for(&map, Act::Jump, Device::Gamepad),
        Some(pad(PadButton::South))
    );
    assert_eq!(button_for(&map, Act::Dash, Device::Gamepad), None);
}

#[test]
fn the_fallback_is_a_paper_cap_sized_to_its_label() {
    let (a, a_size) = fallback(key(Key::KeyA), 56.0).unwrap();
    let (_, space_size) = fallback(key(Key::Space), 56.0).unwrap();
    assert_eq!(a_size, (56.0, 56.0), "a one-letter key is square");
    assert!(
        space_size.0 > a_size.0,
        "SPACE's cap is wider: {space_size:?}"
    );
    assert_eq!(space_size.1, 56.0);
    // The cap, its edge and its letters.
    assert_eq!(a.parts.len(), 3);
    // An arrow key: the cap, its edge and the arrow.
    let (arrow, arrow_size) = fallback(key(Key::ArrowUp), 56.0).unwrap();
    assert_eq!((arrow.parts.len(), arrow_size), (3, (56.0, 56.0)));
    // A face button: four circles in a diamond, its own filled; each position draws differently.
    let (south, south_size) = fallback(pad(PadButton::South), 56.0).unwrap();
    let (east, _) = fallback(pad(PadButton::East), 56.0).unwrap();
    // On a paper cap, so it reads on a dark board and on a cream card alike: the cap, its edge,
    // then each circle's fill and ring.
    assert_eq!(south.parts.len(), 2 + 8);
    assert_eq!(
        south.parts[..2],
        a.parts[..2],
        "the same cap as a one-letter key"
    );
    assert_eq!(south_size, (56.0, 56.0));
    assert_ne!(south, east);
    // The d-pad: a cross with its arm filled.
    let (up, _) = fallback(pad(PadButton::DPadUp), 56.0).unwrap();
    let (down, _) = fallback(pad(PadButton::DPadDown), 56.0).unwrap();
    assert_eq!(up.parts.len(), 2 + 3, "the cross on a cap too");
    assert_ne!(up, down);
    // Shoulders and the rest: a labelled cap.
    assert!(fallback(pad(PadButton::LeftShoulder), 56.0).is_some());
    assert!(fallback(pad(PadButton::Start), 56.0).unwrap().1.0 > 56.0);
    // A mouse button has no glyph.
    assert!(fallback(Button::Mouse(MouseButton::Left), 56.0).is_none());
}
