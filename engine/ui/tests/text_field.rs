//! The text field (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"): focus, a
//! caret, the editing keys, a max length and a game-supplied character filter, fed by the
//! frame's typed text (`InputFrame::text`) the host gives while the game wants text.

mod common;

use common::*;
use engine_core::state_hash::state_hash;
use engine_platform::input::{Composition, InputEvent, Key, TextArea, TextEdit};
use engine_platform::viewport::Insets;
use engine_render::backend::RenderBackend;
use engine_render::scene::{Frame, Scene, Visual};
use engine_testkit::render::RecordingBackend;
use engine_ui::{
    InputMode, Length, ScreenSpec, Spec, TextEnd, TextFieldLook, Ui, UiEvent, WidgetId,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn look() -> TextFieldLook {
    TextFieldLook {
        text: text(12.0),
        caret: sprite(2, 3),
        caret_width: 1.0,
        underline: sprite(3, 3),
        underline_height: 1.0,
    }
}

/// A 16-character field 120x20 at (10, 10) above a button at (10, 50), on an open screen.
fn field_screen(spec: Spec) -> (Ui, WidgetId, WidgetId) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let field = ui.add(
        root,
        spec.at((0.0, 0.0), (10.0, 10.0))
            .size(Length::Px(120.0), Length::Px(20.0))
            .padding(Insets::all(2.0)),
    );
    let button = ui.add(
        root,
        Spec::button("Done")
            .at((0.0, 0.0), (10.0, 50.0))
            .size(Length::Px(60.0), Length::Px(20.0)),
    );
    ui.open(screen);
    (ui, field, button)
}

fn name_field() -> Spec {
    Spec::text_field(look(), 16)
}

fn typed(text: &str) -> Vec<InputEvent> {
    text.chars().map(|ch| InputEvent::Text { ch }).collect()
}

fn edit(edit: TextEdit) -> InputEvent {
    InputEvent::Edit { edit }
}

/// A field already being edited (clicked), with a map to keep feeding.
fn editing(
    spec: Spec,
) -> (
    Ui,
    WidgetId,
    WidgetId,
    engine_platform::input::ActionMap<Action>,
) {
    let (mut ui, field, button) = field_screen(spec);
    let mut map = map();
    let fonts = fonts();
    step(&mut ui, &mut map, &fonts, &[mouse_down(20.0, 20.0)]);
    let events = step(&mut ui, &mut map, &fonts, &[mouse_up(20.0, 20.0)]);
    assert!(events.contains(&UiEvent::TextStarted(field)), "{events:?}");
    (ui, field, button, map)
}

fn feed(
    ui: &mut Ui,
    map: &mut engine_platform::input::ActionMap<Action>,
    events: &[InputEvent],
) -> Vec<UiEvent> {
    step(ui, map, &fonts(), events)
}

#[test]
fn a_field_is_focusable_and_starts_with_its_text() {
    let (ui, field, _) = field_screen(name_field().text("Ann"));
    assert_eq!(ui.focused(), Some(field), "first in tree order");
    assert_eq!(ui.field_text(field), Some("Ann"));
    assert_eq!(ui.editing(), None);
    assert_eq!(
        ui.text_input(),
        None,
        "no text is wanted until it is edited"
    );
}

#[test]
fn a_click_on_the_field_starts_editing_with_the_caret_at_the_end() {
    let (ui, field, _, _) = editing(name_field().text("Ann"));
    assert_eq!(ui.editing(), Some(field));
    assert_eq!(ui.caret(), Some(3));
    assert_eq!(
        ui.text_input(),
        Some(TextArea {
            x: 10.0,
            y: 10.0,
            width: 120.0,
            height: 20.0,
        }),
        "the game passes this to the host (`Game::text_input`)"
    );
}

#[test]
fn a_tap_starts_editing_too() {
    let (mut ui, field, _) = field_screen(name_field());
    let mut map = map();
    feed(&mut ui, &mut map, &[touch_down(5, 20.0, 20.0)]);
    let events = feed(&mut ui, &mut map, &touch_up(5, 20.0, 20.0));
    assert!(events.contains(&UiEvent::TextStarted(field)), "{events:?}");
    assert_eq!(ui.mode(), InputMode::Touch);
}

