//! On-screen touch controls beside the UI (track G, M2; `DECISIONS.md`, "Track G wave 2: M2,
//! M5, M6 rest, M7, M9 and M13": fingers belong first to the UI, then the controls). The
//! controls' logic is `engine_platform::input::touch`. Written before the code; not yet run.

mod common;

use common::*;
use engine_platform::input::touch::{
    Area, ButtonSpec, Claim, Place, Span, StickSpec, TouchConfig, TouchControls, TouchLayout,
};
use engine_platform::input::{ActionMap, InputEvent};
use engine_render::backend::RenderBackend;
use engine_render::scene::{Frame, Rect as Source, Scene, Visual};
use engine_testkit::render::{RecordingBackend, describe};
use engine_ui::touch::TouchDraw;
use engine_ui::{Fonts, Length, ScreenSpec, Spec, Ui, UiEvent, WidgetId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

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

// Drawing (M2 step 3): the controls as screen-pass sprites, through the test kit's recording
// backend and `describe`.

const LAYER: i32 = 50;
const VIEW_AREA: Area = Area::new(0.0, 0.0, 320.0, 180.0);

fn frame(scene: &Scene, alpha: f64) -> Frame {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(alpha, (320.0, 180.0)));
    backend.frames.pop().unwrap()
}

fn line(x: f64, y: f64) -> String {
    format!("screen layer {LAYER}: sprite texture 40 at ({x:.2}, {y:.2})")
}

/// [`line`] for a piece at the default resting opacity, a half (M2 step 4): a stick nobody
/// holds, or one held since the last `step`, whose fade has not moved yet. The tint is
/// premultiplied, so all four channels are a half.
fn faint(x: f64, y: f64) -> String {
    format!("{} tint (0.50, 0.50, 0.50, 0.50)", line(x, y))
}

/// The drawn sprites' source cells, in order.
fn sources(scene: &Scene) -> Vec<Source> {
    frame(scene, 1.0)
        .screen
        .items
        .iter()
        .filter_map(|item| match item.visual {
            Visual::Sprite(sprite) => Some(sprite.source),
            _ => None,
        })
        .collect()
}

/// The drawn sprites' sizes (their transforms' scales), in order.
fn sizes(scene: &Scene) -> Vec<(f64, f64)> {
    frame(scene, 1.0)
        .screen
        .items
        .iter()
        .map(|item| (item.transform.m[0], item.transform.m[3]))
        .collect()
}

/// The sample controls with their drawer and a scene, synced once at rest.
fn drawn_controls() -> (TouchControls, TouchDraw, Scene) {
    let controls = touch_controls(VIEW_AREA, VIEW_AREA);
    let mut scene = Scene::new();
    let mut draw = TouchDraw::new(touch_look(), LAYER);
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    (controls, draw, scene)
}

#[test]
fn controls_at_rest_draw_base_knob_and_buttons_on_their_layer() {
    let (_, _, scene) = drawn_controls();
    assert_eq!(
        describe(&frame(&scene, 1.0)),
        [
            faint(10.0, 130.0), // the stick's base, 40 across, at rest
            faint(20.0, 140.0), // its knob, 20 across, centred
            line(280.0, 140.0), // Fire
            line(287.5, 147.5), // Fire's icon, 15 across, centred
            line(240.0, 140.0), // Jump, which has no icon
        ]
    );
    assert_eq!(
        sizes(&scene),
        [
            (40.0, 40.0),
            (20.0, 20.0),
            (30.0, 30.0),
            (15.0, 15.0),
            (30.0, 30.0)
        ]
    );
    assert_eq!(
        sources(&scene),
        [cell(0, 0), cell(2, 2), cell(1, 0), cell(3, 2), cell(1, 0)]
    );
}

#[test]
fn a_held_stick_jumps_to_the_thumb_and_its_knob_glides_after() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    let mut map = map();
    scene.begin_step();
    controls.feed(touch_down(1, 60.0, 100.0), &mut map);
    draw.sync(&mut scene, &controls);
    // Even at the start of the frame's blend, the base is already under the thumb: it never
    // sweeps across from its resting place. No step has run, so it is still at the resting
    // opacity (its fade is `a_fading_control_is_drawn_at_its_opacity`).
    let lines = describe(&frame(&scene, 0.0));
    assert_eq!(lines[0], faint(40.0, 80.0));
    assert_eq!(lines[1], faint(50.0, 90.0));

    scene.begin_step();
    controls.feed(touch_move(1, 100.0, 100.0), &mut map);
    draw.sync(&mut scene, &controls);
    // 40 right of the base is past the radius of 20: the knob stops at it, and blends there.
    let lines = describe(&frame(&scene, 1.0));
    assert_eq!(lines[0], faint(40.0, 80.0), "the base stays");
    assert_eq!(lines[1], faint(70.0, 90.0));
    assert_eq!(describe(&frame(&scene, 0.5))[1], faint(60.0, 90.0));

    scene.begin_step();
    for event in touch_up(1, 100.0, 100.0) {
        controls.feed(event, &mut map);
    }
    draw.sync(&mut scene, &controls);
    let lines = describe(&frame(&scene, 0.0));
    assert_eq!(lines[0], faint(10.0, 130.0), "back at rest at once");
    assert_eq!(lines[1], faint(20.0, 140.0));
}

