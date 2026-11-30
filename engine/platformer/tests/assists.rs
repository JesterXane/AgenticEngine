//! Track B5a, movement assists (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"):
//! corner correction (a rising head nudged sideways past a ceiling's corner, a dash nudged up past a
//! low step) and the ledge climb-up (a jump that just misses a ledge, pressing toward it, climbs
//! on). Each is a tuning value in units, 0 (off) unless the tuning file sets it.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids};
use engine_platformer::{Body, Controls, Powers, Tuning, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");
const DT: f64 = 1.0 / 60.0;

fn tuning(corner: f64, climb: f64) -> Tuning {
    read_tuning(&format!(
        "{TUNING}\ncorner_correction = {corner}\nledge_climb = {climb}\n"
    ))
    .unwrap()
}

fn solid(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A floor at y 1000 and `more`.
fn room(more: Vec<SolidBox>) -> Solids {
    let mut boxes = vec![solid(-2000, 1000, 6000, 100)];
    boxes.extend(more);
    Solids::new(boxes, None, 64)
}

fn standing(x: f64, solids: &Solids, t: &Tuning) -> Body {
    let mut body = Body::new((x, 880.0), (56.0, 120.0));
    for _ in 0..5 {
        body.step(&Controls::default(), Powers::default(), t, solids, DT);
    }
    assert!(body.on_ground);
    body
}

/// `steps` steps of `c`, its presses on the first step only; the highest the box's top reached.
fn run(
    body: &mut Body,
    c: Controls,
    powers: Powers,
    solids: &Solids,
    t: &Tuning,
    steps: usize,
) -> f64 {
    let mut top = body.pos().1;
    for i in 0..steps {
        let mut c = c;
        if i > 0 {
            c.jump_pressed = false;
            c.dash_pressed = false;
        }
        body.step(&c, powers, t, solids, DT);
        top = top.min(body.pos().1);
    }
    top
}

const JUMP: Controls = Controls {
    run: 0.0,
    jump_pressed: true,
    jump_held: true,
    dash_pressed: false,
    climb: 0.0,
};

#[test]
fn the_assists_are_off_unless_the_tuning_sets_them() {
    let t = read_tuning(TUNING).unwrap();
    assert_eq!((t.corner_correction, t.ledge_climb), (0.0, 0.0));
    let t = tuning(8.0, 16.0);
    assert_eq!((t.corner_correction, t.ledge_climb), (8.0, 16.0));
}

/// A ceiling whose corner overlaps the body's right side by 4 units, 120 above its head.
fn ceiling() -> Solids {
    room(vec![solid(152, 700, 300, 60)])
}

#[test]
fn a_head_clipping_a_corner_is_nudged_past_it() {
    let solids = ceiling();
    let off = tuning(0.0, 0.0);
    let mut body = standing(100.0, &solids, &off);
    let top = run(&mut body, JUMP, Powers::default(), &solids, &off, 40);
    assert_eq!(top, 760.0, "off: the head stops at the ceiling");

    let on = tuning(8.0, 0.0);
    let mut body = standing(100.0, &solids, &on);
    let top = run(&mut body, JUMP, Powers::default(), &solids, &on, 40);
    assert!(top < 700.0, "on: past the corner, top {top}");
    assert_eq!(body.pos().0, 96.0, "nudged the 4 units it overlapped");
}

#[test]
fn a_corner_too_deep_is_not_nudged() {
    // Overlapping by 12, more than the 8 allowed.
    let solids = room(vec![solid(144, 700, 300, 60)]);
    let on = tuning(8.0, 0.0);
    let mut body = standing(100.0, &solids, &on);
    let top = run(&mut body, JUMP, Powers::default(), &solids, &on, 40);
    assert_eq!(top, 760.0);
}

#[test]
fn a_dash_is_nudged_up_a_low_step() {
    // A step 6 high from x 300.
    let solids = room(vec![solid(300, 994, 600, 6)]);
    let dash = Powers {
        dash: true,
        ..Powers::default()
    };
    let c = Controls {
        run: 1.0,
        dash_pressed: true,
        ..Controls::default()
    };
    let off = tuning(0.0, 0.0);
    let mut body = standing(100.0, &solids, &off);
    run(&mut body, c, dash, &solids, &off, 12);
    assert_eq!(body.pos().0, 244.0, "off: stopped at the step");

    let on = tuning(8.0, 0.0);
    let mut body = standing(100.0, &solids, &on);
    run(&mut body, c, dash, &solids, &on, 12);
    assert!(body.pos().0 > 300.0, "on: up and over, at {:?}", body.pos());
}

/// A ledge from x 300 whose top, at y 730, is 12 above the jump's best (its feet reach 742).
fn ledge() -> Solids {
    room(vec![solid(300, 730, 600, 270)])
}

#[test]
fn a_jump_just_short_of_a_ledge_climbs_on() {
    let solids = ledge();
    let c = Controls { run: 1.0, ..JUMP };
    let off = tuning(0.0, 0.0);
    let mut body = standing(100.0, &solids, &off);
    run(&mut body, c, Powers::default(), &solids, &off, 90);
    assert_eq!(body.pos().1 + 120.0, 1000.0, "off: back on the floor");

    let on = tuning(0.0, 16.0);
    let mut body = standing(100.0, &solids, &on);
    run(&mut body, c, Powers::default(), &solids, &on, 90);
    assert_eq!(body.pos().1 + 120.0, 730.0, "on: on the ledge");
    assert!(body.pos().0 > 300.0);
}

#[test]
fn not_pressing_toward_the_ledge_doesnt_climb() {
    let solids = ledge();
    let on = tuning(0.0, 16.0);
    let mut body = standing(100.0, &solids, &on);
    // Run at it, then let go before the top of the jump.
    let c = Controls { run: 1.0, ..JUMP };
    run(&mut body, c, Powers::default(), &solids, &on, 8);
    run(&mut body, JUMP, Powers::default(), &solids, &on, 80);
    assert_eq!(body.pos().1 + 120.0, 1000.0);
}

/// The replay: with both assists on, a jump past the ceiling's corner, then a run, and a jump that just misses
/// the ledge and climbs on, hashed every 10 steps. Recorded on its first run (2026-11-30).
#[test]
fn the_assists_replay() {
    const GOLDEN: u64 = 0x914c_bb3e_9635_eabe;
    let solids = room(vec![solid(152, 700, 100, 60), solid(500, 730, 600, 270)]);
    let t = tuning(8.0, 16.0);
    let mut body = standing(100.0, &solids, &t);
    let mut hasher = StateHasher::new();
    for step in 0..200 {
        let c = match step {
            0 => JUMP,
            1..=40 => Controls {
                jump_held: true,
                ..Controls::default()
            },
            90..=129 => Controls {
                run: 1.0,
                ..Controls::default()
            },
            130 => Controls { run: 1.0, ..JUMP },
            131..=200 => Controls {
                run: 1.0,
                jump_held: true,
                ..Controls::default()
            },
            _ => Controls::default(),
        };
        body.step(&c, Powers::default(), &t, &solids, DT);
        if step % 10 == 9 {
            body.actor.hash_state(&mut hasher);
        }
    }
    assert_eq!(body.pos().1 + 120.0, 730.0, "on the ledge at the end");
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
