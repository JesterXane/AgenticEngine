//! The UI's pixels on the pinned software rasterizers (WARP and lavapipe; SwiftShader in
//! `tests/browser.rs`), with exact-hash goldens (track G, M1 steps 2, 5 and 6): the sample
//! menu at text size 1 and 2, and its widgets hovered, pressed and focused.

#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::*;
use engine_render::color::Color;
use engine_render::gpu::{Target, read_rgba};
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;
use engine_render::text::Font;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu, native_rasterizers};
use engine_ui::{InputMode, Rect, TextChanges, Ui, UiSettings};

const SIZE: (u32, u32) = (400, 400);
const BACKGROUND: [u8; 4] = [20, 24, 32, 255];

/// GOLDEN: record on first run (all of them).
const MENU_TEXT_1: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];
/// GOLDEN: record on first run.
const MENU_TEXT_2: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];
/// GOLDEN: record on first run.
const MENU_HOVER: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];
/// GOLDEN: record on first run.
const MENU_PRESSED: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];
/// GOLDEN: record on first run.
const MENU_FOCUSED: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];

fn menu_ui(settings: UiSettings) -> (Ui, Vec<engine_ui::WidgetId>) {
    let mut ui = ui_with(settings);
    let area = Rect::new(0.0, 0.0, SIZE.0 as f64, SIZE.1 as f64);
    ui.set_area(area, area);
    let ids = sample_menu(&mut ui);
    (ui, ids)
}

fn render(r: Rasterizer, scene: &Scene, changes: &TextChanges) -> Vec<u8> {
    let gpu = gpu(r).unwrap_or_else(|e| panic!("{e}"));
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    renderer.set_hdr(&gpu, false).unwrap();
    let mut atlas = engine_render::atlas::AtlasBuilder::new(0);
    atlas.add(ATLAS, atlas_rgba());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let page = engine_render::image::Image::decode_png(PAGE).unwrap();
    renderer
        .add_font(&gpu, NOTO, Font::parse(METRICS).unwrap(), &[page])
        .unwrap();
    for (id, spec) in &changes.set {
        renderer.set_text(*id, spec.clone()).unwrap();
    }
    let target = Target::new(&gpu, SIZE);
    let logical = (SIZE.0 as f64, SIZE.1 as f64);
    let background = Color::srgb8(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255);
    renderer.render(
        &gpu,
        &scene.frame(1.0, logical),
        logical,
        &target,
        background,
    );
    block_on(read_rgba(&gpu, &target)).unwrap()
}

/// What a scene's top-left corner shows.
#[derive(Clone, Copy, PartialEq)]
enum Corner {
    /// The cleared background: nothing is drawn there.
    Background,
    /// A screen's full backdrop, darker than the background (the loading screen's dim).
    Backdrop,
}