#[test]
fn a_pressed_button_draws_its_pressed_look() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    let mut map = map();
    scene.begin_step();
    controls.feed(touch_down(1, 290.0, 150.0), &mut map);
    draw.sync(&mut scene, &controls);
    assert_eq!(
        sources(&scene),
        [cell(0, 0), cell(2, 2), cell(3, 0), cell(3, 2), cell(1, 0)]
    );
    scene.begin_step();
    for event in touch_up(1, 290.0, 150.0) {
        controls.feed(event, &mut map);
    }
    draw.sync(&mut scene, &controls);
    assert_eq!(sources(&scene)[2], cell(1, 0));
}

#[test]
fn drawing_follows_the_safe_rectangle_and_the_scale() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    // A notch on the left and a home bar below, and the player's UI scale of 1.5.
    controls.set_view(VIEW_AREA, Area::new(20.0, 0.0, 300.0, 170.0));
    controls.set_scale(1.5);
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    let lines = describe(&frame(&scene, 1.0));
    // The base: 60 across, 15 in from the safe corner at (20, 170).
    assert_eq!(lines[0], faint(35.0, 95.0));
    // Fire: 45 across, 15 in from (320, 170).
    assert_eq!(lines[2], line(260.0, 110.0));
    assert_eq!(sizes(&scene)[0], (60.0, 60.0));
    assert_eq!(sizes(&scene)[2], (45.0, 45.0));
}

#[test]
fn no_layout_draws_nothing_and_a_switch_draws_the_new_layouts_controls() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    assert_eq!(scene.len(), 5);
    controls.add_layout(
        "bare",
        TouchLayout::new()
            .stick(StickSpec::fixed(MOVE, Place::new((0.5, 0.5), (0.0, 0.0)), 20.0).occasional()),
    );
    controls.set_layout("bare");
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(scene.len(), 2);
    // The new stick is where its own layout puts it from the first frame.
    assert_eq!(describe(&frame(&scene, 0.0))[0], faint(140.0, 70.0));
    controls.clear_layout();
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(scene.len(), 0);
    controls.set_layout("play");
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(scene.len(), 5);
}

#[test]
fn two_layouts_with_as_many_pieces_dont_blend_into_each_other() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    // Five pieces too, but other controls in other places.
    controls.add_layout(
        "other",
        TouchLayout::new()
            .button(
                ButtonSpec::new(FIRE, Place::new((0.0, 0.0), (0.0, 0.0)), (30.0, 30.0))
                    .occasional(),
            )
            .button(
                ButtonSpec::new(JUMP, Place::new((0.0, 0.0), (40.0, 0.0)), (30.0, 30.0))
                    .occasional(),
            )
            .stick(
                StickSpec::floating(MOVE, Span::FULL, Place::new((1.0, 0.0), (0.0, 0.0)), 20.0)
                    .occasional(),
            ),
    );
    controls.set_layout("other");
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(
        describe(&frame(&scene, 0.0)),
        [
            line(0.0, 0.0),
            line(7.5, 7.5),
            line(40.0, 0.0),
            faint(280.0, 0.0), // the stick, at rest
            faint(290.0, 10.0),
        ],
        "in place at once, not gliding from where the old layout's pieces were"
    );
}

// Fading and hiding (M2 step 4): opacity is the sprites' tint.

