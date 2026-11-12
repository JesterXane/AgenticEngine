//! M10 step 2 (`docs/design/g-aim-assist.md`; `DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist", Q3: candidates behind cover are left out, by a cast against `Solids` with the
//! shot's mask). `mark_hidden` casts from the eye to each candidate's aim point and marks the
//! ones a solid on the mask blocks.
//!
//! Written before the code; not run yet.

use engine_core::aim_assist::AimCandidate;
use engine_core::vec::{IVec2, Vec3};
use engine_physics::{Aabb, HeightSpan, SolidBox, Solids, mark_hidden};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SHOTS: u32 = 1 << 0;
const WALKING: u32 = 1 << 1;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn solid(x: i32, y: i32, w: i32, h: i32, layer: u32, height: Option<HeightSpan>) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer,
        height,
    }
}

/// The eye at head height, 16 units up, at the origin.
const EYE: Vec3 = Vec3::new(0.0, 0.0, 16.0);

fn deer(key: u32, x: f64) -> AimCandidate<u32> {
    AimCandidate::new(key, v(x, 100.0, 10.0), 6.0)
}

#[test]
fn a_tree_between_the_eye_and_a_deer_hides_it() {
    // A trunk 4 wide at y = 50, every height, in front of deer 1 only.
    let solids = Solids::new(vec![solid(-2, 48, 4, 4, SHOTS, None)], None, 16);
    let mut list = [deer(1, 0.0), deer(2, 40.0)];
    mark_hidden(&solids, EYE, &mut list, SHOTS);
    assert!(!list[0].visible, "behind the tree");
    assert!(list[1].visible, "clear of it");
}

#[test]
fn a_low_fence_under_the_line_does_not() {
    // A fence across the whole field at y = 50, 0 to 5 high: the line from 16 up to 10 up
    // passes over it at about 13.
    let fence = solid(-200, 49, 400, 2, SHOTS, Some(HeightSpan::new(0, 5)));
    let solids = Solids::new(vec![fence], None, 16);
    let mut list = [deer(1, 0.0), deer(2, 40.0)];
    mark_hidden(&solids, EYE, &mut list, SHOTS);
    assert!(list.iter().all(|c| c.visible));
    // A tall one, 0 to 20, hides both.
    let wall = solid(-200, 49, 400, 2, SHOTS, Some(HeightSpan::new(0, 20)));
    let solids = Solids::new(vec![wall], None, 16);
    mark_hidden(&solids, EYE, &mut list, SHOTS);
    assert!(list.iter().all(|c| !c.visible));
}

#[test]
fn only_solids_on_the_shots_mask_hide() {
    // Brush that stops walking but not shots.
    let solids = Solids::new(vec![solid(-2, 48, 4, 4, WALKING, None)], None, 16);
    let mut list = [deer(1, 0.0)];
    mark_hidden(&solids, EYE, &mut list, SHOTS);
    assert!(list[0].visible);
    mark_hidden(&solids, EYE, &mut list, SHOTS | WALKING);
    assert!(!list[0].visible);
}

#[test]
fn marking_never_unhides_and_leaves_the_rest_alone() {
    let solids = Solids::new(Vec::new(), None, 16);
    let hidden = AimCandidate {
        visible: false,
        ..deer(1, 0.0)
    };
    let mut list = [hidden, deer(2, 40.0)];
    let before = list;
    mark_hidden(&solids, EYE, &mut list, SHOTS);
    assert_eq!(list, before);
}
