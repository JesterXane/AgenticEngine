//! The widgets' logic (track G, M1 step 5): button, toggle, slider, choice, scroll list with
//! the immediate-style list builder, and the modal confirm.

mod common;

use common::*;
use engine_platform::input::Key;
use engine_platform::viewport::Insets;
use engine_ui::modal::{ConfirmLook, confirm};
use engine_ui::{InputMode, Length, Rect, ScreenSpec, Spec, UiEvent};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn navigating(spec: Spec) -> (engine_ui::Ui, engine_ui::WidgetId) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let id = ui.add(ui.root(screen), spec);
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    (ui, id)
}

fn press(ui: &mut engine_ui::Ui, key: Key) -> Vec<UiEvent> {
    step(ui, &mut map(), &fonts(), &tap(key))
}

#[test]
fn confirm_activates_a_button() {
    let (mut ui, button) = navigating(Spec::button("Play"));
    assert_eq!(press(&mut ui, Key::Enter), [UiEvent::Activated(button)]);
}

#[test]
fn a_toggle_flips_on_confirm_and_on_click() {
    let (mut ui, toggle) = navigating(Spec::toggle("Subtitles", false));
    assert_eq!(press(&mut ui, Key::Enter), [UiEvent::Toggled(toggle, true)]);
    assert_eq!(ui.toggle_on(toggle), Some(true));
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(2.0, 2.0)]);
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_up(2.0, 2.0)]),
        [UiEvent::Toggled(toggle, false)]
    );
}

#[test]
fn a_slider_moves_a_step_with_left_and_right_and_stops_at_its_ends() {
    let (mut ui, slider) = navigating(Spec::slider(0.8, 0.0, 1.0, 0.25));
    // 0.8 isn't on a step: the first move snaps to the step it lands near.
    assert_eq!(
        press(&mut ui, Key::ArrowRight),
        [UiEvent::SliderChanged(slider, 1.0)]
    );
    assert_eq!(press(&mut ui, Key::ArrowRight), [], "at the end");
    assert_eq!(
        press(&mut ui, Key::ArrowLeft),
        [UiEvent::SliderChanged(slider, 0.75)]
    );
    assert_eq!(
        ui.focused(),
        Some(slider),
        "left and right don't move focus off it"
    );
}

#[test]
fn a_choice_steps_through_its_options_with_keys_and_by_clicking_a_side() {
    let (mut ui, choice) = navigating(Spec::choice(&["Low", "Medium", "High"], 1));
    assert_eq!(
        press(&mut ui, Key::ArrowRight),
        [UiEvent::ChoiceChanged(choice, 2)]
    );
    assert_eq!(press(&mut ui, Key::ArrowRight), [], "no wrap");
    assert_eq!(press(&mut ui, Key::Enter), [], "confirm doesn't change it");
    let rect = ui.rect(choice);
    let left = (rect.x + 2.0, rect.y + rect.height / 2.0);
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(left.0, left.1)]);
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &[mouse_up(left.0, left.1)]),
        [UiEvent::ChoiceChanged(choice, 1)]
    );
    assert_eq!(ui.choice_index(choice), Some(1));
}

#[test]
fn a_choice_is_as_wide_as_its_widest_option() {
    let fonts = fonts();
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let short = ui.add(ui.root(screen), Spec::choice(&["A", "Much longer"], 0));
    let long = ui.add(
        ui.root(screen),
        Spec::choice(&["A", "Much longer"], 1).at((0.0, 1.0), (0.0, 0.0)),
    );
    ui.layout(&fonts);
    assert_eq!(
        ui.rect(short).width,
        ui.rect(long).width,
        "it doesn't jump as it changes"
    );
}

#[test]
fn set_text_changes_what_a_label_or_button_says() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let label = ui.add(ui.root(screen), Spec::label("Day 1"));
    ui.set_text(label, "Day 2");
    assert!(matches!(&ui.spec(label).kind, engine_ui::Kind::Label { text, .. } if text == "Day 2"));
}

// The immediate-style list builder.

fn slot(key: u64, text: &str) -> Spec {
    Spec::button(text)
        .size(Length::Fill, Length::Px(20.0))
        .key(key)
}

