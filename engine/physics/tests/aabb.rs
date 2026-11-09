//! M8 step 1: integer boxes, where touching edges don't overlap (Meat Grinder's `overlaps`,
//! `src/game.js:559-563`).

use engine_core::state_hash::{StateHasher, state_hash};
use engine_core::vec::IVec2;
use engine_physics::Aabb;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

#[test]
fn the_overlap_truth_table() {
    let a = b(0, 0, 10, 10);
    // (other box, overlaps?)
    let cases = [
        (b(0, 0, 10, 10), true),   // the same box
        (b(5, 5, 10, 10), true),   // corner overlap
        (b(2, 2, 2, 2), true),     // inside
        (b(-5, -5, 20, 20), true), // around
        (b(10, 0, 5, 10), false),  // touching on the right
        (b(-5, 0, 5, 10), false),  // touching on the left
        (b(0, 10, 10, 5), false),  // touching below
        (b(0, -5, 10, 5), false),  // touching above
        (b(10, 10, 5, 5), false),  // touching at a corner
        (b(9, 9, 5, 5), true),     // one unit in at a corner
        (b(11, 0, 5, 10), false),  // apart
        (b(5, 5, 0, 0), true),     // zero size, strictly inside
        (b(0, 5, 0, 3), false),    // zero width on the left edge
        (b(10, 5, 0, 3), false),   // zero width on the right edge
        (b(5, 0, 3, 0), false),    // zero height on the top edge
        (b(5, 5, 0, 20), true),    // zero width crossing it
    ];
    for (i, (other, expected)) in cases.iter().enumerate() {
        assert_eq!(a.overlaps(other), *expected, "case {i}: {other:?}");
        assert_eq!(other.overlaps(&a), *expected, "case {i} swapped");
    }
}

#[test]
fn zero_size_boxes_never_overlap_each_other_at_one_point() {
    assert!(!b(3, 3, 0, 0).overlaps(&b(3, 3, 0, 0)));
}

#[test]
fn overlap_holds_at_the_ends_of_the_i32_range() {
    let big = b(i32::MAX - 10, i32::MAX - 10, 10, 10);
    assert!(big.overlaps(&b(i32::MAX - 1, i32::MAX - 1, 1, 1)));
    assert!(!big.overlaps(&b(i32::MIN, i32::MIN, 10, 10)));
    let low = b(i32::MIN, i32::MIN, 10, 10);
    assert!(low.overlaps(&b(i32::MIN + 9, i32::MIN, 5, 5)));
}

#[test]
fn shifted_moves_the_position_only() {
    let a = b(1, 2, 3, 4).shifted(IVec2::new(10, -20));
    assert_eq!(a, b(11, -18, 3, 4));
    assert_eq!(a.max(), IVec2::new(14, -14));
}

#[test]
#[should_panic(expected = "negative")]
fn a_negative_size_is_refused() {
    let _ = b(0, 0, -1, 4);
}

#[test]
fn aabb_hashes_as_position_then_size() {
    let mut expected = StateHasher::new();
    for v in [1i32, -2, 3, 4] {
        expected.write_bytes(&v.to_le_bytes());
    }
    assert_eq!(state_hash(&b(1, -2, 3, 4)), expected.finish());
}
