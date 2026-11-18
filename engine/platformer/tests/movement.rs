//! lanternfold's movement tests, ported with the controller (track C step 1; `DECISIONS.md`,
//! "Track C step 1, the port"). Each power works only once learned.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids};
use engine_platformer::{Body, Controls, Event, Powers, Tuning, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");

fn tuning() -> Tuning {
    read_tuning(TUNING).unwrap()
}

const DT: f64 = 1.0 / 60.0;

/// A floor at y 1000 and a wall from x 600, tall.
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

/// A body standing on the yard's floor at x `x`, after a few steps to settle.
fn standing(x: f64, solids: &Solids) -> Body {
    let mut body = Body::new((x, 1000.0 - 120.0), (56.0, 120.0));
    for _ in 0..5 {
        body.step(
            &Controls::default(),
            Powers::default(),
            &tuning(),
            solids,
            DT,
        );
    }
    assert!(body.on_ground);
    body
}

/// Steps with `c` (the press only on the first step) until `steps` are done; the highest the
/// box's top reached.
fn run(body: &mut Body, c: Controls, powers: Powers, solids: &Solids, steps: usize) -> f64 {
    let mut top = body.pos().1;
    for i in 0..steps {
        let mut c = c;
        if i > 0 {
            c.jump_pressed = false;
            c.dash_pressed = false;
        }
        body.step(&c, powers, &tuning(), solids, DT);
        top = top.min(body.pos().1);
    }
    top
}

#[test]
fn a_held_jump_rises_its_height_and_a_tap_rises_less() {
    let solids = yard();
    let t = tuning();
    let mut held = standing(0.0, &solids);
    let start = held.pos().1;
    let jump = Controls {
        jump_pressed: true,
        jump_held: true,
        ..Controls::default()
    };
    let top = run(&mut held, jump, Powers::default(), &solids, 40);
    // The height 60 steps a second give: each step adds gravity, then moves (as `Body::step` does).
    // Stepping loses about g × dt × rise / 2 against the closed-form height (12.4 of 270 here;
    // `DECISIONS.md`, 2026-11-18, "Track C step 1, lanternfold's two failing movement tests").
    let (mut v, mut y, mut peak) = (-t.jump_speed(), 0.0f64, 0.0f64);
    for _ in 0..40 {
        v += if v < 0.0 {
            t.gravity()
        } else {
            t.gravity() * t.fall_gravity
        } * DT;
        y += v.min(t.max_fall) * DT;
        peak = peak.min(y);
    }
    assert!(
        (start - top + peak).abs() < 0.5,
        "rose {}, stepped {}",
        start - top,
        -peak
    );
    assert!(
        (t.jump_height + peak - 12.4).abs() < 0.5,
        "the stepping's loss: {}",
        t.jump_height + peak
    );
    let mut tapped = standing(0.0, &solids);
    let tap = Controls {
        jump_pressed: true,
        jump_held: false,
        ..Controls::default()
    };
    let low = run(&mut tapped, tap, Powers::default(), &solids, 40);
    assert!(
        start - low < 0.7 * t.jump_height,
        "a tap rose {}",
        start - low
    );
}

#[test]
fn a_double_jump_needs_its_power() {
    let solids = yard();
    for (powers, doubled) in [(Powers::default(), false), (Powers::ALL, true)] {
        let mut body = standing(0.0, &solids);
        let jump = Controls {
            jump_pressed: true,
            jump_held: true,
            ..Controls::default()
        };
        run(&mut body, jump, powers, &solids, 15);
        let events = body.step(&jump, powers, &tuning(), &solids, DT);
        assert_eq!(events.contains(&Event::DoubleJumped), doubled, "{powers:?}");
    }
}

#[test]
fn a_wall_is_clung_to_and_leapt_from_only_with_the_wall_jump() {
    let solids = yard();
    for (powers, clings) in [(Powers::default(), false), (Powers::ALL, true)] {
        let mut body = standing(500.0, &solids);
        let toward = Controls {
            run: 1.0,
            jump_pressed: true,
            jump_held: true,
            ..Controls::default()
        };
        // Jump against the wall, then keep pressing into it as it falls.
        run(&mut body, toward, powers, &solids, 45);
        assert_eq!(body.wall == 1.0, clings, "{powers:?}: wall {}", body.wall);
        if clings {
            let events = body.step(&toward, powers, &tuning(), &solids, DT);
            assert!(events.contains(&Event::WallJumped(1.0)), "{events:?}");
            assert!(body.vel.0 < 0.0 && body.vel.1 < 0.0);
        }
    }
}

#[test]
fn a_dash_needs_its_power_and_comes_once_in_the_air() {
    let solids = yard();
    let mut body = standing(-1500.0, &solids);
    let dash = Controls {
        dash_pressed: true,
        ..Controls::default()
    };
    assert!(
        !body
            .step(&dash, Powers::default(), &tuning(), &solids, DT)
            .contains(&Event::Dashed)
    );
    let jump = Controls {
        jump_pressed: true,
        jump_held: true,
        ..Controls::default()
    };
    run(&mut body, jump, Powers::ALL, &solids, 5);
    let first = body.step(&dash, Powers::ALL, &tuning(), &solids, DT);
    assert!(first.contains(&Event::Dashed));
    run(&mut body, Controls::default(), Powers::ALL, &solids, 15);
    assert!(!body.on_ground);
    let second = body.step(&dash, Powers::ALL, &tuning(), &solids, DT);
    assert!(!second.contains(&Event::Dashed), "a second dash in one air");
}

#[test]
fn a_glide_holds_the_fall_only_with_its_power() {
    let solids = yard();
    let t = tuning();
    for (powers, glides) in [(Powers::default(), false), (Powers::ALL, true)] {
        // High enough that it is still falling at the check (it falls about 1,300 in 60 steps).
        let mut body = Body::new((-1500.0, -2000.0), (56.0, 120.0));
        let hold = Controls {
            jump_held: true,
            ..Controls::default()
        };
        run(&mut body, hold, powers, &solids, 60);
        assert_eq!(body.gliding, glides, "{powers:?}");
        assert_eq!(body.vel.1 <= t.glide_fall + 1e-9, glides, "{:?}", body.vel);
    }
}