#[test]
fn set_list_keeps_widgets_whose_keys_match_and_replaces_the_rest() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(0.0).size(Length::Px(100.0), Length::Px(100.0)),
    );
    ui.set_list(
        list,
        vec![slot(1, "Slot 1"), slot(2, "Slot 2"), slot(3, "Slot 3")],
    );
    let first = ui.children(list).to_vec();
    ui.open(screen);
    ui.focus(first[1]);
    ui.set_list(
        list,
        vec![
            slot(3, "Slot 3"),
            slot(2, "Slot 2, Day 4"),
            slot(4, "Slot 4"),
        ],
    );
    let second = ui.children(list).to_vec();
    assert_eq!(second[0], first[2], "slot 3 kept its widget");
    assert_eq!(second[1], first[1], "slot 2 too, with its new text");
    assert!(!ui.contains(first[0]), "slot 1 was removed");
    assert!(!first.contains(&second[2]), "slot 4 is new");
    assert_eq!(ui.focused(), Some(first[1]), "focus stayed with slot 2");
    assert!(
        matches!(&ui.spec(second[1]).kind, engine_ui::Kind::Button { text } if text == "Slot 2, Day 4")
    );
}

#[test]
fn when_the_focused_item_goes_focus_moves_to_the_item_now_in_its_place() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(0.0).size(Length::Px(100.0), Length::Px(100.0)),
    );
    ui.set_list(list, vec![slot(1, "a"), slot(2, "b"), slot(3, "c")]);
    ui.open(screen);
    let items = ui.children(list).to_vec();
    ui.focus(items[2]);
    ui.set_list(list, vec![slot(1, "a"), slot(2, "b")]);
    assert_eq!(ui.focused(), Some(items[1]), "the last, now");
}

#[test]
fn moving_focus_down_a_list_scrolls_it_to_show_the_focused_item() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(0.0).size(Length::Px(100.0), Length::Px(40.0)),
    );
    ui.set_list(list, (0..5).map(|i| slot(i, "slot")).collect());
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    let items = ui.children(list).to_vec();
    for _ in 0..3 {
        press(&mut ui, Key::ArrowDown);
    }
    assert_eq!(ui.focused(), Some(items[3]));
    assert_eq!(ui.list_scroll(list), Some(40.0));
    assert!(ui.is_shown(items[3]) && ui.is_shown(items[2]) && !ui.is_shown(items[1]));
    press(&mut ui, Key::ArrowUp);
    press(&mut ui, Key::ArrowUp);
    assert_eq!(
        ui.list_scroll(list),
        Some(20.0),
        "scrolled back up to item 1"
    );
}

// The modal confirm.

fn confirm_look() -> ConfirmLook {
    ConfirmLook {
        backdrop: dim(),
        panel: panel_look(),
        padding: Insets::all(8.0),
        width: 200.0,
        spacing: 6.0,
    }
}

#[test]
fn a_confirm_is_centred_focuses_no_and_reports_its_choice() {
    let fonts = fonts();
    let mut ui = ui();
    let menu = ui.add_screen(ScreenSpec::default());
    let delete = ui.add(ui.root(menu), Spec::button("Delete"));
    ui.open(menu);
    let c = confirm(
        &mut ui,
        &confirm_look(),
        "Delete this save?",
        "Delete",
        "Keep",
    );
    ui.open(c.screen);
    ui.set_mode(InputMode::Navigate);
    assert_eq!(ui.focused(), Some(c.no));
    ui.layout(&fonts);
    let panel = ui.rect(ui.children(ui.root(c.screen))[0]);
    assert_eq!(panel.width, 200.0);
    assert!((panel.center().0 - 160.0).abs() < 1e-9 && (panel.center().1 - 90.0).abs() < 1e-9);
    assert_eq!(press(&mut ui, Key::ArrowLeft), [UiEvent::FocusMoved(c.yes)]);
    assert_eq!(press(&mut ui, Key::Enter), [UiEvent::Activated(c.yes)]);
    assert_eq!(press(&mut ui, Key::Escape), [UiEvent::Back(c.screen)]);
    assert_eq!(ui.close(), Some(c.screen));
    assert_eq!(ui.focused(), Some(delete), "back to the menu's focus");
    assert!(ui.overflows(&fonts).is_empty());
    let _ = Rect::default();
}
