//! The UI synced into the scene's screen pass (track G, M1 step 2), checked through the test
//! kit's recording backend and `describe`.

mod common;

use common::*;
use engine_platform::viewport::Insets;
use engine_render::backend::RenderBackend;
use engine_render::scene::{Frame, Scene, TextId, Visual};
use engine_testkit::render::{RecordingBackend, describe};
use engine_ui::modal::{ConfirmLook, confirm};
use engine_ui::{InputMode, Length, ScreenSpec, Spec, Ui};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn frame(scene: &Scene) -> Frame {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    backend.frames.pop().unwrap()
}

/// A panel 100x50 at (10, 10) holding a label, opened and stepped once.
fn panel_screen() -> (Ui, Scene, engine_ui::TextChanges, engine_ui::WidgetId) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let panel = ui.add(
        ui.root(screen),
        Spec::panel(panel_look())
            .at((0.0, 0.0), (10.0, 10.0))
            .size(Length::Px(100.0), Length::Px(50.0))
            .padding(Insets::all(6.0)),
    );
    let label = ui.add(panel, Spec::label("Hello"));
    ui.open(screen);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    let mut scene = Scene::new();
    let changes = ui.sync(&mut scene, &fonts);
    (ui, scene, changes, label)
}

#[test]
fn a_panel_draws_as_nine_sprites_then_its_label_on_the_screens_layer() {
    let (_, scene, _, _) = panel_screen();
    let lines = describe(&frame(&scene));
    let expected_sprites = [
        (10.0, 10.0),
        (14.0, 10.0),
        (106.0, 10.0),
        (10.0, 14.0),
        (14.0, 14.0),
        (106.0, 14.0),
        (10.0, 56.0),
        (14.0, 56.0),
        (106.0, 56.0),
    ];
    assert_eq!(lines.len(), 10, "{lines:#?}");
    for (line, (x, y)) in lines.iter().zip(expected_sprites) {
        assert_eq!(
            line,
            &format!("screen layer 100: sprite texture 40 at ({x:.2}, {y:.2})")
        );
    }
    assert!(
        lines[9].starts_with("screen layer 100: text 1000 at (16.00, "),
        "the label at the panel's padding: {}",
        lines[9]
    );
}

#[test]
fn nine_slice_pieces_stretch_their_edges_and_middle() {
    let (_, scene, _, _) = panel_screen();
    let frame = frame(&scene);
    let scales: Vec<(f64, f64)> = frame
        .screen
        .items
        .iter()
        .filter(|item| matches!(item.visual, Visual::Sprite(_)))
        .map(|item| (item.transform.m[0], item.transform.m[3]))
        .collect();
    assert_eq!(
        scales,
        [
            (4.0, 4.0),
            (92.0, 4.0),
            (4.0, 4.0),
            (4.0, 42.0),
            (92.0, 42.0),
            (4.0, 42.0),
            (4.0, 4.0),
            (92.0, 4.0),
            (4.0, 4.0),
        ]
    );
}

#[test]
fn sync_hands_out_each_text_once_until_it_changes() {
    let (mut ui, mut scene, changes, label) = panel_screen();
    assert_eq!(changes.set.len(), 1);
    let (id, spec) = &changes.set[0];
    assert_eq!(*id, TextId(1000), "from the config's range");
    assert_eq!(spec.string, "Hello");
    assert_eq!(spec.size, 12.0);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    assert_eq!(ui.sync(&mut scene, &fonts).set, [], "unchanged");
    ui.set_text(label, "Goodbye");
    step(&mut ui, &mut map(), &fonts, &[]);
    let changes = ui.sync(&mut scene, &fonts);
    assert_eq!(changes.set.len(), 1);
    assert_eq!(changes.set[0].1.string, "Goodbye");
}

#[test]
fn removed_widgets_give_back_their_texts_and_scene_nodes() {
    let (mut ui, mut scene, _, label) = panel_screen();
    let before = scene.len();
    ui.remove(label);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    let changes = ui.sync(&mut scene, &fonts);
    assert_eq!(changes.removed, [TextId(1000)]);
    assert_eq!(scene.len(), before - 1);
}

