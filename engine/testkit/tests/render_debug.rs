//! The recording backend's lines for the debug overlay (track A step 2; `DECISIONS.md`,
//! 2026-11-17, "Track A step 2"): after both passes, one line per shape in world units.

#![cfg(feature = "debug-view")]

use engine_render::backend::RenderBackend;
use engine_render::debug::{DebugKind, DebugShape};
use engine_render::scene::{Rect, Scene};
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn describe_lists_the_debug_shapes_after_both_passes() {
    let mut scene = Scene::new();
    scene.set_debug(vec![
        DebugShape::Box {
            kind: DebugKind::Solid,
            rect: Rect {
                x: 0.0,
                y: 40.0,
                width: 160.0,
                height: 20.0,
            },
        },
        DebugShape::Box {
            kind: DebugKind::Actor,
            rect: Rect {
                x: 10.0,
                y: 8.0,
                width: 12.0,
                height: 32.0,
            },
        },
        DebugShape::Line {
            kind: DebugKind::GroundLine,
            from: (0.0, 40.0),
            to: (64.0, 30.5),
        },
        DebugShape::Polygon {
            kind: DebugKind::Slope,
            points: vec![(0.0, 32.0), (32.0, 0.0), (32.0, 32.0)],
        },
    ]);
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    assert_eq!(
        describe(&backend.frames[0]),
        [
            "debug solid: box (0.00, 40.00) to (160.00, 60.00)",
            "debug actor: box (10.00, 8.00) to (22.00, 40.00)",
            "debug ground line: line (0.00, 40.00) to (64.00, 30.50)",
            "debug slope: polygon (0.00, 32.00) (32.00, 0.00) (32.00, 32.00)",
        ]
    );
}

#[test]
fn describe_names_circles_crosses_and_the_step_3_kinds() {
    // Track A step 3: hurt and hit boxes, the camera's boxes, light circles, sprite crosses.
    let unit = Rect {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let mut scene = Scene::new();
    scene.set_debug(vec![
        DebugShape::Box {
            kind: DebugKind::Hurt,
            rect: unit,
        },
        DebugShape::Box {
            kind: DebugKind::Hit,
            rect: unit,
        },
        DebugShape::Box {
            kind: DebugKind::CameraBounds,
            rect: unit,
        },
        DebugShape::Box {
            kind: DebugKind::CameraRegion,
            rect: unit,
        },
        DebugShape::Circle {
            kind: DebugKind::LightRadius,
            centre: (10.0, 20.0),
            radius: 60.0,
        },
        DebugShape::Circle {
            kind: DebugKind::LightCore,
            centre: (10.0, 20.0),
            radius: 12.5,
        },
        DebugShape::Polygon {
            kind: DebugKind::SpriteBounds,
            points: vec![(0.0, 0.0), (2.0, 0.0), (2.0, 1.0)],
        },
        DebugShape::Cross {
            kind: DebugKind::SpriteAnchor,
            at: (1.0, 1.0),
        },
    ]);
    assert_eq!(
        describe(&scene.frame(1.0, (320.0, 180.0))),
        [
            "debug hurt: box (0.00, 0.00) to (1.00, 1.00)",
            "debug hit: box (0.00, 0.00) to (1.00, 1.00)",
            "debug camera bounds: box (0.00, 0.00) to (1.00, 1.00)",
            "debug camera region: box (0.00, 0.00) to (1.00, 1.00)",
            "debug light radius: circle at (10.00, 20.00) radius 60.00",
            "debug light core: circle at (10.00, 20.00) radius 12.50",
            "debug sprite bounds: polygon (0.00, 0.00) (2.00, 0.00) (2.00, 1.00)",
            "debug sprite anchor: cross at (1.00, 1.00)",
        ]
    );
}

#[test]
fn a_frame_without_debug_shapes_describes_as_before() {
    let frame = Scene::new().frame(1.0, (320.0, 180.0));
    assert!(describe(&frame).is_empty());
}

#[test]
fn describe_names_a_trigger() {
    // Track B4c.
    let mut scene = Scene::new();
    scene.set_debug(vec![DebugShape::Circle {
        kind: DebugKind::Trigger,
        centre: (1.0, 2.0),
        radius: 3.0,
    }]);
    assert_eq!(
        describe(&scene.frame(1.0, (320.0, 180.0))),
        ["debug trigger: circle at (1.00, 2.00) radius 3.00"]
    );
}