#[test]
fn confirm_on_a_focused_field_starts_editing() {
    let (mut ui, field, _) = field_screen(name_field());
    ui.set_mode(InputMode::Navigate);
    let mut map = map();
    assert_eq!(
        feed(&mut ui, &mut map, &tap(Key::Enter)),
        [UiEvent::TextStarted(field)]
    );
    assert_eq!(ui.editing(), Some(field));
}

#[test]
fn typed_characters_go_in_at_the_caret_and_report_one_change_a_step() {
    let (mut ui, field, _, mut map) = editing(name_field());
    assert_eq!(
        feed(&mut ui, &mut map, &typed("Wil")),
        [UiEvent::TextChanged(field)]
    );
    assert_eq!(ui.field_text(field), Some("Wil"));
    assert_eq!(ui.caret(), Some(3));
    feed(&mut ui, &mut map, &[edit(TextEdit::Home)]);
    feed(&mut ui, &mut map, &typed("é"));
    assert_eq!(ui.field_text(field), Some("éWil"));
    assert_eq!(ui.caret(), Some(1), "counted in characters, not bytes");
    assert_eq!(feed(&mut ui, &mut map, &[]), [], "no change, no event");
}

#[test]
fn the_editing_keys_move_the_caret_and_delete() {
    let (mut ui, field, _, mut map) = editing(name_field().text("abcd"));
    feed(&mut ui, &mut map, &[edit(TextEdit::Backspace)]);
    assert_eq!((ui.field_text(field), ui.caret()), (Some("abc"), Some(3)));
    feed(
        &mut ui,
        &mut map,
        &[edit(TextEdit::Left), edit(TextEdit::Left)],
    );
    assert_eq!(ui.caret(), Some(1));
    feed(&mut ui, &mut map, &[edit(TextEdit::Delete)]);
    assert_eq!((ui.field_text(field), ui.caret()), (Some("ac"), Some(1)));
    feed(&mut ui, &mut map, &[edit(TextEdit::End)]);
    assert_eq!(ui.caret(), Some(2));
    feed(&mut ui, &mut map, &[edit(TextEdit::Right)]);
    assert_eq!(ui.caret(), Some(2), "the end stops it");
    assert_eq!(
        feed(&mut ui, &mut map, &[edit(TextEdit::Delete)]),
        [],
        "nothing after the caret to delete"
    );
    feed(&mut ui, &mut map, &[edit(TextEdit::Home)]);
    assert_eq!(
        feed(
            &mut ui,
            &mut map,
            &[edit(TextEdit::Backspace), edit(TextEdit::Left)]
        ),
        [],
        "nothing before the caret"
    );
    assert_eq!(ui.caret(), Some(0));
}

#[test]
fn the_max_length_drops_what_doesnt_fit() {
    let (mut ui, field, _, mut map) = editing(Spec::text_field(look(), 4).text("ab"));
    feed(&mut ui, &mut map, &typed("cdef"));
    assert_eq!(ui.field_text(field), Some("abcd"));
    // Room again after a delete.
    feed(&mut ui, &mut map, &[edit(TextEdit::Backspace)]);
    feed(&mut ui, &mut map, &typed("xy"));
    assert_eq!(ui.field_text(field), Some("abcx"));
}

#[test]
fn the_games_filter_drops_characters_it_refuses() {
    fn letters(ch: char) -> bool {
        ch.is_ascii_alphabetic() || ch == ' ' || ch == '-' || ch == '\''
    }
    let (mut ui, field, _, mut map) = editing(name_field().filter(letters));
    feed(&mut ui, &mut map, &typed("Jo3hn_ O'Brien-é"));
    assert_eq!(ui.field_text(field), Some("John O'Brien-"));
}

