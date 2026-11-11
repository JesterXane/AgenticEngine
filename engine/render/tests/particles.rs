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

// Sub-emitters (`DECISIONS.md`, "3c step 3, sub-emitters").

use engine_render::particles::{Burst, MAX_DEPTH, Trigger, particle_in, plan};

/// A rate emitter of still-born dots moving at (10, 0) for exactly 1 s, 2 a second: slot s is
/// born at s / 2 + g and dies at s / 2 + g + 1, at (10, 0).
fn shell() -> Emitter {
    Emitter {
        velocity: (10.0, 0.0),
        ..Emitter::new(11, 2.0, 1.0)
    }
}

fn burst(trigger: Trigger, count: u32, life: f64) -> Emitter {
    Emitter {
        burst: Some(Burst {
            trigger,
            count,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(22, 1.0, life)
    }
}

#[test]
fn a_plan_lays_out_copies_and_slots_and_refuses_broken_chains() {
    let child = burst(Trigger::Death, 3, 0.5);
    let levels = plan(&[child, shell()]).unwrap();
    assert_eq!(levels[1].slots, 2, "the shell: 2 a second for 1 s");
    assert_eq!(levels[1].spacing, 1.0);
    assert_eq!(
        levels[0].copies, 1,
        "a 0.5 s child fits between deaths 1 s apart"
    );
    assert_eq!(levels[0].slots, 3 * 2);
    // A child living 2.5 s needs three of its parent slot's events in turn.
    let long = plan(&[burst(Trigger::Birth, 1, 2.5), shell()]).unwrap();
    assert_eq!((long[0].copies, long[0].slots), (3, 6));
    assert!(plan(&[child]).is_err(), "a burst needs a parent");
    assert!(
        plan(&[shell(), shell()]).is_err(),
        "only the last may be a rate emitter"
    );
    let deep: Vec<Emitter> = std::iter::repeat_n(burst(Trigger::Birth, 1, 0.1), MAX_DEPTH + 1)
        .chain([shell()])
        .collect();
    assert!(plan(&deep).is_err(), "deeper than the cap");
    assert!(plan(&deep[1..]).is_ok(), "exactly the cap");
    assert!(
        plan(&[burst(Trigger::Death, 5000, 0.5), shell()]).is_err(),
        "too many slots"
    );
}

#[test]
fn a_death_burst_starts_where_its_parent_died() {
    let child = burst(Trigger::Death, 3, 0.5);
    let chain = [child, shell()];
    let levels = plan(&chain).unwrap();
    // At 5.2 s shell slot 0 died 0.2 s ago (born 4, died 5); slot 1 died at 4.5, too long ago.
    for slot in 0..3 {
        let p = particle_in(&chain, &levels, slot, 5.2).expect("a child of slot 0");
        assert!(
            close(p.position.0, 10.0) && close(p.position.1, 0.0),
            "{p:?}"
        );
        assert!(close(p.life, 0.4));
    }
    for slot in 3..6 {
        assert_eq!(particle_in(&chain, &levels, slot, 5.2), None);
    }
    assert_eq!(particle_in(&chain, &levels, 0, 5.6), None, "lived out");
    assert_eq!(particle_in(&chain, &levels, 6, 5.2), None, "past the slots");
}

#[test]
fn a_birth_burst_inherits_velocity_and_colour() {
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    let shell = Emitter {
        color: (red, red),
        ..shell()
    };
    let child = Emitter {
        burst: Some(Burst {
            trigger: Trigger::Birth,
            count: 1,
            inherit_velocity: 1.0,
            inherit_color: true,
        }),
        ..Emitter::new(22, 1.0, 0.75)
    };
    let chain = [child, shell];
    let levels = plan(&chain).unwrap();
    // Slot 0's child at 4.5 s: born with shell slot 0 at 4, moving with it at (10, 0).
    let p = particle_in(&chain, &levels, 0, 4.5).unwrap();
    let parent = particle_at(&shell, 0, 4.5).unwrap();
    assert!(close(p.position.0, parent.position.0) && close(p.position.0, 5.0));
    assert!(close(p.velocity.0, 10.0));
    assert_eq!(p.color, red, "white × red");
}

#[test]
fn bursts_nest_a_level_below_bursts() {
    let child = Emitter {
        velocity: (0.0, 5.0),
        ..burst(Trigger::Death, 1, 0.5)
    };
    let grandchild = burst(Trigger::Death, 1, 0.25);
    let chain = [grandchild, child, shell()];
    let levels = plan(&chain).unwrap();
    assert_eq!(
        levels.iter().map(|l| l.slots).collect::<Vec<_>>(),
        [2, 2, 2]
    );
    // Shell slot 0 dies at 5 at (10, 0); its child flies up to (10, 2.5) and dies at 5.5; the
    // grandchild is born there.
    let p = particle_in(&chain, &levels, 0, 5.6).unwrap();
    assert!(
        close(p.position.0, 10.0) && close(p.position.1, 2.5),
        "{p:?}"
    );
    assert!(close(p.life, 0.4));
    assert_eq!(
        particle_in(&chain, &levels, 0, 5.4),
        None,
        "not born yet: its parent lives"
    );
}

#[test]
fn a_slot_s_lives_follow_one_another_with_their_own_randomness() {
    let child = Emitter {
        velocity: (0.0, 3.0),
        spread: 1.0,
        ..burst(Trigger::Death, 2, 0.5)
    };
    let chain = [child, shell()];
    let levels = plan(&chain).unwrap();
    // Slot 0 at 5.1 (from the death at 5) and at 6.1 (from the death at 6): different lives.
    let a = particle_in(&chain, &levels, 0, 5.1).unwrap();
    let b = particle_in(&chain, &levels, 0, 6.1).unwrap();
    assert!(close(a.life, b.life));
    assert_ne!(a.velocity, b.velocity, "each life draws its own turn");
    // Every slot is empty or in one life at every moment we sample.
    for step in 0..400 {
        let t = -3.0 + step as f64 * 0.0371;
        for slot in 0..levels[0].slots {
            if let Some(p) = particle_in(&chain, &levels, slot, t) {
                assert!((0.0..1.0).contains(&p.life), "slot {slot} at {t}");
            }
        }
    }
}

#[test]
fn the_deepest_chain_of_deaths_still_finds_its_life() {
    // Eight still death bursts, each living 1 s, under a still rate emitter of 1 a second: the
    // leaf is born 8 s after its root, nine of the root's periods back from the newest.
    let still = Emitter::new(1, 1.0, 1.0);
    let chain: Vec<Emitter> = std::iter::repeat_n(burst(Trigger::Death, 1, 1.0), MAX_DEPTH)
        .chain([still])
        .collect();
    let levels = plan(&chain).unwrap();
    assert!(levels.iter().all(|l| l.slots == 1 && l.copies == 1));
    let p = particle_in(&chain, &levels, 0, 100.5).expect("born at 100 from the root of 92");
    assert!(close(p.life, 0.5));
}