/// Never record a golden from a blank render: the corner is background (or, under a
/// backdrop, darker than it), the middle isn't background, and something is drawn over the
/// corner's colour.
fn check_drawn(rgba: &[u8], corner: Corner) {
    let pixel = |x: u32, y: u32| {
        let i = ((y * SIZE.0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    let at_corner = pixel(0, 0);
    match corner {
        Corner::Background => assert_eq!(at_corner, BACKGROUND),
        Corner::Backdrop => assert!(
            (0..3).all(|c| at_corner[c] < BACKGROUND[c]),
            "the backdrop darkens the corner: {at_corner:?}"
        ),
    }
    let middle = pixel(SIZE.0 / 2, SIZE.1 / 2);
    assert_ne!(middle, BACKGROUND);
    assert!(
        rgba.as_chunks::<4>().0.iter().any(|p| *p != at_corner),
        "nothing is drawn over the corner's colour"
    );
}

/// Steps the UI through `script`, syncs, and checks the render on every rasterizer.
fn check(
    test: &str,
    ui: Ui,
    script: &[&[engine_platform::input::InputEvent]],
    goldens: &[(Rasterizer, u64)],
) {
    check_on(test, ui, script, goldens, Corner::Background);
}

/// [`check`], for a scene whose corner shows `corner`.
fn check_on(
    test: &str,
    mut ui: Ui,
    script: &[&[engine_platform::input::InputEvent]],
    goldens: &[(Rasterizer, u64)],
    corner: Corner,
) {
    let fonts = fonts();
    let mut map = map();
    let mut scene = Scene::new();
    untoned(&mut scene);
    let mut texts = TextChanges::default();
    for events in script {
        scene.begin_step();
        step(&mut ui, &mut map, &fonts, events);
        let changes = ui.sync(&mut scene, &fonts);
        texts.set.extend(changes.set);
    }
    assert!(
        ui.overflows(&fonts).is_empty(),
        "{test}: {:?}",
        ui.overflows(&fonts)
    );
    for r in native_rasterizers() {
        let rgba = render(r, &scene, &texts);
        check_drawn(&rgba, corner);
        assert_pixels(test, r, SIZE, &rgba, goldens);
    }
}

#[test]
fn the_sample_menu_at_text_size_1() {
    let (ui, _) = menu_ui(UiSettings::DEFAULT);
    check("ui-menu-text-1", ui, &[&[]], &MENU_TEXT_1);
}

#[test]
fn the_sample_menu_at_text_size_2_reflows_without_overflow() {
    let (ui, _) = menu_ui(UiSettings::new(1.0, 2.0));
    check("ui-menu-text-2", ui, &[&[]], &MENU_TEXT_2);
}

#[test]
fn a_hovered_button() {
    let (mut ui, ids) = menu_ui(UiSettings::DEFAULT);
    ui.layout(&fonts());
    let (x, y) = ui.rect(ids[2]).center();
    check("ui-menu-hover", ui, &[&[mouse_move(x, y)]], &MENU_HOVER);
}

#[test]
fn a_pressed_button() {
    let (mut ui, ids) = menu_ui(UiSettings::DEFAULT);
    ui.layout(&fonts());
    let (x, y) = ui.rect(ids[2]).center();
    check(
        "ui-menu-pressed",
        ui,
        &[&[mouse_move(x, y)], &[mouse_down(x, y)]],
        &MENU_PRESSED,
    );
}

#[test]
fn the_focus_ring_on_the_slider() {
    let (mut ui, ids) = menu_ui(UiSettings::DEFAULT);
    ui.set_mode(InputMode::Navigate);
    ui.focus(ids[5]);
    // Four steps: the ring has glided all the way.
    check(
        "ui-menu-focused",
        ui,
        &[&[], &[], &[], &[], &[]],
        &MENU_FOCUSED,
    );
}

// The loading screen (track G, M16 step 6).

/// GOLDEN: record on first run.
const LOADING_QUARTER: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];
/// GOLDEN: record on first run.
const LOADING_FAILED: [(Rasterizer, u64); 2] = [(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)];

fn loading_ui(view: engine_ui::loading::LoadView) -> Ui {
    let mut ui = ui_with(UiSettings::DEFAULT);
    let area = Rect::new(0.0, 0.0, SIZE.0 as f64, SIZE.1 as f64);
    ui.set_area(area, area);
    let screen = engine_ui::loading::LoadingScreen::new(&mut ui, &loading_look(), "Harvest 1621");
    ui.open(screen.screen);
    screen.show(&mut ui, &view);
    ui
}

#[test]
fn the_loading_screen_a_quarter_through() {
    let ui = loading_ui(engine_ui::loading::LoadView::Loading {
        fraction: 0.25,
        received: 3_000_000,
        total: 12_000_000,
    });
    check_on(
        "ui-loading-quarter",
        ui,
        &[&[]],
        &LOADING_QUARTER,
        Corner::Backdrop,
    );
}

#[test]
fn the_loading_screen_after_a_failure_shows_retry() {
    let mut ui = loading_ui(engine_ui::loading::LoadView::Failed {
        message: "Couldn't download the game's art. Check the connection.".into(),
    });
    ui.set_mode(InputMode::Navigate);
    check_on(
        "ui-loading-failed",
        ui,
        &[&[], &[], &[], &[], &[]],
        &LOADING_FAILED,
        Corner::Backdrop,
    );
}

// On-screen touch controls (track G, M2 step 3): the sample layout mid-play (the stick held and
// pushed, Fire pressed) at 16:9, and at 19.5:9 with safe-area insets.

/// GOLDEN: recorded Nov 12, 2026, after the M2 demo review, with the padded test art.
const TOUCH_16_9: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xa445686fc6d339ce),
    (Rasterizer::Lavapipe, 0x5ff111de83ee89ae),
];
/// GOLDEN: recorded Nov 12, 2026, after the M2 demo review, with the padded test art.
const TOUCH_19_5_9: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xff39fe1021a22be3),
    (Rasterizer::Lavapipe, 0xa0ababa913230bfb),
];

