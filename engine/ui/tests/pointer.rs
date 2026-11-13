//! Pointers and touch (track G, M1 step 3): hover, press, activation on release inside, cancel
//! on drag, drag-scrolling lists, the wheel, sliders following their press; scripted host
//! events through the action map, and a replay golden.

mod common;

use common::*;
use engine_platform::input::InputEvent;
use engine_testkit::replay::{Checkpoint, assert_golden, replay};
use engine_ui::{InputMode, Length, ScreenSpec, Spec, UiEvent, WidgetId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// One button 100x20 at (50, 50), opened.
fn one_button() -> (engine_ui::Ui, WidgetId) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let button = ui.add(
        ui.root(screen),
        Spec::button("Play")
            .size(Length::Px(100.0), Length::Px(20.0))
            .at((0.0, 0.0), (50.0, 50.0)),
    );
    ui.open(screen);
    (ui, button)
}

#[test]
fn the_mouse_hovers_what_is_under_it() {
    let (mut ui, button) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_move(60.0, 55.0)]);
    assert_eq!(ui.hovered(), Some(button));
    step(&mut ui, &mut map, &fonts, &[mouse_move(10.0, 10.0)]);
    assert_eq!(ui.hovered(), None);
}

#[test]
fn a_click_activates_on_release_inside() {
    let (mut ui, button) = one_button();
    let mut map = map();
    let fonts = fonts();
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_move(60.0, 55.0)]),
        []
    );
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_down(60.0, 55.0)]),
        []
    );
    // Its screen focused it on opening, so the click doesn't move focus.
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_up(62.0, 56.0)]),
        [UiEvent::Activated(button)]
    );
}

#[test]
fn releasing_outside_does_nothing() {
    let (mut ui, _) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(60.0, 55.0)]);
    // Within the drag allowance, but off the button.
    assert_eq!(step(&mut ui, &mut map, &fonts, &[mouse_up(60.0, 49.0)]), []);
}

#[test]
fn a_press_that_drags_past_the_allowance_is_cancelled_even_if_it_comes_back() {
    let (mut ui, _) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(60.0, 55.0)]);
    step(&mut ui, &mut map, &fonts, &[mouse_move(90.0, 55.0)]);
    step(&mut ui, &mut map, &fonts, &[mouse_move(60.0, 55.0)]);
    assert_eq!(step(&mut ui, &mut map, &fonts, &[mouse_up(60.0, 55.0)]), []);
}

#[test]
fn a_tap_activates_when_the_finger_lifts_inside() {
    let (mut ui, button) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[touch_down(2, 70.0, 60.0)]);
    assert_eq!(ui.mode(), InputMode::Touch);
    assert_eq!(ui.hovered(), None, "a finger doesn't hover");
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &touch_up(2, 70.0, 60.0)),
        [UiEvent::Activated(button)]
    );
}

#[test]
fn a_finger_that_slides_away_cancels_its_tap() {
    let (mut ui, _) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[touch_down(2, 70.0, 60.0)]);
    step(&mut ui, &mut map, &fonts, &[touch_move(2, 70.0, 75.0)]);
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &touch_up(2, 70.0, 75.0)),
        []
    );
}

#[test]
fn a_press_on_nothing_and_a_second_finger_are_ignored() {
    let (mut ui, button) = one_button();
    let mut map = map();
    let fonts = fonts();
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[touch_down(2, 5.0, 5.0)]),
        []
    );
    step(&mut ui, &mut map, &fonts, &touch_up(2, 5.0, 5.0));
    step(&mut ui, &mut map, &fonts, &[touch_down(3, 70.0, 60.0)]);
    // Another finger lands while the first still presses.
    step(&mut ui, &mut map, &fonts, &[touch_down(4, 75.0, 60.0)]);
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &touch_up(4, 75.0, 60.0)),
        [],
        "only the first press counts"
    );
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &touch_up(3, 70.0, 60.0)),
        [UiEvent::Activated(button)]
    );
}

#[test]
fn disabled_buttons_neither_hover_nor_activate() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let _ = ui.add(
        ui.root(screen),
        Spec::button("Load")
            .size(Length::Px(100.0), Length::Px(20.0))
            .disabled(),
    );
    ui.open(screen);
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_move(10.0, 10.0)]);
    assert_eq!(ui.hovered(), None);
    step(&mut ui, &mut map, &fonts, &[mouse_down(10.0, 10.0)]);
    assert_eq!(step(&mut ui, &mut map, &fonts, &[mouse_up(10.0, 10.0)]), []);
}

#[test]
fn a_modal_blocks_pointers_to_the_screens_below() {
    let (mut ui, _) = one_button();
    let modal = ui.add_screen(ScreenSpec::default());
    ui.open(modal);
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(60.0, 55.0)]);
    assert_eq!(step(&mut ui, &mut map, &fonts, &[mouse_up(60.0, 55.0)]), []);
}

