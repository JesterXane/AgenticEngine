//! Track C step 5, the arc preview (`DECISIONS.md`, 2026-11-18, "Track C step 5, the arc
//! preview"): from where the body stands, facing its way at full run, the held jump, a tap jump
//! and (if learned) a double jump at the held jump's peak, each traced by stepping a copy of the
//! real controller until it lands or hits a solid.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids};
use engine_platformer::{ArcKind, Body, Controls, Powers, Tuning, preview, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");
const DT: f64 = 1.0 / 60.0;

fn tuning() -> Tuning {
    read_tuning(TUNING).unwrap()
}

fn solid(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A body standing on a floor at y 1000, settled; `wall` puts a tall wall at that x.
fn standing(wall: Option<i32>) -> (Body, Solids) {
    let mut boxes = vec![solid(-3000, 1000, 8000, 100)];
    if let Some(x) = wall {
        boxes.push(solid(x, -2000, 100, 3000));
    }
    let solids = Solids::new(boxes, None, 64);
    let mut body = Body::new((0.0, 880.0), (56.0, 120.0));
    for _ in 0..5 {
        body.step(
            &Controls::default(),
            Powers::default(),
            &tuning(),
            &solids,
            DT,
        );
    }
    assert!(body.on_ground);
    (body, solids)
}

fn peak(points: &[(f64, f64)]) -> f64 {
    points.iter().map(|p| p.1).fold(f64::MAX, f64::min)
}

#[test]
fn the_held_and_tap_jumps_are_traced_from_the_feet_to_the_landing() {
    let (body, solids) = standing(None);
    let arcs = preview(
        &body.motion,
        &body.actor,
        Powers::default(),
        &tuning(),
        &solids,
    );
    let kinds: Vec<ArcKind> = arcs.iter().map(|a| a.kind).collect();
    assert_eq!(
        kinds,
        vec![ArcKind::Held, ArcKind::Tap],
        "no double jump without it"
    );
    let (held, tap) = (&arcs[0], &arcs[1]);
    assert_eq!(held.points[0], (28.0, 1000.0), "from the feet");
    assert!(held.landed && tap.landed);
    // The held jump rises what play rises at 60 steps a second: 257.6 of the tuning's 270.
    assert!(
        (1000.0 - peak(&held.points) - 257.6).abs() < 1.0,
        "{}",
        peak(&held.points)
    );
    assert!(peak(&tap.points) > peak(&held.points), "a tap rises less");
    let end = held.points.last().unwrap();
    assert_eq!(end.1, 1000.0, "down on the floor");
    assert!(end.0 > 200.0, "carried forward at the run: {}", end.0);
}

#[test]
fn a_double_jump_is_shown_once_learned_and_rises_past_the_held_jump() {
    let (body, solids) = standing(None);
    let powers = Powers {
        double_jump: true,
        ..Powers::default()
    };
    let arcs = preview(&body.motion, &body.actor, powers, &tuning(), &solids);
    let double = arcs.iter().find(|a| a.kind == ArcKind::Double).unwrap();
    let held = arcs.iter().find(|a| a.kind == ArcKind::Held).unwrap();
    assert!(peak(&double.points) < peak(&held.points) - 100.0);
    assert!(double.landed);
}

#[test]
fn a_wall_ahead_ends_the_arc_where_it_is_hit() {
    let (body, solids) = standing(Some(150));
    let arcs = preview(
        &body.motion,
        &body.actor,
        Powers::default(),
        &tuning(),
        &solids,
    );
    let held = &arcs[0];
    assert!(!held.landed, "it hit the wall");
    let end = held.points.last().unwrap();
    assert!(
        (end.0 - (150.0 - 28.0)).abs() < 1.0,
        "stopped against it: {}",
        end.0
    );
}

#[test]
fn nothing_is_previewed_in_the_air_and_the_body_is_left_alone() {
    let (mut body, solids) = standing(None);
    let before = body.clone();
    preview(&body.motion, &body.actor, Powers::ALL, &tuning(), &solids);
    assert_eq!(body, before, "a copy was stepped, not the body");
    let jump = Controls {
        jump_pressed: true,
        jump_held: true,
        ..Controls::default()
    };
    body.step(&jump, Powers::default(), &tuning(), &solids, DT);
    body.step(&jump, Powers::default(), &tuning(), &solids, DT);
    assert!(preview(&body.motion, &body.actor, Powers::ALL, &tuning(), &solids).is_empty());
}