#[test]
fn text_is_ignored_unless_the_field_is_being_edited() {
    let (mut ui, field, _) = field_screen(name_field());
    let mut map = map();
    assert_eq!(feed(&mut ui, &mut map, &typed("abc")), []);
    assert_eq!(ui.field_text(field), Some(""));
}

#[test]
fn confirm_ends_editing_and_keeps_the_text() {
    let (mut ui, field, _, mut map) = editing(name_field());
    feed(&mut ui, &mut map, &typed("Ann"));
    assert_eq!(
        feed(&mut ui, &mut map, &tap(Key::Enter)),
        [UiEvent::TextEnded(field, TextEnd::Confirm)],
        "the same press doesn't start it again"
    );
    assert_eq!(ui.editing(), None);
    assert_eq!(ui.text_input(), None);
    assert_eq!(ui.field_text(field), Some("Ann"));
    assert_eq!(ui.focused(), Some(field));
}

#[test]
fn back_ends_editing_without_backing_out_of_the_screen() {
    let (mut ui, field, _, mut map) = editing(name_field());
    feed(&mut ui, &mut map, &typed("Ann"));
    assert_eq!(
        feed(&mut ui, &mut map, &tap(Key::Escape)),
        [UiEvent::TextEnded(field, TextEnd::Back)]
    );
    assert_eq!(ui.field_text(field), Some("Ann"), "the text stays");
    assert_eq!(ui.editing(), None);
}

#[test]
fn moving_focus_away_ends_editing() {
    let (mut ui, field, button, mut map) = editing(name_field());
    ui.set_mode(InputMode::Navigate);
    let events = feed(&mut ui, &mut map, &tap(Key::ArrowDown));
    assert_eq!(
        events,
        [
            UiEvent::TextEnded(field, TextEnd::Away),
            UiEvent::FocusMoved(button)
        ]
    );
    assert_eq!(ui.editing(), None);
}

#[test]
fn sideways_actions_dont_move_focus_while_editing() {
    // The host gives the arrow keys as edits while text is wanted; a pad's d-pad is still an
    // action, and does nothing to the field.
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let field = ui.add(
        root,
        name_field()
            .at((0.0, 0.0), (10.0, 10.0))
            .size(Length::Px(120.0), Length::Px(20.0)),
    );
    let beside = ui.add(root, Spec::button("Beside").at((0.0, 0.0), (150.0, 10.0)));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    let mut map = map();
    feed(&mut ui, &mut map, &tap(Key::Enter));
    let pad_right = [
        InputEvent::PadButtonDown {
            pad: 0,
            button: engine_platform::input::PadButton::DPadRight,
        },
        InputEvent::PadButtonUp {
            pad: 0,
            button: engine_platform::input::PadButton::DPadRight,
        },
    ];
    assert_eq!(feed(&mut ui, &mut map, &pad_right), []);
    assert_eq!(ui.focused(), Some(field));
    assert_ne!(ui.focused(), Some(beside));
    assert_eq!(ui.editing(), Some(field));
}

#[test]
fn a_press_outside_the_field_ends_editing() {
    let (mut ui, field, button, mut map) = editing(name_field());
    let events = feed(&mut ui, &mut map, &[mouse_down(20.0, 55.0)]);
    assert_eq!(events, [UiEvent::TextEnded(field, TextEnd::Away)]);
    let events = feed(&mut ui, &mut map, &[mouse_up(20.0, 55.0)]);
    assert_eq!(
        events,
        [UiEvent::FocusMoved(button), UiEvent::Activated(button)],
        "and the press goes on to what it landed on"
    );
}

#[test]
fn a_field_that_goes_away_ends_editing() {
    let (mut ui, field, _, mut map) = editing(name_field());
    ui.set_visible(field, false);
    assert_eq!(
        feed(&mut ui, &mut map, &[]),
        [UiEvent::TextEnded(field, TextEnd::Away)]
    );
    assert_eq!(ui.editing(), None);
    let (mut ui, field, _, mut map) = editing(name_field());
    ui.remove(field);
    assert_eq!(
        feed(&mut ui, &mut map, &[]),
        [],
        "a removed field says nothing"
    );
    assert_eq!(ui.editing(), None);
}

