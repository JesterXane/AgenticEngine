//! Track B4a, trigger shapes (`DECISIONS.md`, 2026-11-17, "Track B4a, trigger shapes"): boxes,
//! circles and convex polygons in whole units, tested exactly against actors' boxes; a box is
//! inside only where they share area (touching doesn't count), and polygons are checked convex.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Circle, ConvexPolygon, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(v(x, y), v(w, h))
}

#[test]
fn a_box_trigger_shares_area_as_solids_do() {
    let exit = TriggerShape::Box(b(0, 0, 10, 10));
    assert!(exit.overlaps(&b(8, 8, 4, 4)));
    assert!(!exit.overlaps(&b(10, 0, 4, 4)), "touching an edge");
    assert!(exit.overlaps(&b(5, 5, 0, 0)), "a point strictly inside");
    assert!(!exit.overlaps(&b(0, 5, 0, 0)), "a point on the edge");
}

#[test]
fn a_circle_reaches_a_box_whose_nearest_point_is_inside_its_rim() {
    let glow = TriggerShape::Circle(Circle::new(v(0, 0), 10).unwrap());
    assert!(glow.overlaps(&b(8, -2, 4, 4)), "8 from the centre");
    assert!(!glow.overlaps(&b(10, -2, 4, 4)), "touching the rim");
    assert!(glow.overlaps(&b(7, 7, 3, 3)), "a corner 98 squared away");
    assert!(!glow.overlaps(&b(8, 8, 2, 2)), "a corner 128 squared away");
    assert!(
        glow.overlaps(&b(-50, -50, 100, 100)),
        "a box around the whole circle"
    );
    assert!(glow.overlaps(&b(3, 4, 0, 0)), "a point 5 from the centre");
    assert!(!glow.overlaps(&b(6, 8, 0, 0)), "a point on the rim");
}

#[test]
fn a_circle_of_no_radius_holds_nothing_and_a_negative_one_is_an_error() {
    let dot = TriggerShape::Circle(Circle::new(v(0, 0), 0).unwrap());
    assert!(!dot.overlaps(&b(-5, -5, 10, 10)));
    assert!(Circle::new(v(0, 0), -1).is_err());
}

fn triangle(clockwise: bool) -> TriggerShape {
    let mut corners = vec![v(0, 0), v(20, 0), v(0, 20)];
    if clockwise {
        corners.reverse();
    }
    TriggerShape::Polygon(ConvexPolygon::new(corners).unwrap())
}

#[test]
fn a_polygon_shares_area_with_a_box_on_every_axis() {
    for clockwise in [false, true] {
        let ramp = triangle(clockwise);
        assert!(ramp.overlaps(&b(2, 2, 2, 2)), "inside");
        assert!(ramp.overlaps(&b(9, 9, 4, 4)), "across the long side");
        assert!(
            !ramp.overlaps(&b(10, 10, 4, 4)),
            "touching the long side at a corner"
        );
        assert!(!ramp.overlaps(&b(-5, 0, 5, 5)), "touching the upright side");
        assert!(!ramp.overlaps(&b(30, 30, 5, 5)), "far off");
        assert!(ramp.overlaps(&b(-10, -10, 50, 50)), "a box around it");
        assert!(ramp.overlaps(&b(5, 5, 0, 0)), "a point inside");
        assert!(!ramp.overlaps(&b(10, 10, 0, 0)), "a point on the long side");
    }
}

#[test]
fn a_polygon_must_be_convex_with_three_corners_not_in_a_line() {
    let bad = [
        vec![v(0, 0), v(10, 0)],
        vec![v(0, 0), v(5, 5), v(10, 10)],
        // A chevron: one corner turns the other way.
        vec![v(0, 0), v(10, 5), v(20, 0), v(10, 20)],
        // A five-pointed star drawn in one stroke: every turn the same way, but it winds twice.
        vec![v(0, -10), v(6, 8), v(-10, -3), v(10, -3), v(-6, 8)],
    ];
    for corners in bad {
        assert!(ConvexPolygon::new(corners.clone()).is_err(), "{corners:?}");
    }
    // Corners in a line along a side are allowed.
    assert!(ConvexPolygon::new(vec![v(0, 0), v(5, 0), v(10, 0), v(0, 10)]).is_ok());
}

#[test]
fn each_shape_gives_its_bounds() {
    assert_eq!(TriggerShape::Box(b(1, 2, 3, 4)).bounds(), b(1, 2, 3, 4));
    let glow = TriggerShape::Circle(Circle::new(v(5, -5), 3).unwrap());
    assert_eq!(glow.bounds(), b(2, -8, 6, 6));
    assert_eq!(triangle(false).bounds(), b(0, 0, 20, 20));
}

#[test]
fn huge_coordinates_are_tested_without_overflow() {
    let far = TriggerShape::Circle(Circle::new(v(i32::MAX - 10, 0), 1_000_000_000).unwrap());
    assert!(far.overlaps(&b(i32::MAX - 20, -5, 10, 10)));
    let wide = ConvexPolygon::new(vec![
        v(-2_000_000_000, -2_000_000_000),
        v(2_000_000_000, -2_000_000_000),
        v(0, 2_000_000_000),
    ])
    .unwrap();
    assert!(TriggerShape::Polygon(wide).overlaps(&b(0, 0, 1, 1)));
}
