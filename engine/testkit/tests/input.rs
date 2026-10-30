//! The scripted input source: one list of host events per simulation step.

use engine_platform::input::{ActionMap, Button, InputEvent, Key};
use engine_testkit::input::run_script;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DOWN: InputEvent = InputEvent::KeyDown {
    key: Key::Space,
    repeat: false,
};
const UP: InputEvent = InputEvent::KeyUp { key: Key::Space };

fn map() -> ActionMap<u8> {
    let mut map = ActionMap::new();
    map.bind_button(0, Button::Key(Key::Space));
    map
}

#[test]
fn one_frame_per_step_in_order() {
    let frames = run_script(&mut map(), &[&[DOWN], &[], &[UP], &[]]);
    let held: Vec<bool> = frames.iter().map(|f| f.held(0)).collect();
    assert_eq!(held, [true, true, false, false]);
    let presses: Vec<u32> = frames.iter().map(|f| f.presses(0)).collect();
    assert_eq!(presses, [1, 0, 0, 0]);
}

#[test]
fn an_empty_script_gives_no_frames() {
    assert!(run_script(&mut map(), &[]).is_empty());
}

#[test]
fn the_map_keeps_its_state_after_the_script() {
    let mut map = map();
    run_script(&mut map, &[&[DOWN]]);
    assert!(map.take_step().held(0));
}