#[test]
fn the_game_can_start_and_stop_editing() {
    let (mut ui, field, button) = field_screen(name_field().text("Ann"));
    ui.start_editing(button);
    assert_eq!(ui.editing(), None, "only a field");
    ui.start_editing(field);
    assert_eq!((ui.editing(), ui.caret()), (Some(field), Some(3)));
    ui.stop_editing();
    assert_eq!(ui.editing(), None);
}

#[test]
fn set_text_replaces_the_text_within_the_max_length() {
    let (mut ui, field, _, mut map) = editing(Spec::text_field(look(), 4).text("abc"));
    ui.set_text(field, "Wilhelmina");
    assert_eq!(ui.field_text(field), Some("Wilh"));
    assert_eq!(
        ui.caret(),
        Some(3),
        "the caret stays where it was, inside the text"
    );
    ui.set_text(field, "W");
    assert_eq!(ui.caret(), Some(1));
    feed(&mut ui, &mut map, &typed("x"));
    assert_eq!(ui.field_text(field), Some("Wx"));
}

#[test]
fn the_composition_is_shown_to_the_game_while_editing() {
    let (mut ui, _, _, mut map) = editing(name_field());
    let mut events = vec![InputEvent::ComposeClear];
    events.extend("ka".chars().map(|ch| InputEvent::ComposeChar { ch }));
    events.push(InputEvent::ComposeCaret { start: 2, end: 2 });
    feed(&mut ui, &mut map, &events);
    assert_eq!(
        ui.composition(),
        &Composition {
            text: "ka".into(),
            caret: Some((2, 2)),
        }
    );
    feed(&mut ui, &mut map, &tap(Key::Enter));
    assert_eq!(ui.composition(), &Composition::default(), "not editing");
}

#[test]
fn the_ui_hashes_the_fields_text_and_its_editing() {
    let (a, _, _, _) = editing(name_field());
    let (b, field, _, mut map) = editing(name_field());
    let mut b = b;
    assert_eq!(state_hash(&a), state_hash(&b));
    feed(&mut b, &mut map, &typed("x"));
    let typed_hash = state_hash(&b);
    assert_ne!(state_hash(&a), typed_hash);
    feed(&mut b, &mut map, &[edit(TextEdit::Left)]);
    assert_ne!(state_hash(&b), typed_hash, "the caret is state");
    b.stop_editing();
    assert_eq!(b.field_text(field), Some("x"));
    let (c, _, _) = field_screen(name_field());
    assert_ne!(state_hash(&b), state_hash(&c), "the text is state");
}

#[test]
fn a_scripted_name_replays_the_same() {
    let run = || {
        let (mut ui, _, _, mut map) = editing(name_field());
        let mut hashes = Vec::new();
        for events in [
            typed("Wil"),
            vec![edit(TextEdit::Backspace)],
            typed("l"),
            tap(Key::Enter).to_vec(),
        ] {
            feed(&mut ui, &mut map, &events);
            hashes.push(state_hash(&ui));
        }
        hashes
    };
    assert_eq!(run(), run());
}

fn frame(scene: &Scene) -> Frame {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    backend.frames.pop().unwrap()
}

/// The caret's sprite in a frame: the one drawn from the look's caret cell.
fn caret_x(scene: &Scene) -> Option<f64> {
    let caret = sprite(2, 3).source;
    frame(scene)
        .screen
        .items
        .iter()
        .find(|item| matches!(item.visual, Visual::Sprite(s) if s.source == caret))
        .map(|item| item.transform.m[4])
}

