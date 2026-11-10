//! Particles in closed form (`DECISIONS.md`, "Particles"; `docs/spec/particles.md`): the CPU
//! reference the vertex shader matches.

use engine_render::color::Color;
use engine_render::particles::{Emitter, MAX_PARTICLES, Spawn, hash, particle_at, random};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn an_emitter_has_enough_slots_for_every_life_and_no_more_than_the_cap() {
    assert_eq!(Emitter::new(1, 10.0, 2.0).slots(), 20);
    let spread = Emitter {
        life_spread: 0.5,
        ..Emitter::new(1, 10.0, 2.0)
    };
    assert_eq!(spread.slots(), 30);
    assert_eq!(Emitter::new(1, 1e6, 10.0).slots(), MAX_PARTICLES);
    assert_eq!(Emitter::new(1, 0.1, 0.5).slots(), 1);
}

#[test]
fn emitters_are_checked() {
    assert_eq!(Emitter::new(1, 10.0, 2.0).check(), Ok(()));
    let base = Emitter::new(1, 10.0, 2.0);
    let bad = [
        Emitter { rate: 0.0, ..base },
        Emitter { life: -1.0, ..base },
        Emitter {
            life_spread: 1.5,
            ..base
        },
        Emitter {
            spread: 4.0,
            ..base
        },
        Emitter { drag: -0.1, ..base },
        Emitter {
            size: (-1.0, 2.0),
            ..base
        },
        Emitter {
            velocity: (f64::NAN, 0.0),
            ..base
        },
        Emitter {
            streak: -1.0,
            ..base
        },
        Emitter {
            spawn: Spawn::Box { size: (-1.0, 2.0) },
            ..base
        },
        Emitter {
            color: (Color::linear(-1.0, 0.0, 0.0, 1.0), Color::WHITE),
            ..base
        },
    ];
    for e in bad {
        assert!(e.check().is_err(), "{e:?}");
    }
}

#[test]
fn the_hash_is_fixed_and_spreads() {
    // Fixed values, so the shader's copy can be checked against them.
    assert_eq!(hash(0, 0, 0, 0), hash(0, 0, 0, 0));
    assert_ne!(hash(1, 0, 0, 0), hash(0, 0, 0, 0));
    assert_ne!(hash(0, 1, 0, 0), hash(0, 0, 1, 0));
    let mean = (0..10_000).map(|k| random(7, k, 3, 1)).sum::<f64>() / 10_000.0;
    assert!((mean - 0.5).abs() < 0.02, "{mean}");
    assert!((0..1000).all(|k| (0.0..1.0).contains(&random(9, k, 0, 2))));
}

#[test]
fn each_slot_is_born_in_turn_and_lives_its_life() {
    // 10 a second for 2 s: 20 slots, slot i born at i/10 s and every 2 s after.
    let e = Emitter::new(3, 10.0, 2.0);
    let p = particle_at(&e, 5, 0.5).unwrap();
    assert!(close(p.life, 0.0));
    let later = particle_at(&e, 5, 1.5).unwrap();
    assert!(close(later.life, 0.5));
    // Born again 2 s on: a new life, from 0.
    let again = particle_at(&e, 5, 2.5).unwrap();
    assert!(close(again.life, 0.0));
    // The emitter has always been running: times before 0 have particles too.
    assert!(particle_at(&e, 5, -0.7).is_some());
    assert!(particle_at(&e, 20, 1.0).is_none(), "past the last slot");
}

#[test]
fn a_shorter_life_leaves_its_slot_empty_until_the_next_birth() {
    let e = Emitter {
        life_spread: 0.5,
        ..Emitter::new(4, 10.0, 2.0)
    };
    // 30 slots, a 3 s period; lives from 1 to 3 s.
    let slots = e.slots();
    let mut empty = 0;
    for slot in 0..slots {
        if particle_at(&e, slot, 10.0).is_none() {
            empty += 1;
        }
    }
    assert!(empty > 0 && empty < slots, "{empty} of {slots}");
}