/// The drawn sprites' tint alphas, in order.
fn alphas(scene: &Scene) -> Vec<f32> {
    frame(scene, 1.0)
        .screen
        .items
        .iter()
        .filter_map(|item| match item.visual {
            Visual::Sprite(sprite) => Some(sprite.tint.a),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stick_at_rest_is_fainter_and_hidden_controls_arent_drawn() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    // The default resting opacity is a half; buttons start at full.
    assert_eq!(alphas(&scene), [0.5, 0.5, 1.0, 1.0, 1.0]);
    // The keyboard is used: once the fade is over, nothing is drawn.
    let mut map = map();
    let key = InputEvent::KeyDown {
        key: engine_platform::input::Key::Escape,
        repeat: false,
    };
    controls.feed(key, &mut map);
    for _ in 0..60 {
        controls.step();
    }
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(describe(&frame(&scene, 1.0)), Vec::<String>::new());
    assert_eq!(scene.len(), 5, "the nodes wait, hidden");
    // A touch on Fire brings them back.
    controls.feed(touch_down(1, 290.0, 150.0), &mut map);
    for _ in 0..60 {
        controls.step();
    }
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(
        describe(&frame(&scene, 0.0)).len(),
        5,
        "in place from the first frame"
    );
    assert_eq!(alphas(&scene), [0.5, 0.5, 1.0, 1.0, 1.0]);
}

#[test]
fn a_fading_control_is_drawn_at_its_opacity() {
    let (mut controls, mut draw, mut scene) = drawn_controls();
    let mut map = map();
    // The stick is held: after one step of the default 15-step fade it is a little brighter,
    // and in the end it is at full.
    controls.feed(touch_down(1, 60.0, 100.0), &mut map);
    controls.step();
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    let after_one = alphas(&scene)[0];
    assert!(after_one > 0.5 && after_one < 0.6, "{after_one}");
    for _ in 0..60 {
        controls.step();
    }
    scene.begin_step();
    draw.sync(&mut scene, &controls);
    assert_eq!(alphas(&scene), [1.0, 1.0, 1.0, 1.0, 1.0]);
}

// The edit screen (M2 step 6; design M2-Q7): the player drags controls, resizes the selected
// one, sets the opacity, mirrors and resets.

use engine_platform::input::touch::{ControlKind, TouchPrefs};
use engine_ui::touch::{Edited, TouchEditor};

const BIG: Area = Area::new(0.0, 0.0, 640.0, 360.0);

/// The sample controls over a 640x360 view (the stick's box at (10, 310), Fire at (600, 320)
/// and Jump at (560, 320), 30 square), with the edit screen open over them.
fn editing() -> (Ui, TouchControls, TouchEditor, ActionMap<Action>, Fonts) {
    let mut ui = ui();
    let area = engine_ui::Rect::new(0.0, 0.0, 640.0, 360.0);
    ui.set_area(area, area);
    let mut controls = touch_controls(BIG, BIG);
    let mut editor = TouchEditor::new(&mut ui, &edit_look(), &EDIT_TEXT);
    editor.open(&mut ui, &mut controls);
    (ui, controls, editor, map(), fonts())
}

/// One step with the edit screen open: the events through the controls into the map, the UI
/// stepped with the frame, then the editor with the UI's events and the frame.
fn edit(
    ui: &mut Ui,
    controls: &mut TouchControls,
    editor: &mut TouchEditor,
    map: &mut ActionMap<Action>,
    fonts: &Fonts,
    events: &[InputEvent],
) -> Edited {
    for &event in events {
        controls.feed(event, map);
    }
    controls.flush_into(map);
    let frame = map.take_step();
    let ui_events = ui.step(&frame, &BINDINGS, fonts);
    controls.set_reserved(&ui.pointer_areas());
    controls.step();
    editor.step(ui, &ui_events, &frame, controls)
}

/// An editor step with only these UI events (as if the player had used the screen's widgets).
fn widget(
    ui: &mut Ui,
    controls: &mut TouchControls,
    editor: &mut TouchEditor,
    events: &[UiEvent],
) -> Edited {
    let frame = map().take_step();
    editor.step(ui, events, &frame, controls)
}

#[test]
fn opening_the_edit_screen_puts_the_controls_in_editing() {
    let (mut ui, mut controls, mut editor, mut map, fonts) = editing();
    assert!(controls.editing());
    assert_eq!(ui.top(), Some(editor.screen));
    let edited = edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    assert_eq!(
        edited,
        Edited {
            changed: false,
            done: false
        }
    );
    assert_eq!(editor.selected(), None);
    assert!(!ui.is_shown(editor.highlight));
    assert!(!ui.spec(editor.size).enabled, "nothing to resize yet");
    assert_eq!(ui.slider_value(editor.opacity), Some(1.0));
    assert_eq!(ui.toggle_on(editor.mirror), Some(false));
}

#[test]
fn dragging_a_control_selects_and_moves_it() {
    let (mut ui, mut controls, mut editor, mut map, fonts) = editing();
    edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    // A finger lands on Fire, 10 in from its corner.
    let events = [touch_down(1, 610.0, 330.0)];
    let edited = edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(editor.selected(), Some(1));
    assert!(!edited.changed, "selected, not yet moved");
    assert!(ui.spec(editor.size).enabled);
    let events = [touch_move(1, 580.0, 300.0)];
    let edited = edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert!(edited.changed);
    assert_eq!(controls.area(1), Some(Area::new(570.0, 290.0, 30.0, 30.0)));
    assert_eq!(
        controls.prefs().offset(ControlKind::Button, FIRE),
        (-30.0, -30.0)
    );
    // The highlight sits on it.
    edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    assert!(ui.is_shown(editor.highlight));
    assert!(rect_close(
        ui.rect(editor.highlight),
        engine_ui::Rect::new(570.0, 290.0, 30.0, 30.0)
    ));
    // Lifting leaves it there, still selected.
    let events = touch_up(1, 580.0, 300.0);
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(controls.area(1), Some(Area::new(570.0, 290.0, 30.0, 30.0)));
    assert_eq!(editor.selected(), Some(1));
    // The mouse drags too: the stick's box, within one step.
    let events = [mouse_down(30.0, 330.0), mouse_up(130.0, 330.0)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(editor.selected(), Some(0));
    assert_eq!(controls.area(0), Some(Area::new(110.0, 310.0, 40.0, 40.0)));
}

#[test]
fn a_drag_past_the_views_edge_stops_there_and_comes_back_with_the_finger() {
    let (mut ui, mut controls, mut editor, mut map, fonts) = editing();
    edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    let events = [touch_down(1, 610.0, 330.0)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    let events = [touch_move(1, 900.0, 500.0)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(controls.area(1), Some(Area::new(610.0, 330.0, 30.0, 30.0)));
    let events = [touch_move(1, 610.0, 330.0)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(
        controls.area(1),
        Some(Area::new(600.0, 320.0, 30.0, 30.0)),
        "under the finger where it was grabbed, not dragged short"
    );
}

#[test]
fn a_press_on_the_edit_panel_doesnt_grab_a_control_under_it() {
    let (mut ui, mut controls, mut editor, mut map, fonts) = editing();
    edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    let panel = ui.rect(editor.panel);
    let (x, y) = (panel.x + 2.0, panel.y + 2.0);
    // Fire is moved under the panel's corner.
    let fire = controls.area(1).unwrap();
    controls.move_control(1, x - fire.x - 10.0, y - fire.y - 10.0);
    assert_eq!(controls.control_at((x, y)), Some(1));
    let events = [touch_down(1, x, y)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    assert_eq!(editor.selected(), None);
}

#[test]
fn the_screens_widgets_resize_fade_mirror_and_reset() {
    let (mut ui, mut controls, mut editor, mut map, fonts) = editing();
    edit(&mut ui, &mut controls, &mut editor, &mut map, &fonts, &[]);
    let events = [touch_down(1, 610.0, 330.0), touch_move(1, 610.0, 330.0)];
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );
    let events = touch_up(1, 610.0, 330.0);
    edit(
        &mut ui,
        &mut controls,
        &mut editor,
        &mut map,
        &fonts,
        &events,
    );

    // The size slider resizes the selected control, and shows the size it ended at.
    let size = UiEvent::SliderChanged(editor.size, 1.5);
    assert!(widget(&mut ui, &mut controls, &mut editor, &[size]).changed);
    assert_eq!(controls.area(1), Some(Area::new(585.0, 305.0, 45.0, 45.0)));
    assert_eq!(ui.slider_value(editor.size), Some(1.5));

    let opacity = UiEvent::SliderChanged(editor.opacity, 0.5);
    widget(&mut ui, &mut controls, &mut editor, &[opacity]);
    assert_eq!(controls.prefs().opacity(), 0.5);

    let mirror = UiEvent::Toggled(editor.mirror, true);
    widget(&mut ui, &mut controls, &mut editor, &[mirror]);
    assert!(controls.prefs().mirror());
    assert_eq!(controls.area(1), Some(Area::new(10.0, 305.0, 45.0, 45.0)));

    let reset = UiEvent::Activated(editor.reset);
    assert!(widget(&mut ui, &mut controls, &mut editor, &[reset]).changed);
    assert_eq!(controls.prefs(), &TouchPrefs::default());
    assert_eq!(ui.slider_value(editor.size), Some(1.0));
    assert_eq!(ui.slider_value(editor.opacity), Some(1.0));
    assert_eq!(ui.toggle_on(editor.mirror), Some(false));
}

#[test]
fn done_and_back_end_the_edit_and_closing_gives_the_controls_back() {
    let (mut ui, mut controls, mut editor, _, _) = editing();
    let done = UiEvent::Activated(editor.done);
    assert!(widget(&mut ui, &mut controls, &mut editor, &[done]).done);
    let back = UiEvent::Back(editor.screen);
    assert!(widget(&mut ui, &mut controls, &mut editor, &[back]).done);
    assert!(!widget(&mut ui, &mut controls, &mut editor, &[]).done);
    editor.close(&mut ui, &mut controls);
    assert!(!controls.editing());
    assert_eq!(ui.top(), None);
    // What the game then saves.
    let bytes = controls.prefs().to_bytes();
    assert_eq!(
        TouchPrefs::from_bytes(&bytes).as_ref(),
        Some(controls.prefs())
    );
}
