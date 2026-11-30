//! Track B5b, surfaces in the controller (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and
//! "the plan"): a no-cling wall can't be clung to; a wall shorter than `cling_min_height` can't
//! either; slippery ground keeps only `slippery_grip` of the ground acceleration; touching a hazard
//! gives a `Hazard` event naming it, for the game to hurt.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, SolidHandle, SolidRef, Solids, Surface};
use engine_platformer::{Body, Controls, Event, Powers, Tuning, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");
const DT: f64 = 1.0 / 60.0;

fn tuning(extra: &str) -> Tuning {
    read_tuning(&format!("{TUNING}\n{extra}\n")).unwrap()
}

fn solid(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A floor at y 1000, and `more` added by handle.
fn room(more: &[SolidBox]) -> (Solids, Vec<SolidHandle>) {
    let mut solids = Solids::new(vec![solid(-2000, 1000, 6000, 100)], None, 64);
    let handles = more.iter().map(|b| solids.add_box(*b)).collect();
    (solids, handles)
}

const WALL_JUMP: Powers = Powers {
    double_jump: false,
    wall_jump: true,
    dash: false,
    glide: false,
};

/// A body in the air beside a wall at x 300, falling, pressing right; whether it clung.
fn clings(solids: &Solids, t: &Tuning) -> bool {
    let mut body = Body::new((244.0, 500.0), (56.0, 120.0));
    let c = Controls {
        run: 1.0,
        ..Controls::default()
    };
    // Two steps: barely fallen, so a wall's cover is what it was at the start.
    (0..2).any(|_| {
        body.step(&c, WALL_JUMP, t, solids, DT)
            .iter()
            .any(|e| matches!(e, Event::Clung(_)))
    })
}

#[test]
fn a_no_cling_wall_cant_be_clung_to() {
    let t = tuning("");
    let (solids, _) = room(&[solid(300, 0, 100, 1000)]);
    assert!(clings(&solids, &t));
    let (mut solids, h) = room(&[solid(300, 0, 100, 1000)]);
    solids.set_surface(h[0], Surface::NO_CLING);
    assert!(!clings(&solids, &t));
}

#[test]
fn a_wall_too_short_cant_be_clung_to() {
    // A wall covering 40 of the body's 120 units (its top at 580, the body's feet at 620).
    let (solids, _) = room(&[solid(300, 580, 100, 420)]);
    assert!(clings(&solids, &tuning("")), "no minimum by default");
    assert!(!clings(&solids, &tuning("cling_min_height = 60")));
    assert!(clings(&solids, &tuning("cling_min_height = 30")));
}

/// Running right from standing on `ice` for `steps`; the speed reached.
fn speed_after(slippery: bool, grip: &str, steps: usize) -> f64 {
    let (mut solids, _) = room(&[]);
    let ice = solids.add_box(solid(-500, 990, 2000, 10));
    if slippery {
        solids.set_surface(ice, Surface::SLIPPERY);
    }
    let t = tuning(grip);
    let mut body = Body::new((0.0, 870.0), (56.0, 120.0));
    for _ in 0..5 {
        body.step(&Controls::default(), Powers::default(), &t, &solids, DT);
    }
    let c = Controls {
        run: 1.0,
        ..Controls::default()
    };
    for _ in 0..steps {
        body.step(&c, Powers::default(), &t, &solids, DT);
    }
    body.vel.0
}

#[test]
fn slippery_ground_keeps_only_its_grip() {
    let full = speed_after(false, "slippery_grip = 0.1", 2);
    assert_eq!(
        speed_after(true, "", 2),
        full,
        "a grip of 1 by default: no change"
    );
    let slip = speed_after(true, "slippery_grip = 0.1", 2);
    assert!((slip - full * 0.1).abs() < 1e-9, "{slip} against {full}");
}

#[test]
fn touching_a_hazard_names_it() {
    let (mut solids, h) = room(&[solid(-500, 990, 2000, 10)]);
    solids.set_surface(h[0], Surface::HAZARD);
    let t = tuning("");
    let mut body = Body::new((0.0, 870.0), (56.0, 120.0));
    let events = body.step(&Controls::default(), Powers::default(), &t, &solids, DT);
    assert!(
        events.contains(&Event::Hazard(SolidRef::Box(h[0].id()))),
        "{events:?}"
    );
    // A safe floor gives none.
    let (solids, _) = room(&[]);
    let mut body = Body::new((0.0, 880.0), (56.0, 120.0));
    let events = body.step(&Controls::default(), Powers::default(), &t, &solids, DT);
    assert!(!events.iter().any(|e| matches!(e, Event::Hazard(_))));
}

/// The replay: across slippery ground, then a cling on a wall tall enough and none on a no-cling
/// one, hashed every 10 steps. Recorded on its first run (2026-11-30).
#[test]
fn the_surfaces_replay() {
    const GOLDEN: u64 = 0x9258_55af_1744_1f93;
    let (mut solids, h) = room(&[solid(600, 0, 50, 1000), solid(-700, 0, 50, 1000)]);
    // The floor itself slippery (a separate ice box would be a step at each edge).
    let floor = solids.handle(engine_physics::SolidId(0)).unwrap();
    solids.set_surface(floor, Surface::SLIPPERY);
    solids.set_surface(h[1], Surface::NO_CLING);
    let t = tuning("slippery_grip = 0.2\ncling_min_height = 60");
    let mut body = Body::new((0.0, 880.0), (56.0, 120.0));
    let mut hasher = StateHasher::new();
    let mut clung = Vec::new();
    for step in 0..400 {
        let right = step < 150;
        let c = Controls {
            run: if right { 1.0 } else { -1.0 },
            jump_pressed: step == 60 || step == 300,
            jump_held: (60..90).contains(&step) || (300..330).contains(&step),
            ..Controls::default()
        };
        for e in body.step(&c, WALL_JUMP, &t, &solids, DT) {
            if let Event::Clung(side) = e {
                clung.push(side);
            }
        }
        if step % 10 == 9 {
            body.actor.hash_state(&mut hasher);
        }
    }
    assert_eq!(clung, vec![1.0], "clung on the right wall only");
    assert_eq!(body.pos().0, -650.0, "it did reach the left wall");
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
