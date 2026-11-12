//! Living Minds Phase 0 step 15: the place-feeling heatmap. The game gives each region a
//! rectangle, and each is tinted by a feeling: red for fear, green for fondness, clear for none.
//! Drawn into a scene's world pass and checked through the test kit's recording backend.

use engine_minds::geography::RegionId;
use engine_minds_overlay::heat::{HEAT_ALPHA, Heatmap, RegionRects, heat_color};
use engine_render::backend::RenderBackend;
use engine_render::color::Color;
use engine_render::scene::{Rect, Scene, TextureId};
use engine_testkit::render::{RecordingBackend, describe};
use engine_ui::SpriteStyle;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const FORD: RegionId = RegionId(2);

/// The heatmap's layer in the world pass.
const LAYER: i32 = 50;

/// A flat white texel the heatmap tints.
fn swatch() -> SpriteStyle {
    SpriteStyle {
        texture: TextureId(7),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        tint: Color::WHITE,
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// The market at the origin and the mill 100 to its right.
fn rects() -> RegionRects {
    let mut rects = RegionRects::default();
    rects.set(MARKET, rect(0.0, 0.0, 80.0, 60.0));
    rects.set(MILL, rect(100.0, 0.0, 80.0, 60.0));
    rects
}

/// What the scene draws, a line an item.
fn drawn(scene: &Scene) -> Vec<String> {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    describe(&backend.frames.pop().unwrap())
}

/// Where a described item's origin landed.
fn origin(line: &str) -> (f64, f64) {
    let inside = line
        .split_once("at (")
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    let (x, y) = inside.split_once(", ").unwrap();
    (x.parse().unwrap(), y.parse().unwrap())
}

// --- the colour of a feeling ---

#[test]
fn no_feeling_is_clear() {
    assert_eq!(heat_color(None), Color::TRANSPARENT);
    assert_eq!(heat_color(Some(0.0)), Color::TRANSPARENT);
    assert_eq!(heat_color(Some(f32::NAN)), Color::TRANSPARENT);
}

#[test]
fn fear_is_red_and_fondness_is_green() {
    let fear = heat_color(Some(-1.0));
    assert!(fear.r > fear.g && fear.r > fear.b, "{fear:?}");
    let fondness = heat_color(Some(1.0));
    assert!(
        fondness.g > fondness.r && fondness.g > fondness.b,
        "{fondness:?}"
    );
}

/// The stronger the feeling, the more it covers, up to `HEAT_ALPHA`, so the map shows through.
#[test]
fn a_stronger_feeling_is_less_see_through() {
    assert_eq!(heat_color(Some(-1.0)).a, HEAT_ALPHA);
    assert_eq!(heat_color(Some(1.0)).a, HEAT_ALPHA);
    assert!((heat_color(Some(-0.5)).a - HEAT_ALPHA / 2.0).abs() < 1.0e-6);
    assert_eq!(
        heat_color(Some(-7.0)),
        heat_color(Some(-1.0)),
        "kept within −1 to 1"
    );
    const { assert!(HEAT_ALPHA < 1.0) };
}

// --- the rectangles ---

#[test]
fn a_region_has_the_rectangle_the_game_gave_it() {
    let mut rects = rects();
    assert_eq!(rects.get(MILL), Some(rect(100.0, 0.0, 80.0, 60.0)));
    assert_eq!(rects.get(FORD), None);
    rects.remove(MILL);
    assert_eq!(rects.get(MILL), None);
    assert_eq!(rects.get(MARKET), Some(rect(0.0, 0.0, 80.0, 60.0)));
}

// --- drawing ---

#[test]
fn each_region_with_a_feeling_is_a_tinted_rectangle_in_the_world() {
    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    heatmap.show(&mut scene, &rects(), |region| match region {
        MARKET => Some(0.5),
        MILL => Some(-1.0),
        _ => None,
    });

    let lines = drawn(&scene);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    for line in &lines {
        assert!(
            line.starts_with("world layer 50: sprite texture 7 at ("),
            "{line}"
        );
    }
    // The mill is 100 world units to the market's right.
    let (market, mill) = (origin(&lines[0]), origin(&lines[1]));
    assert!((mill.0 - market.0 - 100.0).abs() < 1.0e-6 && (mill.1 - market.1).abs() < 1.0e-6);
    let fear = heat_color(Some(-1.0));
    assert!(
        lines[1].ends_with(&format!(
            " tint ({:.2}, {:.2}, {:.2}, {:.2})",
            fear.r, fear.g, fear.b, fear.a
        )),
        "{}",
        lines[1]
    );
}

/// A region with no feeling, or none known, draws nothing.
#[test]
fn a_region_with_no_feeling_draws_nothing() {
    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    heatmap.show(&mut scene, &rects(), |region| {
        (region == MILL).then_some(-0.4)
    });
    assert_eq!(drawn(&scene).len(), 1);
    heatmap.show(&mut scene, &rects(), |_| Some(0.0));
    assert!(drawn(&scene).is_empty());
}

/// Showing again changes the rectangles that are there: the scene doesn't grow.
#[test]
fn showing_again_reuses_the_rectangles() {
    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    heatmap.show(&mut scene, &rects(), |_| Some(-0.5));
    let nodes = scene.len();
    let before = drawn(&scene);
    for _ in 0..3 {
        heatmap.show(&mut scene, &rects(), |_| Some(0.5));
    }
    assert_eq!(scene.len(), nodes);
    let after = drawn(&scene);
    assert_eq!(after.len(), before.len());
    assert_ne!(after, before, "the tints changed");
}

#[test]
fn a_rectangle_that_moves_or_goes_is_followed() {
    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    let mut rects = rects();
    heatmap.show(&mut scene, &rects, |_| Some(-0.5));
    let market = origin(&drawn(&scene)[0]);

    rects.set(MARKET, rect(30.0, 0.0, 80.0, 60.0));
    rects.remove(MILL);
    heatmap.show(&mut scene, &rects, |_| Some(-0.5));
    let lines = drawn(&scene);
    assert_eq!(lines.len(), 1);
    assert!((origin(&lines[0]).0 - market.0 - 30.0).abs() < 1.0e-6);
    assert_eq!(
        scene.len(),
        1,
        "the mill's rectangle was taken out of the scene"
    );
}

#[test]
fn clearing_takes_the_heatmap_out_of_the_scene() {
    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    heatmap.show(&mut scene, &rects(), |_| Some(-0.5));
    heatmap.clear(&mut scene);
    assert!(scene.is_empty());
    assert!(drawn(&scene).is_empty());
    // And it can be shown again.
    heatmap.show(&mut scene, &rects(), |_| Some(-0.5));
    assert_eq!(drawn(&scene).len(), 2);
}

/// A feeling fades toward nothing without ever being exactly nothing. One too faint to change a
/// pixel is drawn as none, so a region's rectangle really is hidden. Found by the showcase,
/// where the mill kept an invisible tint after hours of fast-forward.
#[test]
fn a_feeling_too_faint_to_see_is_clear() {
    assert_eq!(heat_color(Some(-1.0e-9)), Color::TRANSPARENT);
    assert_eq!(heat_color(Some(0.002)), Color::TRANSPARENT);
    assert_ne!(
        heat_color(Some(-0.02)),
        Color::TRANSPARENT,
        "faint, but it shows"
    );

    let mut scene = Scene::new();
    let mut heatmap = Heatmap::new(swatch(), LAYER);
    heatmap.show(&mut scene, &rects(), |_| Some(-1.0e-6));
    assert!(drawn(&scene).is_empty());
}
