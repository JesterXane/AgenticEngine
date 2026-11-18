//! The split API (track C step 2; `DECISIONS.md`, 2026-11-18, "Track C step 2, the controller in
//! the glue"): the controller's state, `Motion`, steps an actor held elsewhere (the glue's `Body`)
//! exactly as `Body` steps its own.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, Solids};
use engine_platformer::{Body, Controls, Motion, Powers, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");
const DT: f64 = 1.0 / 60.0;

fn yard() -> Solids {
    let solid = |x: i32, y: i32, w: i32, h: i32| SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    };
    Solids::new(
        vec![solid(-2000, 1000, 6000, 100), solid(600, -2000, 100, 3000)],
        None,
        64,
    )
}

/// A scripted run: right, jumps, a wall cling and leap, a dash, a glide.
fn controls(step: usize) -> Controls {
    Controls {
        run: if (60..140).contains(&step) {
            1.0
        } else if step >= 200 {
            -1.0
        } else {
            0.3
        },
        jump_pressed: [10, 70, 100, 130, 160].contains(&step),
        jump_held: step % 50 < 30,
        dash_pressed: step == 220,
        climb: 0.0,
    }
}

#[test]
fn motion_steps_a_separate_actor_exactly_as_body_does() {
    let solids = yard();
    let t = read_tuning(TUNING).unwrap();
    let mut body = Body::new((0.0, 880.0), (56.0, 120.0));
    let mut actor = Actor::new(IVec2::new(0, 880), IVec2::new(56, 120), 1, u32::MAX);
    let mut motion = Motion::new();
    for step in 0..300 {
        let c = controls(step);
        let a = body.step(&c, Powers::ALL, &t, &solids, DT);
        let b = motion.step(&mut actor, &c, Powers::ALL, &t, &solids, DT);
        assert_eq!(a, b, "events at step {step}");
        assert_eq!(body.actor, actor, "the actor at step {step}");
        assert_eq!(body.motion, motion, "the state at step {step}");
    }
    // Body still reads its state's fields directly, as lanternfold does.
    assert_eq!(body.vel, motion.vel);
    assert_eq!(body.facing, motion.facing);
}
