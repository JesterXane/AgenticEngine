//! First-person helpers in the simulation (track G, M5 steps 3 and 4 in
//! `docs/design/g-controls-fpview.md`; `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2, M5, M6
//! rest, M7, M9 and M13": N direction views chosen by the game, the eye pose with helpers, the
//! game doing the walking).
//!
//! Angles on the floor plan: x right, y forward (the render's depth), z up. A heading or yaw of 0
//! points along +y and positive turns toward +x (clockwise seen from above).
//!
//! Written before the code; not yet run.

use engine_core::first_person::{DirectionView, direction_view, direction_view_at};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn view(index: u32, mirrored: bool) -> DirectionView {
    DirectionView { index, mirrored }
}

// Step 3: direction views.

#[test]
fn a_node_facing_the_eye_shows_view_0() {
    // The eye looks along +y; the node heads back toward it, along -y.
    assert_eq!(direction_view(PI, 0.0, 8, false), view(0, false));
    // The same after both turn together.
    assert_eq!(direction_view(PI + 0.7, 0.7, 8, false), view(0, false));
}

#[test]
fn views_go_round_clockwise_from_facing_the_eye() {
    // At the relative angle itself: 0 faces the eye, a quarter turn on is view N / 4.
    for i in 0..4 {
        let a = i as f64 * FRAC_PI_2;
        assert_eq!(direction_view_at(a, 4, false), view(i, false), "{a}");
    }
    // A node heading the same way as the eye shows its back: view N / 2.
    assert_eq!(direction_view(0.0, 0.0, 4, false), view(2, false));
    assert_eq!(direction_view(0.3, 0.3, 8, false), view(4, false));
    // Heading toward -x while the eye looks along +y: a quarter turn clockwise from facing it.
    assert_eq!(direction_view(-FRAC_PI_2, 0.0, 4, false), view(1, false));
}

#[test]
fn each_view_covers_the_angles_nearest_it() {
    // Four views: 0 covers a quarter turn centred on facing the eye.
    for a in [-0.7, -0.1, 0.0, 0.1, 0.7] {
        assert_eq!(direction_view_at(a, 4, false), view(0, false), "{a}");
    }
    for a in [0.8, FRAC_PI_2, 2.3] {
        assert_eq!(direction_view_at(a, 4, false), view(1, false), "{a}");
    }
    // Angles wrap.
    assert_eq!(direction_view_at(2.0 * PI + 0.1, 4, false), view(0, false));
    assert_eq!(direction_view_at(-FRAC_PI_2, 4, false), view(3, false));
}

#[test]
fn an_angle_on_an_edge_goes_to_the_next_view_clockwise() {
    // Exactly halfway between views 0 and 1 of four.
    assert_eq!(direction_view_at(FRAC_PI_4, 4, false), view(1, false));
    // And between the last view and view 0, it goes round to 0.
    assert_eq!(direction_view_at(-FRAC_PI_4, 4, false), view(0, false));
}

#[test]
fn mirroring_draws_the_far_side_s_views_from_the_near_side_s() {
    // Eight views, mirrored: views 5, 6 and 7 are 3, 2 and 1 flipped; 0 and 4 are as they are.
    let expected = [
        view(0, false),
        view(1, false),
        view(2, false),
        view(3, false),
        view(4, false),
        view(3, true),
        view(2, true),
        view(1, true),
    ];
    for (i, want) in expected.iter().enumerate() {
        let a = i as f64 * PI / 4.0;
        assert_eq!(direction_view_at(a, 8, true), *want, "view {i}");
    }
    // Four views, mirrored: 3 is 1 flipped.
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 4, true), view(1, true));
    assert_eq!(direction_view_at(FRAC_PI_2, 4, true), view(1, false));
}

#[test]
fn one_view_mirrors_by_which_way_the_node_faces() {
    // One painted view, facing one way across the screen; the other way is it flipped.
    assert_eq!(direction_view_at(FRAC_PI_2, 1, true), view(0, false));
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 1, true), view(0, true));
    // Facing the eye or away exactly, it is as painted.
    assert_eq!(direction_view_at(0.0, 1, true), view(0, false));
    assert_eq!(direction_view_at(PI, 1, true), view(0, false));
    // Without mirroring, one view is always view 0 as it is.
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 1, false), view(0, false));
}

#[test]
fn no_views_or_a_bad_angle_gives_view_0() {
    assert_eq!(direction_view_at(1.0, 0, true), view(0, false));
    assert_eq!(direction_view_at(f64::NAN, 8, true), view(0, false));
    assert_eq!(direction_view(f64::INFINITY, 0.0, 8, false), view(0, false));
}
