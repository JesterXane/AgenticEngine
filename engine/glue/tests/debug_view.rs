//! Physics as the debug overlay's plain shapes (track A step 2; `DECISIONS.md`, 2026-11-17,
//! "Track A step 2"): solid boxes, solid tiles, slope tiles, ground lines and actors.

#![cfg(feature = "debug-view")]

use engine_core::vec::IVec2;
use engine_glue::debug_shapes;
use engine_physics::{Aabb, Actor, GroundLine, SlopeTile, SolidBox, Solids, TileMap};
use engine_render::debug::{DebugKind, DebugShape};
use engine_render::scene::Rect;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn every_kind_of_solid_and_each_actor_becomes_its_shape_in_order() {
    let mut map = TileMap::new(v(100, 0), v(16, 16), 3, 2, 1);
    map.set(0, 1, true);
    map.set_slope(1, 1, SlopeTile::Rise45);
    let boxes = vec![SolidBox {
        aabb: Aabb::new(v(0, 40), v(64, 8)),
        layer: 1,
        height: None,
    }];
    let solids = Solids::new(boxes, Some(map), 64).with_lines(vec![GroundLine::new(
        vec![v(0, 80), v(30, 70), v(60, 70)],
        1,
    )]);
    let wanderer = Actor::new(v(10, 8), v(12, 32), 1, u32::MAX);

    let shapes = debug_shapes(&solids, [wanderer.aabb()]);
    assert_eq!(
        shapes,
        [
            DebugShape::Box {
                kind: DebugKind::Solid,
                rect: rect(0.0, 40.0, 64.0, 8.0),
            },
            DebugShape::Box {
                kind: DebugKind::Tile,
                rect: rect(100.0, 16.0, 16.0, 16.0),
            },
            DebugShape::Polygon {
                kind: DebugKind::Slope,
                points: vec![(116.0, 32.0), (116.0, 32.0), (132.0, 16.0), (132.0, 32.0)],
            },
            DebugShape::Line {
                kind: DebugKind::GroundLine,
                from: (0.0, 80.0),
                to: (30.0, 70.0),
            },
            DebugShape::Line {
                kind: DebugKind::GroundLine,
                from: (30.0, 70.0),
                to: (60.0, 70.0),
            },
            DebugShape::Box {
                kind: DebugKind::Actor,
                rect: rect(10.0, 8.0, 12.0, 32.0),
            },
        ]
    );
}

#[test]
fn empty_physics_shows_nothing() {
    let solids = Solids::new(Vec::new(), None, 64);
    assert!(debug_shapes(&solids, []).is_empty());
}

#[test]
fn removed_and_disabled_boxes_are_not_drawn() {
    // Track B1a: only the boxes that block are shown.
    let solid = |x| SolidBox {
        aabb: Aabb::new(v(x, 0), v(8, 8)),
        layer: 1,
        height: None,
    };
    let mut solids = Solids::new(vec![solid(0)], None, 64);
    let gone = solids.add_box(solid(20));
    let off = solids.add_box(solid(40));
    solids.add_box(solid(60));
    solids.remove_box(gone);
    solids.set_enabled(off, false);
    let drawn: Vec<f64> = debug_shapes(&solids, [])
        .iter()
        .map(|s| match s {
            DebugShape::Box { rect, .. } => rect.x,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(drawn, [0.0, 60.0]);
}

#[test]
fn each_live_enabled_trigger_is_drawn_as_its_shape() {
    // Track B4c: boxes, circles and polygons, in slot order; a disabled trigger is left out.
    use engine_physics::{Circle, ConvexPolygon, Trigger, TriggerShape, Triggers};
    let mut triggers = Triggers::new();
    let area = |shape| Trigger { shape, mask: 1 };
    triggers.add(area(TriggerShape::Box(Aabb::new(v(0, 0), v(20, 10)))));
    let off = triggers.add(area(TriggerShape::Box(Aabb::new(v(50, 0), v(5, 5)))));
    triggers.add(area(TriggerShape::Circle(Circle::new(v(5, 6), 7).unwrap())));
    let corners = vec![v(0, 0), v(10, 0), v(0, 10)];
    triggers.add(area(TriggerShape::Polygon(
        ConvexPolygon::new(corners).unwrap(),
    )));
    triggers.set_enabled(off, false);
    assert_eq!(
        engine_glue::trigger_shapes(&triggers),
        [
            DebugShape::Box {
                kind: DebugKind::Trigger,
                rect: rect(0.0, 0.0, 20.0, 10.0),
            },
            DebugShape::Circle {
                kind: DebugKind::Trigger,
                centre: (5.0, 6.0),
                radius: 7.0,
            },
            DebugShape::Polygon {
                kind: DebugKind::Trigger,
                points: vec![(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)],
            },
        ]
    );
}
