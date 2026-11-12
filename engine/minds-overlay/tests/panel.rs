//! Living Minds Phase 0 step 15: the inspector's panel, built into a game's `Ui` and checked
//! through the test kit's recording backend. The theme, the baked font and the stepping are the
//! UI crate's own test helpers.

#[path = "../../ui/tests/common/mod.rs"]
mod common;

use common::*;
use engine_minds_overlay::panel::{MindPanel, PanelLook, bar, bars};
use engine_render::backend::RenderBackend;
use engine_render::scene::Scene;
use engine_testkit::render::{RecordingBackend, describe};
use engine_ui::{ScreenSpec, TextChanges, Ui};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

// --- bars ---

#[test]
fn fear_fills_a_bar_leftward_and_fondness_rightward() {
    assert_eq!(bar(0.0), "[..........|..........]");
    assert_eq!(bar(-0.6), "[....######|..........]");
    assert_eq!(bar(0.3), "[..........|###.......]");
    assert_eq!(bar(-1.0), "[##########|..........]");
    assert_eq!(bar(1.0), "[..........|##########]");
}

#[test]
fn a_bar_stays_within_its_ends() {
    assert_eq!(bar(-9.0), bar(-1.0));
    assert_eq!(bar(9.0), bar(1.0));
    assert_eq!(bar(f32::NAN), bar(0.0));
    assert!(bar(-0.33).is_ascii());
}

#[test]
fn a_block_of_bars_has_a_title_and_a_line_for_each_feeling() {
    let lines = bars(
        "village feelings",
        &[("mill".to_owned(), -0.6), ("market".to_owned(), 0.25)],
    );
    assert_eq!(
        lines,
        [
            "village feelings:",
            "  mill -0.60 [....######|..........]",
            "  market +0.25 [..........|###.......]",
        ]
    );
    assert!(
        bars("village feelings", &[]).is_empty(),
        "no title over nothing"
    );
}

// --- the panel in a UI ---

fn look() -> PanelLook {
    PanelLook {
        background: panel_look(),
        offset: (10.0, 10.0),
        width: 200.0,
        padding: 6.0,
        spacing: 2.0,
    }
}

/// A UI with one open screen holding the panel.
fn panel_ui() -> (Ui, MindPanel) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let panel = MindPanel::new(&mut ui, root, look());
    ui.open(screen);
    (ui, panel)
}

/// Steps the UI, syncs it into the scene, and gives what the scene draws and the texts to send.
fn draw(ui: &mut Ui, scene: &mut Scene) -> (Vec<String>, TextChanges) {
    let fonts = fonts();
    step(ui, &mut map(), &fonts, &[]);
    let changes = ui.sync(scene, &fonts);
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    (describe(&backend.frames.pop().unwrap()), changes)
}

fn lines(text: &[&str]) -> Vec<String> {
    text.iter().map(|line| (*line).to_owned()).collect()
}

fn sent(changes: &TextChanges) -> String {
    format!("{:?}", changes.set)
}

#[test]
fn a_panel_with_no_lines_draws_nothing() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    let (drawn, _) = draw(&mut ui, &mut scene);
    assert!(drawn.is_empty(), "{drawn:#?}");
    panel.show(&mut ui, &[]);
    let (drawn, _) = draw(&mut ui, &mut scene);
    assert!(drawn.is_empty(), "{drawn:#?}");
}

/// The panel is nine sprites, then a text a line, all in the screen pass.
#[test]
fn each_line_is_a_text_on_the_panel() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    panel.show(
        &mut ui,
        &lines(&["ada, in market", "doing: idle", "drives: fed 0.20"]),
    );
    let (drawn, changes) = draw(&mut ui, &mut scene);

    let sprites = drawn
        .iter()
        .filter(|line| line.contains(": sprite "))
        .count();
    let texts: Vec<&String> = drawn
        .iter()
        .filter(|line| line.contains(": text "))
        .collect();
    assert_eq!(sprites, 9, "{drawn:#?}");
    assert_eq!(texts.len(), 3, "{drawn:#?}");
    assert!(drawn.iter().all(|line| line.starts_with("screen layer ")));
    assert_eq!(changes.set.len(), 3);
    for line in ["ada, in market", "doing: idle", "drives: fed 0.20"] {
        assert!(sent(&changes).contains(line), "{line} wasn't sent");
    }
    // The first sprite is the panel's corner, where the look puts it.
    assert!(drawn[0].contains("at (10.00, 10.00)"), "{}", drawn[0]);
}

/// The panel is as tall as its lines: more lines put its bottom edge lower.
#[test]
fn the_panel_grows_with_its_lines() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    panel.show(&mut ui, &lines(&["one"]));
    draw(&mut ui, &mut scene);
    let short = ui.rect(panel.widget()).height;
    panel.show(&mut ui, &lines(&["one", "two", "three"]));
    draw(&mut ui, &mut scene);
    let tall = ui.rect(panel.widget()).height;
    assert!(tall > short, "{tall} against {short}");
    assert_eq!(ui.rect(panel.widget()).width, 200.0);
}

#[test]
fn a_changed_line_is_sent_again_and_the_rest_are_not() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    panel.show(&mut ui, &lines(&["ada, in market", "doing: idle"]));
    draw(&mut ui, &mut scene);
    panel.show(
        &mut ui,
        &lines(&["ada, in market", "doing: eat with bakery"]),
    );
    let (drawn, changes) = draw(&mut ui, &mut scene);

    assert!(sent(&changes).contains("doing: eat with bakery"));
    assert!(
        !sent(&changes).contains("ada, in market"),
        "it hadn't changed"
    );
    assert!(changes.removed.is_empty());
    assert_eq!(
        drawn.iter().filter(|line| line.contains(": text ")).count(),
        2
    );
}

#[test]
fn lines_that_go_take_their_texts_with_them() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    panel.show(&mut ui, &lines(&["one", "two", "three"]));
    draw(&mut ui, &mut scene);
    panel.show(&mut ui, &lines(&["one"]));
    let (drawn, changes) = draw(&mut ui, &mut scene);
    assert_eq!(changes.removed.len(), 2);
    assert_eq!(
        drawn.iter().filter(|line| line.contains(": text ")).count(),
        1
    );

    panel.show(&mut ui, &[]);
    let (drawn, changes) = draw(&mut ui, &mut scene);
    assert!(drawn.is_empty(), "{drawn:#?}");
    assert_eq!(changes.removed.len(), 1);
}

/// A line too long for the panel wraps inside it, and the panel grows to hold it. Found on the
/// showcase's first real render, where an NPC's list of places ran off the screen.
#[test]
fn a_long_line_wraps_inside_the_panel() {
    let (mut ui, panel) = panel_ui();
    let mut scene = Scene::new();
    panel.show(&mut ui, &lines(&["short"]));
    draw(&mut ui, &mut scene);
    let one_line = ui.rect(panel.widget()).height;

    let long = "places: market +0.00, mill -0.09, farm +0.00, green +0.00, smithy +0.00, chapel +0.00, orchard +0.00";
    panel.show(&mut ui, &lines(&[long]));
    draw(&mut ui, &mut scene);
    let wrapped = ui.rect(panel.widget());
    assert!(
        wrapped.height > one_line * 1.5,
        "{} against {one_line}",
        wrapped.height
    );
    assert_eq!(wrapped.width, 200.0, "no wider for it");
    let label = ui.rect(ui.children(panel.widget())[0]);
    assert!(label.x >= wrapped.x && label.x + label.width <= wrapped.x + wrapped.width);
}