#[test]
fn the_caret_is_drawn_only_while_editing_after_the_text_before_it() {
    let fonts = fonts();
    let (mut ui, field, _) = field_screen(name_field().text("Ann"));
    let mut scene = Scene::new();
    step(&mut ui, &mut map(), &fonts, &[]);
    let changes = ui.sync(&mut scene, &fonts);
    assert!(
        changes.set.iter().any(|(_, spec)| spec.string == "Ann"),
        "the field's text is drawn"
    );
    assert_eq!(caret_x(&scene), None, "not editing: no caret");
    ui.start_editing(field);
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    let at_end = caret_x(&scene).expect("a caret while editing");
    // After the text, inside the field's padding.
    assert!(at_end > 12.0 + 10.0 && at_end < 130.0, "{at_end}");
    let mut map = map();
    step(&mut ui, &mut map, &fonts, &[edit(TextEdit::Home)]);
    ui.sync(&mut scene, &fonts);
    let at_start = caret_x(&scene).unwrap();
    assert!(
        (at_start - 12.0).abs() < 1.0,
        "at the text's start, the content box's left: {at_start}"
    );
    ui.stop_editing();
    step(&mut ui, &mut map, &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(caret_x(&scene), None);
}

#[test]
fn the_caret_is_in_the_ui_sources() {
    let (ui, _, _) = field_screen(name_field());
    assert!(ui.sources().contains(&(ATLAS, sprite(2, 3).source)));
}

// The composition (owner's answer, 2026-11-15, "Track G, text input as built, and the web
// keyboard", 3): what the input method is composing shows inline at the caret, underlined, like
// native fields, before it is typed.

/// The underline's sprite in a frame, as (x, width).
fn underline(scene: &Scene) -> Option<(f64, f64)> {
    let source = sprite(3, 3).source;
    frame(scene)
        .screen
        .items
        .iter()
        .find(|item| matches!(item.visual, Visual::Sprite(s) if s.source == source))
        .map(|item| (item.transform.m[4], item.transform.m[0]))
}

/// The x a text's end reaches in the field's content box (which starts at 12), measured as the
/// field measures it.
fn end_of(text_before: &str) -> f64 {
    let fonts = fonts();
    let spec = engine_ui::Fonts::spec(
        &look().text,
        text_before,
        1.0,
        engine_ui::TextAlign::Left,
        None,
    );
    let m = fonts.measure(&spec);
    12.0 + m.ink_right.max(m.width)
}

fn composing(text: &str, caret: Option<(u32, u32)>) -> Vec<InputEvent> {
    let mut events = vec![InputEvent::ComposeClear];
    events.extend(text.chars().map(|ch| InputEvent::ComposeChar { ch }));
    if let Some((start, end)) = caret {
        events.push(InputEvent::ComposeCaret { start, end });
    }
    events
}

#[test]
fn the_composition_is_drawn_inline_at_the_caret_and_underlined() {
    let fonts = fonts();
    let (mut ui, field, _, mut map) = editing(name_field().text("Ann"));
    let mut scene = Scene::new();
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[edit(TextEdit::Home), edit(TextEdit::Right)],
    );
    let changes = ui.sync(&mut scene, &fonts);
    assert!(changes.set.iter().any(|(_, s)| s.string == "Ann"));
    assert_eq!(underline(&scene), None, "nothing composed: no underline");

    step(&mut ui, &mut map, &fonts, &composing("ka", Some((1, 1))));
    let changes = ui.sync(&mut scene, &fonts);
    assert!(
        changes.set.iter().any(|(_, s)| s.string == "Akann"),
        "the composition sits at the caret: {changes:?}"
    );
    assert_eq!(ui.field_text(field), Some("Ann"), "it isn't typed yet");
    let (x, width) = underline(&scene).expect("the composition is underlined");
    assert!((x - end_of("A")).abs() < 1e-6, "from its start: {x}");
    assert!(
        (x + width - end_of("Aka")).abs() < 1e-6,
        "to its end: {}",
        x + width
    );
    let caret = caret_x(&scene).expect("the caret shows inside the composition");
    assert!((caret - (end_of("Ak") - 0.5)).abs() < 1e-6, "{caret}");

    // A composition with its caret hidden hides the field's caret too (winit's `Preedit` docs).
    step(&mut ui, &mut map, &fonts, &composing("ka", None));
    ui.sync(&mut scene, &fonts);
    assert_eq!(caret_x(&scene), None);
    assert!(underline(&scene).is_some());

    // Committed, it is typed and the underline goes.
    let mut commit = vec![InputEvent::ComposeClear];
    commit.push(InputEvent::Text { ch: 'か' });
    step(&mut ui, &mut map, &fonts, &commit);
    let changes = ui.sync(&mut scene, &fonts);
    assert_eq!(ui.field_text(field), Some("Aかnn"));
    assert!(changes.set.iter().any(|(_, s)| s.string == "Aかnn"));
    assert_eq!(underline(&scene), None);
    assert!(caret_x(&scene).is_some());
}