#[test]
fn text_size_scales_the_text_spec_and_ui_scale_everything() {
    let mut ui = ui_with(engine_ui::UiSettings::new(1.5, 2.0));
    let screen = ui.add_screen(ScreenSpec::default());
    ui.add(ui.root(screen), Spec::label("Hi"));
    ui.open(screen);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    let changes = ui.sync(&mut Scene::new(), &fonts);
    assert_eq!(changes.set[0].1.size, 36.0, "12 x 1.5 x 2");
}

#[test]
fn closed_screens_draw_nothing() {
    let (mut ui, mut scene, _, _) = panel_screen();
    ui.close();
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(describe(&frame(&scene)), Vec::<String>::new());
}

#[test]
fn a_modal_draws_its_backdrop_and_widgets_above_the_screen_below() {
    let (mut ui, mut scene, _, _) = panel_screen();
    let look = ConfirmLook {
        backdrop: dim(),
        panel: panel_look(),
        padding: Insets::all(8.0),
        width: 200.0,
        spacing: 6.0,
    };
    let c = confirm(&mut ui, &look, "Quit?", "Quit", "Stay");
    ui.open(c.screen);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    let lines = describe(&frame(&scene));
    let backdrop = lines
        .iter()
        .position(|l| l == "screen layer 102: sprite texture 40 at (0.00, 0.00)")
        .expect("the backdrop over the whole view");
    assert!(
        lines[..backdrop]
            .iter()
            .all(|l| l.starts_with("screen layer 100:"))
    );
    assert!(
        lines[backdrop..]
            .iter()
            .all(|l| l.starts_with("screen layer 102:"))
    );
}

#[test]
fn the_focus_ring_draws_above_the_top_screen_only_while_navigating() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    ui.add(
        ui.root(screen),
        Spec::button("Play")
            .size(Length::Px(60.0), Length::Px(20.0))
            .at((0.0, 0.0), (20.0, 20.0)),
    );
    ui.open(screen);
    let fonts = fonts();
    let mut scene = Scene::new();
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    let ring = |lines: &[String]| lines.iter().filter(|l| l.contains("layer 102")).count();
    assert_eq!(ring(&describe(&frame(&scene))), 0, "the mouse is in charge");
    ui.set_mode(InputMode::Navigate);
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    let lines = describe(&frame(&scene));
    assert_eq!(ring(&lines), 9);
    assert!(
        lines.contains(&"screen layer 102: sprite texture 40 at (18.00, 18.00)".to_string()),
        "2 outside the button: {lines:#?}"
    );
}

#[test]
fn a_hovered_button_draws_its_hover_look() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    ui.add(
        ui.root(screen),
        Spec::button("Play").size(Length::Px(60.0), Length::Px(20.0)),
    );
    ui.open(screen);
    let fonts = fonts();
    let mut scene = Scene::new();
    let mut map = map();
    let middle_source = |scene: &Scene| match frame(scene).screen.items[4].visual {
        Visual::Sprite(s) => s.source,
        other => panic!("{other:?}"),
    };
    step(&mut ui, &mut map, &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(middle_source(&scene).x, cell(1, 0).x + 4.0, "normal");
    step(&mut ui, &mut map, &fonts, &[mouse_move(10.0, 10.0)]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(middle_source(&scene).x, cell(2, 0).x + 4.0, "hover");
    step(&mut ui, &mut map, &fonts, &[mouse_down(10.0, 10.0)]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(middle_source(&scene).x, cell(3, 0).x + 4.0, "pressed");
}

#[test]
fn widgets_scrolled_out_of_a_list_are_hidden_in_the_scene() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let list = ui.add(
        ui.root(screen),
        Spec::list(0.0).size(Length::Px(100.0), Length::Px(20.0)),
    );
    ui.add(
        list,
        Spec::image(dim(), (10.0, 20.0)).size(Length::Fill, Length::Px(20.0)),
    );
    ui.add(
        list,
        Spec::image(dim(), (10.0, 20.0)).size(Length::Fill, Length::Px(20.0)),
    );
    ui.open(screen);
    let fonts = fonts();
    let mut scene = Scene::new();
    step(&mut ui, &mut map(), &fonts, &[]);
    ui.sync(&mut scene, &fonts);
    assert_eq!(
        describe(&frame(&scene)),
        ["screen layer 100: sprite texture 40 at (0.00, 0.00)"]
    );
}
