//! On-screen touch controls beside the UI (track G, M2; `DECISIONS.md`, "Track G wave 2: M2,
//! M5, M6 rest, M7, M9 and M13": fingers belong first to the UI, then the controls). The
//! controls' logic is `engine_platform::input::touch`. Written before the code; not yet run.

mod common;

use common::*;
use engine_platform::input::touch::{
    Area, ButtonSpec, Claim, Place, TouchConfig, TouchControls, TouchLayout,
};
use engine_platform::input::{ActionMap, InputEvent};
use engine_ui::{Fonts, Length, ScreenSpec, Spec, Ui, UiEvent, WidgetId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FIRE: u32 = 7;

/// A screen with a label, a 100x20 button at (50, 50), a disabled button below it, and a
/// 100x40 list at (200, 50); opened and laid out.
fn hud() -> (Ui, WidgetId, WidgetId) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    ui.add(root, Spec::label("Day 3").at((0.0, 0.0), (5.0, 5.0)));
    let button = ui.add(
        root,
        Spec::button("Pause")
            .size(Length::Px(100.0), Length::Px(20.0))
            .at((0.0, 0.0), (50.0, 50.0)),
    );
    ui.add(
        root,
        Spec::button("Map")
            .size(Length::Px(100.0), Length::Px(20.0))
            .at((0.0, 0.0), (50.0, 80.0))
            .disabled(),
    );
    let list = ui.add(
        root,
        Spec::list(2.0)
            .size(Length::Px(100.0), Length::Px(40.0))
            .at((0.0, 0.0), (200.0, 50.0)),
    );
    ui.open(screen);
    ui.layout(&fonts());
    (ui, button, list)
}

#[test]
fn the_ui_takes_fingers_on_its_enabled_widgets_and_lists() {
    let (ui, button, list) = hud();
    let areas = ui.pointer_areas();
    assert_eq!(
        areas,
        [
            Area::new(50.0, 50.0, 100.0, 20.0),
            Area::new(200.0, 50.0, 100.0, 40.0),
        ],
        "the button and the list; not the label or the disabled button"
    );
    assert_eq!(ui.rect(button).x, 50.0);
    assert_eq!(ui.rect(list).x, 200.0);
}

#[test]
fn only_the_top_screen_takes_fingers_and_no_screen_takes_none() {
    let (mut ui, _, _) = hud();
    let top = ui.add_screen(ScreenSpec::default());
    let ok = ui.add(
        ui.root(top),
        Spec::button("OK")
            .size(Length::Px(40.0), Length::Px(20.0))
            .at((0.0, 0.0), (10.0, 10.0)),
    );
    ui.open(top);
    ui.layout(&fonts());
    assert_eq!(ui.pointer_areas(), [Area::new(10.0, 10.0, 40.0, 20.0)]);
    assert!(ui.is_shown(ok));
    ui.close();
    ui.close();
    assert_eq!(ui.pointer_areas(), []);
}

/// One step: events through the controls into the map, the UI stepped with the frame, then
/// the controls told where the UI is, as a game does.
fn play(
    ui: &mut Ui,
    controls: &mut TouchControls,
    map: &mut ActionMap<Action>,
    fonts: &Fonts,
    events: &[InputEvent],
) -> Vec<UiEvent> {
    for &event in events {
        controls.feed(event, map);
    }
    controls.flush_into(map);
    let frame = map.take_step();
    let ui_events = ui.step(&frame, &BINDINGS, fonts);
    controls.set_reserved(&ui.pointer_areas());
    controls.step();
    ui_events
}

#[test]
fn a_finger_on_a_ui_button_over_a_control_presses_the_ui_and_not_the_control() {
    let (mut ui, button, _) = hud();
    let fonts = fonts();
    let mut map = map();
    // Fire covers the whole top-left of the view, the UI's Pause button included.
    let mut controls = TouchControls::new(TouchConfig::new(1.0 / 60.0));
    controls.set_view(
        Area::new(0.0, 0.0, 320.0, 180.0),
        Area::new(0.0, 0.0, 320.0, 180.0),
    );
    controls.add_layout(
        "play",
        TouchLayout::new().button(ButtonSpec::new(
            FIRE,
            Place::new((0.0, 0.0), (0.0, 0.0)),
            (180.0, 120.0),
        )),
    );
    controls.set_layout("play");
    // The first step tells the controls where the UI is.
    play(&mut ui, &mut controls, &mut map, &fonts, &[]);

    let events = play(
        &mut ui,
        &mut controls,
        &mut map,
        &fonts,
        &[touch_down(1, 60.0, 55.0)],
    );
    assert_eq!(controls.claim(1), Some(Claim::Ui));
    assert_eq!(events, []);
    let events = play(
        &mut ui,
        &mut controls,
        &mut map,
        &fonts,
        &touch_up(1, 60.0, 55.0),
    );
    assert_eq!(events, [UiEvent::Activated(button)]);

    // Beside the UI's button, the same control takes the finger and the UI sees nothing.
    let events = play(
        &mut ui,
        &mut controls,
        &mut map,
        &fonts,
        &[touch_down(2, 20.0, 20.0)],
    );
    assert_eq!(controls.claim(2), Some(Claim::Button(FIRE)));
    assert_eq!(events, []);
    let events = play(
        &mut ui,
        &mut controls,
        &mut map,
        &fonts,
        &touch_up(2, 20.0, 20.0),
    );
    assert_eq!(controls.claim(2), None);
    assert_eq!(events, []);
}