fn check_touch(
    test: &str,
    size: (u32, u32),
    safe: engine_platform::input::touch::Area,
    goldens: &[(Rasterizer, u64)],
) {
    let (scene, fire) = touch_scene(size, safe);
    for r in native_rasterizers() {
        let gpu = gpu(r).unwrap_or_else(|e| panic!("{e}"));
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, false).unwrap();
        let mut atlas = engine_render::atlas::AtlasBuilder::new(0);
        atlas.add(ATLAS, atlas_rgba());
        renderer.load_atlas(&gpu, &atlas).unwrap();
        let target = Target::new(&gpu, size);
        let logical = (size.0 as f64, size.1 as f64);
        let background = Color::srgb8(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255);
        renderer.render(
            &gpu,
            &scene.frame(1.0, logical),
            logical,
            &target,
            background,
        );
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        // Never record a golden from a blank render: the top-left corner is background (only
        // the look zone is there, which draws nothing), and Fire's middle isn't.
        let pixel = |x: u32, y: u32| {
            let i = ((y * size.0 + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        assert_eq!(pixel(0, 0), BACKGROUND);
        assert_ne!(pixel(fire.0 as u32, fire.1 as u32), BACKGROUND);
        assert_pixels(test, r, size, &rgba, goldens);
    }
}

#[test]
fn touch_controls_at_16_9() {
    let safe = engine_platform::input::touch::Area::new(0.0, 0.0, 320.0, 180.0);
    check_touch("ui-touch-16-9", (320, 180), safe, &TOUCH_16_9);
}

#[test]
fn touch_controls_at_19_5_9_inside_the_safe_area() {
    // A notch on the left, the same margin on the right, and a home bar below.
    let safe = engine_platform::input::touch::Area::new(20.0, 0.0, 350.0, 170.0);
    check_touch("ui-touch-19-5-9", (390, 180), safe, &TOUCH_19_5_9);
}

// The controls' edit screen (track G, M2 step 6): the sample controls over a 640x360 view with
// the edit panel open and Fire selected.

/// GOLDEN: recorded Nov 12, 2026, after the M2 demo review, with the padded test art.
const TOUCH_EDIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xdcbdc9dc2be09099),
    (Rasterizer::Lavapipe, 0x35f06b92a6af45a2),
];

#[test]
fn the_touch_edit_screen_with_a_control_selected() {
    use engine_platform::input::touch::Area;
    use engine_ui::touch::{TouchDraw, TouchEditor};
    let size = (640u32, 360u32);
    let logical = (size.0 as f64, size.1 as f64);
    let mut ui = ui_with(UiSettings::DEFAULT);
    let area = Rect::new(0.0, 0.0, logical.0, logical.1);
    ui.set_area(area, area);
    let view = Area::new(0.0, 0.0, logical.0, logical.1);
    let mut controls = touch_controls(view, view);
    let mut editor = TouchEditor::new(&mut ui, &edit_look(), &EDIT_TEXT);
    editor.open(&mut ui, &mut controls);
    let fonts = fonts();
    let mut map = map();
    let mut scene = Scene::new();
    untoned(&mut scene);
    let mut draw = TouchDraw::new(touch_look(), 50);
    let mut texts = TextChanges::default();
    let fire = controls.area(1).unwrap().center();
    // A click on Fire selects it; a step later the frame sits on it.
    let script: [&[engine_platform::input::InputEvent]; 4] = [
        &[],
        &[mouse_down(fire.0, fire.1)],
        &[mouse_up(fire.0, fire.1)],
        &[],
    ];
    for events in script {
        scene.begin_step();
        for &event in events {
            controls.feed(event, &mut map);
        }
        let frame = map.take_step();
        let ui_events = ui.step(&frame, &BINDINGS, &fonts);
        controls.step();
        editor.step(&mut ui, &ui_events, &frame, &mut controls);
        draw.sync(&mut scene, &controls);
        texts.set.extend(ui.sync(&mut scene, &fonts).set);
    }
    assert_eq!(editor.selected(), Some(1));
    assert!(ui.is_shown(editor.highlight));
    assert!(
        ui.overflows(&fonts).is_empty(),
        "{:?}",
        ui.overflows(&fonts)
    );
    for r in native_rasterizers() {
        let gpu = gpu(r).unwrap_or_else(|e| panic!("{e}"));
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, false).unwrap();
        let mut atlas = engine_render::atlas::AtlasBuilder::new(0);
        atlas.add(ATLAS, atlas_rgba());
        renderer.load_atlas(&gpu, &atlas).unwrap();
        let page = engine_render::image::Image::decode_png(PAGE).unwrap();
        renderer
            .add_font(&gpu, NOTO, Font::parse(METRICS).unwrap(), &[page])
            .unwrap();
        for (id, spec) in &texts.set {
            renderer.set_text(*id, spec.clone()).unwrap();
        }
        let target = Target::new(&gpu, size);
        let background = Color::srgb8(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255);
        renderer.render(
            &gpu,
            &scene.frame(1.0, logical),
            logical,
            &target,
            background,
        );
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        // Never record a golden from a blank render: the top-left corner is background, and
        // the panel (top centre) and Fire aren't.
        let pixel = |x: u32, y: u32| {
            let i = ((y * size.0 + x) * 4) as usize;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        assert_eq!(pixel(0, 0), BACKGROUND);
        assert_ne!(pixel(size.0 / 2, 5), BACKGROUND);
        assert_ne!(pixel(fire.0 as u32, fire.1 as u32), BACKGROUND);
        assert_pixels("ui-touch-edit", r, size, &rgba, &TOUCH_EDIT);
    }
}
