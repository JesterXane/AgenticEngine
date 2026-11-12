//! Group blur from depth (M4 step 7, 3b-D 2d; `DECISIONS.md`, track G "M4 depth": "group blur
//! from depth"; design M4-Q12 A): a scene's focus and aperture give each depth group a thin-lens
//! blur, `aperture · |d − f| / d` with `d` the group's distance from the camera and `f` the focus
//! distance, capped, added to the group's own blur.

use engine_render::color::Color;
use engine_render::groups::{DepthBlur, LayerGroup, split, validate};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn blur(focus: f64, aperture: f64, max: f64) -> DepthBlur {
    DepthBlur {
        focus,
        aperture,
        max,
    }
}

#[test]
fn the_focus_is_sharp_and_blur_grows_toward_the_aperture_with_distance() {
    // The camera 100 in front of the playfield, focused on it (depth 0).
    let b = blur(0.0, 8.0, 100.0);
    let at = |depth| b.radius(Some(100.0), depth);
    assert_eq!(at(0.0), 0.0, "in focus");
    // Behind: d = 200 is 8 · 100 / 200 = 4; d = 400 is 6; far off it nears 8.
    assert!((at(100.0) - 4.0).abs() < 1e-12);
    assert!((at(300.0) - 6.0).abs() < 1e-12);
    assert!(at(1e9) < 8.0 && at(1e9) > 7.99);
    // In front: d = 50 is 8 · 50 / 50 = 8, past the far blur, as a lens gives.
    assert!((at(-50.0) - 8.0).abs() < 1e-12);
    // Focused on a far group instead, the playfield blurs.
    assert!(blur(300.0, 8.0, 100.0).radius(Some(100.0), 0.0) > 0.0);
    assert_eq!(blur(300.0, 8.0, 100.0).radius(Some(100.0), 300.0), 0.0);
}

#[test]
fn blur_is_capped_and_needs_a_camera_distance() {
    assert_eq!(
        blur(0.0, 8.0, 3.0).radius(Some(100.0), 300.0),
        3.0,
        "capped"
    );
    // Without a distance (a flat view) depth has no lens to blur through.
    assert_eq!(blur(0.0, 8.0, 100.0).radius(None, 300.0), 0.0);
    // At or behind the camera, nothing (the group isn't drawn).
    assert_eq!(blur(0.0, 8.0, 100.0).radius(Some(100.0), -100.0), 0.0);
}

#[test]
fn bad_settings_are_refused() {
    let ok = blur(0.0, 8.0, 10.0);
    assert_eq!(ok.check(), Ok(()));
    for bad in [
        blur(f64::NAN, 8.0, 10.0),
        blur(0.0, -1.0, 10.0),
        blur(0.0, f64::INFINITY, 10.0),
        blur(0.0, 8.0, -1.0),
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
    let mut scene = Scene::new();
    assert!(scene.set_depth_blur(Some(blur(0.0, -1.0, 1.0))).is_err());
    assert_eq!(scene.depth_blur(), None, "unchanged");
}

fn square() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (8.0, 8.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

/// A far group (depth 300) and the playfield, each with a square, the camera 100 in front.
fn scene() -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View {
        distance: Some(100.0),
        ..View::new((0.0, 0.0), 1.0)
    });
    scene.add(Pass::World, None, -1, square(), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, square(), Transform::IDENTITY);
    scene
}

fn groups() -> Vec<LayerGroup> {
    let far = LayerGroup {
        depth: Some(300.0),
        blur: 1.0,
        ..LayerGroup::new(-1..=-1)
    };
    validate(&[far, LayerGroup::new(0..=0)]).unwrap()
}

#[test]
fn split_adds_each_depth_groups_blur_to_its_own() {
    let mut scene = scene();
    scene
        .teleport_depth_blur(Some(blur(0.0, 8.0, 100.0)))
        .unwrap();
    let parts = split(&scene.frame(1.0, VIEWPORT), &groups(), VIEWPORT);
    let far = parts.iter().find(|p| p.group.layers == (-1..=-1)).unwrap();
    let play = parts.iter().find(|p| p.group.layers == (0..=0)).unwrap();
    // 1 of its own, plus 8 · 300 / 400 = 6.
    assert!((far.group.blur - 7.0).abs() < 1e-12, "{}", far.group.blur);
    assert_eq!(
        play.group.blur, 0.0,
        "the playfield is in focus, and has no depth"
    );
    // Without depth blur, as before.
    let parts = split(&self::scene().frame(1.0, VIEWPORT), &groups(), VIEWPORT);
    assert_eq!(parts[0].group.blur, 1.0);
}

#[test]
fn depth_blur_blends_between_steps() {
    let mut scene = scene();
    scene
        .teleport_depth_blur(Some(blur(0.0, 8.0, 100.0)))
        .unwrap();
    scene.begin_step();
    scene.set_depth_blur(Some(blur(300.0, 8.0, 100.0))).unwrap();
    let half = scene.frame(0.5, VIEWPORT).depth_blur.unwrap();
    assert!((half.focus - 150.0).abs() < 1e-12);
    // Turned off, it fades out by aperture rather than snapping.
    let mut off = self::scene();
    off.teleport_depth_blur(Some(blur(0.0, 8.0, 100.0)))
        .unwrap();
    off.begin_step();
    off.set_depth_blur(None).unwrap();
    assert_eq!(off.frame(0.5, VIEWPORT).depth_blur.unwrap().aperture, 4.0);
    assert_eq!(off.frame(1.0, VIEWPORT).depth_blur, None);
}
