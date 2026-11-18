//! Track H step 1, shape against shape (`DECISIONS.md`, 2026-11-18, "Track H step 1: the shape
//! file, layer names and overlap"): `TriggerShape::intersects` tests boxes, circles and convex
//! polygons against each other in whole world units, exactly, with the trigger shapes' rule: two
//! shapes meet only where they share area (touching an edge, rim or corner doesn't count, and a
//! shape of no size counts only strictly inside the other).

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Circle, ConvexPolygon, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

fn bx(x: i32, y: i32, w: i32, h: i32) -> TriggerShape {
    TriggerShape::Box(Aabb::new(v(x, y), v(w, h)))
}

fn ci(x: i32, y: i32, r: i32) -> TriggerShape {
    TriggerShape::Circle(Circle::new(v(x, y), r).unwrap())
}

fn poly(corners: &[(i32, i32)]) -> TriggerShape {
    TriggerShape::Polygon(
        ConvexPolygon::new(corners.iter().map(|&(x, y)| v(x, y)).collect()).unwrap(),
    )
}

/// Asserts `a` and `b` meet as `meet` says, both ways round.
fn both(a: &TriggerShape, b: &TriggerShape, meet: bool, what: &str) {
    assert_eq!(a.intersects(b), meet, "{what}: {a:?} with {b:?}");
    assert_eq!(b.intersects(a), meet, "{what}, swapped: {b:?} with {a:?}");
}

#[test]
fn a_box_meets_any_shape_as_it_meets_an_actors_box() {
    let shell = bx(0, 0, 10, 10);
    both(&shell, &bx(8, 8, 4, 4), true, "boxes sharing area");
    both(&shell, &bx(10, 0, 4, 4), false, "boxes touching an edge");
    both(&shell, &ci(14, 5, 5), true, "a circle reaching in");
    both(&shell, &ci(15, 5, 5), false, "a circle touching the side");
    both(
        &shell,
        &poly(&[(8, 5), (14, 0), (14, 10)]),
        true,
        "a triangle's tip inside",
    );
    both(
        &shell,
        &poly(&[(10, 5), (14, 0), (14, 10)]),
        false,
        "a triangle's tip on the side",
    );
}

#[test]
fn circles_meet_when_their_centres_are_nearer_than_their_radii() {
    let a = ci(0, 0, 5);
    both(&a, &ci(9, 0, 5), true, "9 apart, radii 10");
    both(&a, &ci(10, 0, 5), false, "touching rims");
    both(&a, &ci(6, 8, 6), true, "10 apart, radii 11");
    both(&a, &ci(3, 0, 0), true, "a point inside");
    both(&a, &ci(3, 4, 0), false, "a point on the rim");
    both(&ci(0, 0, 0), &ci(0, 0, 0), false, "two points");
}

#[test]
fn polygons_meet_unless_an_axis_separates_them() {
    let wedge = poly(&[(0, 0), (10, 0), (0, 10)]);
    both(
        &wedge,
        &poly(&[(4, 4), (12, 4), (4, 12)]),
        true,
        "overlapping wedges",
    );
    both(
        &wedge,
        &poly(&[(6, 6), (12, 6), (6, 12)]),
        false,
        "separated across the slanted side",
    );
    both(
        &wedge,
        &poly(&[(5, 5), (12, 5), (5, 12)]),
        false,
        "a corner on the slanted side",
    );
    both(
        &wedge,
        &poly(&[(10, 0), (20, 0), (10, 10)]),
        false,
        "sharing one corner",
    );
    both(
        &wedge,
        &poly(&[(-5, -5), (20, -5), (-5, 20)]),
        true,
        "one inside the other",
    );
}

#[test]
fn a_circle_meets_a_polygon_its_rim_reaches_inside() {
    let wedge = poly(&[(0, 0), (10, 0), (0, 10)]);
    both(&wedge, &ci(2, 2, 1), true, "wholly inside");
    both(
        &wedge,
        &ci(12, 4, 5),
        true,
        "reaching across the slanted side",
    );
    // The slanted side x + y = 10: a centre at (10, 10) is 10 / sqrt(2) (7.07...) from it.
    both(&wedge, &ci(10, 10, 8), true, "nearer than its radius");
    both(&wedge, &ci(10, 10, 7), false, "just short of the side");
    both(&wedge, &ci(-3, -4, 5), false, "touching a corner");
    both(&wedge, &ci(-3, -4, 6), true, "reaching past a corner");
    both(&wedge, &ci(5, -3, 3), false, "touching the bottom side");
    both(&wedge, &ci(-20, -20, 300), true, "around the whole polygon");
    both(&wedge, &ci(2, 2, 0), true, "a point strictly inside");
    both(&wedge, &ci(5, 0, 0), false, "a point on a side");
}