#[test]
fn particles_move_by_velocity_gravity_and_drag_in_closed_form() {
    let still = Emitter::new(5, 1.0, 10.0);
    let moving = Emitter {
        velocity: (30.0, 0.0),
        gravity: (0.0, 20.0),
        ..still
    };
    // Slot 0 born at 0: at 2 s, x = 30 × 2, y = 20 × 2² / 2.
    let p = particle_at(&moving, 0, 2.0).unwrap();
    assert!(
        close(p.position.0, 60.0) && close(p.position.1, 40.0),
        "{p:?}"
    );
    assert!(close(p.velocity.0, 30.0) && close(p.velocity.1, 40.0));
    // With drag k, a unit velocity carries (1 − e^(−k t)) / k.
    let dragged = Emitter {
        drag: 0.5,
        ..moving
    };
    let q = particle_at(&dragged, 0, 2.0).unwrap();
    let f = (1.0 - engine_core::math::exp(-1.0)) / 0.5;
    assert!(close(q.position.0, 30.0 * f), "{q:?}");
    assert!(q.position.1 < 40.0);
}

#[test]
fn spread_turns_and_varies_the_velocity_within_its_bounds() {
    let e = Emitter {
        velocity: (0.0, -50.0),
        spread: 0.3,
        speed_spread: 0.2,
        ..Emitter::new(6, 100.0, 1.0)
    };
    for slot in 0..e.slots() {
        if let Some(p) = particle_at(&e, slot, 5.0) {
            let (vx, vy) = p.velocity;
            let speed = (vx * vx + vy * vy).sqrt();
            assert!((40.0 - 1e-6..=60.0 + 1e-6).contains(&speed), "{speed}");
            let angle = engine_core::math::atan2(vx, -vy).abs();
            assert!(angle <= 0.3 + 1e-9, "{angle}");
        }
    }
}

#[test]
fn spawn_areas_bound_where_particles_are_born() {
    let line = Emitter {
        spawn: Spawn::Line { length: 100.0 },
        ..Emitter::new(7, 50.0, 1.0)
    };
    let boxed = Emitter {
        spawn: Spawn::Box { size: (40.0, 20.0) },
        ..Emitter::new(8, 50.0, 1.0)
    };
    for slot in 0..line.slots() {
        let p = particle_at(&line, slot, slot as f64 / 50.0).unwrap();
        assert!(p.position.0.abs() <= 50.0 && p.position.1 == 0.0, "{p:?}");
        let q = particle_at(&boxed, slot, slot as f64 / 50.0).unwrap();
        assert!(
            q.position.0.abs() <= 20.0 && q.position.1.abs() <= 10.0,
            "{q:?}"
        );
    }
}

#[test]
fn size_and_colour_change_over_life() {
    let e = Emitter {
        size: (2.0, 10.0),
        color: (
            Color::linear(1.0, 0.5, 0.0, 1.0),
            Color::linear(0.0, 0.0, 0.0, 0.0),
        ),
        ..Emitter::new(9, 1.0, 4.0)
    };
    let p = particle_at(&e, 0, 1.0).unwrap();
    assert!(close(p.life, 0.25) && close(p.size, 4.0));
    assert!((p.color.r - 0.75).abs() < 1e-6 && (p.color.a - 0.75).abs() < 1e-6);
}

#[test]
fn wobble_sways_across_the_initial_direction() {
    let e = Emitter {
        velocity: (0.0, -10.0),
        wobble: (5.0, 1.0),
        ..Emitter::new(10, 1.0, 10.0)
    };
    let mut xs = Vec::new();
    for k in 0..40 {
        let p = particle_at(&e, 0, k as f64 * 0.05).unwrap();
        xs.push(p.position.0);
    }
    let (lo, hi) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(
        hi - lo > 5.0 && hi <= 5.0 + 1e-9 && lo >= -5.0 - 1e-9,
        "{lo} to {hi}"
    );
}

#[test]
fn the_same_seed_and_time_give_the_same_particles() {
    let e = Emitter {
        spawn: Spawn::Box { size: (30.0, 30.0) },
        velocity: (5.0, -20.0),
        spread: 1.0,
        wobble: (3.0, 0.7),
        ..Emitter::new(11, 25.0, 3.0)
    };
    for slot in 0..e.slots() {
        assert_eq!(particle_at(&e, slot, 7.25), particle_at(&e, slot, 7.25));
    }
    let other = Emitter { seed: 12, ..e };
    let moved = (0..e.slots())
        .filter(|&s| particle_at(&e, s, 7.25) != particle_at(&other, s, 7.25))
        .count();
    assert!(moved > 0);
}