#[test]
fn the_underline_sits_at_the_bottom_of_the_line() {
    let fonts = fonts();
    let (mut ui, _, _, mut map) = editing(name_field());
    let mut scene = Scene::new();
    step(&mut ui, &mut map, &fonts, &composing("ka", Some((2, 2))));
    ui.sync(&mut scene, &fonts);
    let frame = frame(&scene);
    let source = sprite(3, 3).source;
    let caret_source = sprite(2, 3).source;
    let find = |source| {
        frame
            .screen
            .items
            .iter()
            .find(|item| matches!(item.visual, Visual::Sprite(s) if s.source == source))
            .map(|item| (item.transform.m[5], item.transform.m[3]))
            .unwrap()
    };
    let (line_y, line_h) = find(source);
    let (caret_y, caret_h) = find(caret_source);
    assert!((line_h - 1.0).abs() < 1e-9, "underline_height tall");
    assert!(
        (line_y + line_h - (caret_y + caret_h)).abs() < 1e-6,
        "its bottom on the line's bottom, where the caret ends"
    );
}

#[test]
fn a_composition_on_a_field_not_being_edited_isnt_drawn() {
    let fonts = fonts();
    let (mut ui, _, _) = field_screen(name_field().text("Ann"));
    let mut scene = Scene::new();
    step(&mut ui, &mut map(), &fonts, &composing("ka", Some((2, 2))));
    let changes = ui.sync(&mut scene, &fonts);
    assert!(changes.set.iter().any(|(_, s)| s.string == "Ann"));
    assert_eq!(underline(&scene), None);
}

#[test]
fn the_underline_is_in_the_ui_sources() {
    let (ui, _, _) = field_screen(name_field());
    assert!(ui.sources().contains(&(ATLAS, sprite(3, 3).source)));
}

// The fields' areas ahead of time (owner's answer, 2026-11-15, "Track G, text input as built,
// and the web keyboard", 2): the game gives them to the host every frame, so the web's canvas
// can focus its hidden input inside the tap itself, which iPhones need to open the keyboard.

#[test]
fn the_fields_a_tap_could_start_are_listed_ahead_of_time() {
    let mut ui = ui();
    assert!(ui.text_field_areas().is_empty(), "no screen");
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let place = |spec: Spec, y: f64| {
        spec.at((0.0, 0.0), (10.0, y))
            .size(Length::Px(100.0), Length::Px(20.0))
    };
    let first = ui.add(root, place(name_field(), 10.0));
    ui.add(root, place(Spec::button("Not a field"), 40.0));
    let hidden = ui.add(root, place(name_field().hidden(), 70.0));
    ui.add(root, place(name_field().disabled(), 100.0));
    let second = ui.add(root, place(name_field(), 130.0));
    ui.open(screen);
    step(&mut ui, &mut map(), &fonts(), &[]);
    let area = |y: f64| TextArea {
        x: 10.0,
        y,
        width: 100.0,
        height: 20.0,
    };
    assert_eq!(ui.text_field_areas(), [area(10.0), area(130.0)]);
    let _ = (first, hidden, second);

    // Under another screen they can't be tapped.
    let over = ui.add_screen(ScreenSpec::default());
    ui.open(over);
    step(&mut ui, &mut map(), &fonts(), &[]);
    assert!(ui.text_field_areas().is_empty());
}