#[test]
fn a_slider_follows_its_press_and_drag_in_steps() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    // 100 wide with a 12-wide knob: its centre travels from x 6 to 94.
    let slider = ui.add(ui.root(screen), Spec::slider(0.5, 0.0, 1.0, 0.1));
    ui.open(screen);
    let mut map = map();
    let fonts = fonts();
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_down(6.0, 5.0)]),
        [UiEvent::SliderChanged(slider, 0.0)]
    );
    step(&mut ui, &mut map, &fonts, &[mouse_move(94.0, 5.0)]);
    assert_eq!(ui.slider_value(slider), Some(1.0));
    step(&mut ui, &mut map, &fonts, &[mouse_move(50.0, 40.0)]);
    assert_eq!(
        ui.slider_value(slider),
        Some(0.5),
        "dragging off it keeps following"
    );
    step(&mut ui, &mut map, &fonts, &[mouse_up(50.0, 40.0)]);
    step(&mut ui, &mut map, &fonts, &[mouse_move(94.0, 5.0)]);
    assert_eq!(ui.slider_value(slider), Some(0.5), "released");
}

fn long_list() -> (engine_ui::Ui, WidgetId, Vec<WidgetId>) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(0.0).size(Length::Px(100.0), Length::Px(60.0)),
    );
    let items = (0..6)
        .map(|i| {
            ui.add(
                list,
                Spec::button(&format!("Slot {i}")).size(Length::Fill, Length::Px(20.0)),
            )
        })
        .collect();
    ui.open(screen);
    (ui, list, items)
}

#[test]
fn dragging_a_finger_scrolls_a_list_instead_of_tapping() {
    let (mut ui, list, _) = long_list();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[touch_down(2, 50.0, 50.0)]);
    step(&mut ui, &mut map, &fonts, &[touch_move(2, 50.0, 40.0)]);
    step(&mut ui, &mut map, &fonts, &[touch_move(2, 50.0, 20.0)]);
    assert_eq!(
        ui.list_scroll(list),
        Some(30.0),
        "moved with the finger once past the allowance"
    );
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &touch_up(2, 50.0, 20.0)),
        []
    );
}

#[test]
fn the_wheel_scrolls_the_list_under_the_mouse() {
    let (mut ui, list, items) = long_list();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_move(50.0, 30.0)]);
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[InputEvent::Wheel { dx: 0.0, dy: 25.0 }],
    );
    assert_eq!(ui.list_scroll(list), Some(25.0));
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[InputEvent::Wheel { dx: 0.0, dy: 500.0 }],
    );
    assert_eq!(ui.list_scroll(list), Some(60.0), "clamped to its content");
    assert!(ui.is_shown(items[5]) && !ui.is_shown(items[0]));
}

/// GOLDEN: recorded on its first run, 2026-11-13, the same natively and as Wasm in Node.
const POINTER_GOLDEN: [Checkpoint; 4] = [
    (0, 0x4af3b75278f65a0c),
    (5, 0x19b8e6631a1ba3b4),
    (10, 0x5629e8498e4baf99),
    (12, 0xc7fc43c675b3cf45),
];

#[test]
fn a_scripted_pointer_session_replays_to_its_golden_hashes() {
    let (mut ui, _, _) = long_list();
    let script: Vec<Vec<InputEvent>> = vec![
        vec![mouse_move(50.0, 10.0)],
        vec![mouse_down(50.0, 10.0)],
        vec![mouse_up(50.0, 10.0)],
        vec![InputEvent::Wheel { dx: 0.0, dy: 15.0 }],
        vec![mouse_move(50.0, 45.0)],
        vec![touch_down(2, 50.0, 50.0)],
        vec![touch_move(2, 50.0, 35.0)],
        touch_up(2, 50.0, 35.0).to_vec(),
        vec![touch_down(3, 20.0, 30.0)],
        touch_up(3, 20.0, 30.0).to_vec(),
        vec![mouse_move(300.0, 170.0)],
        vec![],
    ];
    let mut map = map();
    let fonts = fonts();
    let checkpoints = replay(&mut ui, &script, 5, |ui, events| {
        step(ui, &mut map, &fonts, events);
    });
    assert_golden(&checkpoints, &POINTER_GOLDEN);
}

// Press and release events per step (Nov 9).

#[test]
fn a_tap_shorter_than_a_step_still_activates() {
    let (mut ui, button) = one_button();
    let mut map = map();
    let fonts = fonts();
    let mut tap = vec![touch_down(2, 70.0, 60.0)];
    tap.extend(touch_up(2, 70.0, 60.0));
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &tap),
        [UiEvent::Activated(button)]
    );
    assert_eq!(ui.mode(), InputMode::Touch);
}

#[test]
fn a_click_inside_one_step_activates() {
    let (mut ui, button) = one_button();
    let mut map = map();
    assert_eq!(
        step(
            &mut ui,
            &mut map,
            &fonts(),
            &[mouse_down(60.0, 55.0), mouse_up(60.0, 55.0)]
        ),
        [UiEvent::Activated(button)]
    );
}

#[test]
fn a_touch_cancelled_without_lifting_does_nothing() {
    let (mut ui, _) = one_button();
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[touch_down(2, 70.0, 60.0)]);
    assert_eq!(
        step(
            &mut ui,
            &mut map,
            &fonts,
            &[InputEvent::PointerGone { id: 2 }]
        ),
        []
    );
}
