//! Track B2b, dropping through one-way platforms (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and
//! B5" and "the plan"): standing on ground that is all one-way, down (`climb` of 0.5 or more) with a
//! jump press drops through instead of jumping; on any two-way ground it is a jump as before.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids};
use engine_platformer::{Body, Controls, Event, Powers, Tuning, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn tuning() -> Tuning {
    read_tuning(include_str!("data/movement.toml")).unwrap()
}

const DT: f64 = 1.0 / 60.0;

fn solid(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A floor at y 1000, and a one-way ledge from x 0 to 400 with its top at y 800.
fn room() -> Solids {
    let mut solids = Solids::new(vec![solid(-2000, 1000, 6000, 100)], None, 64);
    let ledge = solids.add_box(solid(0, 800, 400, 20));
    solids.set_one_way(ledge, true);
    solids
}

/// A body standing at x `x` with its feet at `feet`, settled.
fn standing(x: f64, feet: f64, solids: &Solids) -> Body {
    let mut body = Body::new((x, feet - 120.0), (56.0, 120.0));
    for _ in 0..5 {
        body.step(&Controls::default(), Powers::default(), &tuning(), solids, DT);
    }
    assert!(body.on_ground);
    body
}

fn feet(body: &Body) -> f64 {
    body.pos().1 + 120.0
}

const DOWN_JUMP: Controls = Controls {
    run: 0.0,
    jump_pressed: true,
    jump_held: true,
    dash_pressed: false,
    climb: 1.0,
};

#[test]
fn down_and_jump_on_a_one_way_ledge_drops_through() {
    let solids = room();
    let mut body = standing(100.0, 800.0, &solids);
    let first = body.step(&DOWN_JUMP, Powers::default(), &tuning(), &solids, DT);
    assert!(!first.contains(&Event::Jumped), "a drop, not a jump: {first:?}");
    for _ in 0..90 {
        body.step(&Controls::default(), Powers::default(), &tuning(), &solids, DT);
    }
    assert_eq!(feet(&body), 1000.0, "down on the floor");
    assert!(body.on_ground && !body.actor.drop_through, "the drop is over");
}

#[test]
fn down_and_jump_on_two_way_ground_is_a_jump() {
    let solids = room();
    let mut body = standing(-500.0, 1000.0, &solids);
    let first = body.step(&DOWN_JUMP, Powers::default(), &tuning(), &solids, DT);
    assert!(first.contains(&Event::Jumped), "{first:?}");
}

#[test]
fn a_jump_without_down_on_the_ledge_is_a_jump() {
    let solids = room();
    let mut body = standing(100.0, 800.0, &solids);
    let c = Controls {
        climb: 0.2,
        ..DOWN_JUMP
    };
    let first = body.step(&c, Powers::default(), &tuning(), &solids, DT);
    assert!(first.contains(&Event::Jumped), "{first:?}");
}

#[test]
fn a_jump_from_below_lands_on_the_ledge() {
    let solids = room();
    let mut body = standing(100.0, 1000.0, &solids);
    let jump = Controls {
        jump_pressed: true,
        jump_held: true,
        ..Controls::default()
    };
    body.step(&jump, Powers::default(), &tuning(), &solids, DT);
    let held = Controls {
        jump_held: true,
        ..Controls::default()
    };
    for _ in 0..120 {
        body.step(&held, Powers::default(), &tuning(), &solids, DT);
    }
    assert_eq!(feet(&body), 800.0, "up through it, and down onto it");
}

/// The replay: up through the ledge onto it, then down through it, hashed every 10 steps.
/// Recorded on its first run (2026-11-30).
#[test]
fn up_and_down_through_the_ledge_replays() {
    const GOLDEN: u64 = 0xb845_65da_85e1_a6ec;
    let solids = room();
    let mut body = standing(100.0, 1000.0, &solids);
    let mut hasher = StateHasher::new();
    for step in 0..240 {
        let c = match step {
            0 => Controls {
                jump_pressed: true,
                jump_held: true,
                ..Controls::default()
            },
            1..=100 => Controls {
                jump_held: true,
                ..Controls::default()
            },
            140 => DOWN_JUMP,
            _ => Controls::default(),
        };
        body.step(&c, Powers::default(), &tuning(), &solids, DT);
        if step == 139 {
            assert_eq!(feet(&body), 800.0, "on the ledge before the drop");
        }
        if step % 10 == 9 {
            body.actor.hash_state(&mut hasher);
        }
    }
    assert_eq!(feet(&body), 1000.0, "on the floor at the end");
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
