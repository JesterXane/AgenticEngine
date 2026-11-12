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

// Collision and splats (`DECISIONS.md`, "3c step 4, collision and splats").

use engine_render::particles::{Collide, Response};

/// A dot falling from the origin under gravity 10, one slot born every 3 s living 3 s, onto a
/// floor at y 5: it lands at 1 s at 10 units a second.
fn faller(collide: Collide) -> Emitter {
    Emitter {
        gravity: (0.0, 10.0),
        collide: Some(collide),
        ..Emitter::new(31, 1.0 / 3.0, 3.0)
    }
}

fn floor(response: Response) -> Collide {
    Collide {
        response,
        splat: 0.1,
        ..Collide::floor(5.0)
    }
}

#[test]
fn collisions_are_checked() {
    assert_eq!(faller(floor(Response::Stop)).check(), Ok(()));
    let bad = [
        Collide {
            normal: (0.0, 0.0),
            ..Collide::floor(5.0)
        },
        Collide {
            point: (f64::NAN, 0.0),
            ..Collide::floor(5.0)
        },
        Collide {
            splat: -1.0,
            ..Collide::floor(5.0)
        },
        floor(Response::Bounce {
            restitution: 1.5,
            friction: 0.0,
        }),
        floor(Response::Bounce {
            restitution: 0.5,
            friction: -0.1,
        }),
    ];
    for c in bad {
        assert!(faller(c).check().is_err(), "{c:?}");
    }
}

#[test]
fn a_falling_particle_stops_on_the_floor_and_flattens() {
    let e = faller(floor(Response::Stop));
    let p = particle_at(&e, 0, 0.5).unwrap();
    assert!(close(p.position.1, 1.25) && p.splat.is_none(), "{p:?}");
    let p = particle_at(&e, 0, 2.0).unwrap();
    assert!(
        close(p.position.0, 0.0) && close(p.position.1, 5.0),
        "{p:?}"
    );
    assert_eq!(p.velocity, (0.0, 0.0));
    assert!(close(p.life, 2.0 / 3.0), "it keeps fading over its life");
    let s = p.splat.expect("a splat");
    // It hit at 10 a second straight down: stretched along the floor by 10 × 0.1.
    assert!(
        close(s.along.0.abs(), 1.0) && close(s.along.1, 0.0),
        "{s:?}"
    );
    assert!(close(s.stretch, 1.0));
    let (length, width) = s.extent(4.0);
    assert!(close(length, 5.0) && close(width, 16.0 / 5.0), "area kept");
}

#[test]
fn drag_finds_the_hit_by_bisection() {
    // Thrown down at 20 with drag 1: y = 20 (1 − e^−t) reaches 10 at t = ln 2.
    let e = Emitter {
        velocity: (0.0, 20.0),
        drag: 1.0,
        collide: Some(Collide::floor(10.0)),
        ..Emitter::new(32, 1.0 / 3.0, 3.0)
    };
    let hit = std::f64::consts::LN_2;
    let before = particle_at(&e, 0, hit - 0.01).unwrap();
    assert!(before.splat.is_none() && before.position.1 < 10.0);
    let after = particle_at(&e, 0, hit + 0.01).unwrap();
    assert!(
        after.splat.is_some() && close(after.position.1, 10.0),
        "{after:?}"
    );
    // Its impact speed, 10, to within the bisection's steps, × the floor's 0.02 s.
    let s = after.splat.unwrap();
    assert!((s.stretch - 10.0 * 0.02).abs() < 1e-5, "{s:?}");
}

#[test]
fn a_bounce_reflects_once_and_the_next_hit_stops() {
    // Thrown along x at 10: lands at 1 s at (10, 5) moving (10, 10), bounces with half its
    // speed into the floor, (10, -5), and lands again 1 s later at (20, 5).
    let bounce = |friction| Emitter {
        velocity: (10.0, 0.0),
        ..faller(floor(Response::Bounce {
            restitution: 0.5,
            friction,
        }))
    };
    let e = bounce(0.0);
    let p = particle_at(&e, 0, 1.5).unwrap();
    assert!(
        close(p.position.0, 15.0) && close(p.position.1, 3.75),
        "{p:?}"
    );
    assert!(
        close(p.velocity.0, 10.0) && close(p.velocity.1, 0.0),
        "{p:?}"
    );
    assert!(p.splat.is_none(), "a bounce isn't a splat");
    let p = particle_at(&e, 0, 2.5).unwrap();
    assert!(
        close(p.position.0, 20.0) && close(p.position.1, 5.0),
        "{p:?}"
    );
    let s = p.splat.expect("stopped by the second hit");
    assert!(close(s.stretch, 0.1 * 125f64.sqrt()));
    assert!(s.along.0 > 0.99, "along its slide: {s:?}");
    // Friction takes half the speed along the floor at the bounce.
    let p = particle_at(&bounce(0.5), 0, 1.5).unwrap();
    assert!(
        close(p.position.0, 12.5) && close(p.velocity.0, 5.0),
        "{p:?}"
    );
}

#[test]
fn a_particle_born_behind_its_plane_never_hits_it() {
    // The floor's normal faces up (−y); a dot born below it at y 0 falls on through.
    let e = faller(Collide::floor(-5.0));
    let p = particle_at(&e, 0, 2.0).unwrap();
    assert!(close(p.position.1, 20.0) && p.splat.is_none(), "{p:?}");
}

#[test]
fn any_line_is_a_plane() {
    // A wall at x 10 facing −x (its normal needn't be unit length), met at 1 s by a dot moving
    // at (10, 0).
    let wall = Collide {
        point: (10.0, 3.0),
        normal: (-2.0, 0.0),
        ..Collide::floor(0.0)
    };
    let e = Emitter {
        velocity: (10.0, 0.0),
        collide: Some(wall),
        ..Emitter::new(33, 1.0 / 3.0, 3.0)
    };
    let p = particle_at(&e, 0, 1.5).unwrap();
    assert!(
        close(p.position.0, 10.0) && close(p.position.1, 0.0),
        "{p:?}"
    );
    let s = p.splat.unwrap();
    assert!(
        close(s.along.0, 0.0) && close(s.along.1.abs(), 1.0),
        "along the wall: {s:?}"
    );
}

fn splash(count: u32, life: f64) -> Emitter {
    Emitter {
        burst: Some(Burst {
            trigger: Trigger::Hit,
            count,
            inherit_velocity: 1.0,
            inherit_color: false,
        }),
        ..Emitter::new(34, 1.0, life)
    }
}

#[test]
fn a_hit_bursts_where_and_when_its_parent_lands() {
    let chain = [splash(2, 0.5), faller(floor(Response::Stop))];
    let levels = plan(&chain).unwrap();
    // A hit can come any time in the parent's 3 s life: 2 copies of its 3 s period.
    assert_eq!((levels[0].copies, levels[0].slots), (2, 4));
    for slot in 0..2 {
        let p = particle_in(&chain, &levels, slot, 1.25).expect("a splash from slot 0");
        assert!(
            close(p.position.0, 0.0) && close(p.position.1, 5.0),
            "{p:?}"
        );
        assert!(close(p.life, 0.5));
        assert_eq!(p.velocity, (0.0, 0.0), "a stopped parent gives no velocity");
    }
    assert_eq!(particle_in(&chain, &levels, 0, 0.9), None, "not landed yet");
    assert_eq!(particle_in(&chain, &levels, 0, 1.6), None, "lived out");
    // A bouncing parent gives its splash the velocity it leaves with.
    let bouncer = faller(floor(Response::Bounce {
        restitution: 0.5,
        friction: 0.0,
    }));
    let chain = [splash(1, 0.5), bouncer];
    let levels = plan(&chain).unwrap();
    let p = particle_in(&chain, &levels, 0, 1.0 + 1e-9).unwrap();
    assert!((p.velocity.1 + 5.0).abs() < 1e-6, "{p:?}");
}

#[test]
fn a_parent_that_never_hits_bursts_nothing() {
    let free = Emitter {
        gravity: (0.0, 10.0),
        ..Emitter::new(31, 1.0 / 3.0, 3.0)
    };
    let high = faller(Collide::floor(500.0));
    for parent in [free, high] {
        let chain = [splash(2, 0.5), parent];
        let levels = plan(&chain).unwrap();
        for step in 0..200 {
            let t = step as f64 * 0.05;
            for slot in 0..levels[0].slots {
                assert_eq!(particle_in(&chain, &levels, slot, t), None, "{t}");
            }
        }
    }
}

#[test]
fn hit_bursts_follow_one_another_in_each_slot() {
    // Parents with spread lives and directions land at different times; every splash slot is
    // in one life at most, and each landing's splash is found.
    let parent = Emitter {
        rate: 2.0,
        velocity: (0.0, -6.0),
        spread: 0.8,
        speed_spread: 0.5,
        life_spread: 0.3,
        ..faller(floor(Response::Stop))
    };
    let chain = [splash(1, 0.4), parent];
    let levels = plan(&chain).unwrap();
    let mut found = 0;
    for step in 0..600 {
        let t = step as f64 * 0.0173;
        for slot in 0..levels[0].slots {
            if let Some(p) = particle_in(&chain, &levels, slot, t) {
                assert!((0.0..1.0).contains(&p.life), "slot {slot} at {t}");
                assert!(close(p.position.1, 5.0), "born on the floor: {p:?}");
                found += 1;
            }
        }
        // Every parent that landed within the splash's life of `t` has its splash drawn.
        for s in 0..levels[1].slots {
            let (Some(now), Some(then)) = (
                particle_at(&parent, s, t),
                particle_at(&parent, s, t - 0.39),
            ) else {
                continue;
            };
            if now.splat.is_some() && then.splat.is_none() {
                let seen = (0..levels[0].slots).any(|c| {
                    particle_in(&chain, &levels, c, t)
                        .is_some_and(|p| close(p.position.0, now.position.0))
                });
                assert!(seen, "parent slot {s} landed by {t} with no splash");
            }
        }
    }
    assert!(found > 0);
}

// Ribbons (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").

use engine_render::particles::{MAX_TRAIL_POINTS, Ribbon, RibbonKind, RibbonTexture, ribbon_in};

/// Dots moving right at 10 a second, `rate` a second, each living 2 s, as a ribbon.
fn ribboned(rate: f64, ribbon: Ribbon) -> Emitter {
    Emitter {
        velocity: (10.0, 0.0),
        ribbon: Some(ribbon),
        ..Emitter::new(41, rate, 2.0)
    }
}

fn trail(texture: RibbonTexture) -> Ribbon {
    Ribbon {
        kind: RibbonKind::Trail {
            seconds: 0.5,
            points: 6,
        },
        width: (4.0, 1.0),
        fade: 0.5,
        texture,
    }
}

#[test]
fn ribbons_are_checked() {
    assert_eq!(ribboned(1.0, trail(RibbonTexture::Stretch)).check(), Ok(()));
    let base = trail(RibbonTexture::Stretch);
    let bad = [
        Ribbon {
            kind: RibbonKind::Trail {
                seconds: 0.5,
                points: 1,
            },
            ..base
        },
        Ribbon {
            kind: RibbonKind::Trail {
                seconds: 0.5,
                points: MAX_TRAIL_POINTS + 1,
            },
            ..base
        },
        Ribbon {
            kind: RibbonKind::Trail {
                seconds: 0.0,
                points: 4,
            },
            ..base
        },
        Ribbon {
            width: (-1.0, 1.0),
            ..base
        },
        Ribbon { fade: 1.5, ..base },
        trail(RibbonTexture::Tile { length: 0.0 }),
    ];
    for r in bad {
        assert!(ribboned(1.0, r).check().is_err(), "{r:?}");
    }
}

#[test]
fn a_trail_follows_its_particle_s_own_path_back() {
    let e = ribboned(1.0, trail(RibbonTexture::Stretch));
    let chain = [e];
    let levels = plan(&chain).unwrap();
    // Slot 0 at 1 s, 1 s old at x 10: its points at ages 1, 0.9, ... 0.5.
    let points = ribbon_in(&chain, &levels, 0, 1.0).unwrap();
    assert_eq!(points.len(), 6);
    let head = particle_at(&e, 0, 1.0).unwrap();
    for (k, p) in points.iter().enumerate() {
        let f = k as f64 / 5.0;
        assert!(close(p.position.0, 10.0 - k as f64), "{k}: {p:?}");
        assert!(close(p.u, f), "stretched once, head to tail");
        assert!(close(p.width, 4.0 - 3.0 * f), "tapered");
        let fade = (1.0 - 0.5 * f) as f32;
        assert!((p.color.a - head.color.a * fade).abs() < 1e-6, "faded");
    }
    // At 0.2 s old it reaches back only to its birth.
    let young = ribbon_in(&chain, &levels, 0, 0.2).unwrap();
    assert!(close(young[0].position.0, 2.0));
    assert!(close(young[5].position.0, 0.0) && close(young[3].position.0, 0.0));
    assert_eq!(ribbon_in(&chain, &levels, 2, 1.0), None, "past the slots");
}

#[test]
fn a_tiled_trail_repeats_by_length() {
    let e = ribboned(1.0, trail(RibbonTexture::Tile { length: 2.0 }));
    let chain = [e];
    let levels = plan(&chain).unwrap();
    let points = ribbon_in(&chain, &levels, 0, 1.0).unwrap();
    for (k, p) in points.iter().enumerate() {
        assert!(
            close(p.u, k as f64 / 2.0),
            "1 unit a point, 2 a repeat: {p:?}"
        );
    }
}

fn rope(texture: RibbonTexture) -> Ribbon {
    Ribbon {
        kind: RibbonKind::Rope,
        width: (2.0, 2.0),
        fade: 0.0,
        texture,
    }
}

#[test]
fn a_rope_joins_a_rate_emitter_s_particles_in_birth_order() {
    // 2 a second, 4 slots: at 3.1 s slot 3 (born 1.5), then 0 (2.0), 1 (2.5) and 2 (3.0).
    let e = ribboned(2.0, rope(RibbonTexture::Stretch));
    let chain = [e];
    let levels = plan(&chain).unwrap();
    assert_eq!(levels[0].slots, 4);
    let x = |slot| particle_at(&e, slot, 3.1).unwrap().position.0;
    for (from, to) in [(3, 0), (0, 1), (1, 2)] {
        let link = ribbon_in(&chain, &levels, from, 3.1).expect("a link to the next born");
        assert_eq!(link.len(), 2);
        assert!(close(link[0].position.0, x(from)) && close(link[1].position.0, x(to)));
        // Stretched by life: the older end further along.
        assert!(link[0].u > link[1].u, "{link:?}");
    }
    assert_eq!(
        ribbon_in(&chain, &levels, 2, 3.1),
        None,
        "the newest has no next yet"
    );
}

#[test]
fn a_tiled_rope_repeats_whole_times_a_link() {
    // Links 5 units long, a repeat every 2: 2 or 3 whole repeats, never a fraction.
    let e = ribboned(2.0, rope(RibbonTexture::Tile { length: 2.0 }));
    let chain = [e];
    let levels = plan(&chain).unwrap();
    let link = ribbon_in(&chain, &levels, 0, 3.1).unwrap();
    assert_eq!(link[0].u, 0.0);
    assert!(link[1].u == 2.0 || link[1].u == 3.0, "{link:?}");
}

#[test]
fn a_burst_rope_is_a_ring_of_its_children() {
    let shell = Emitter {
        velocity: (10.0, 0.0),
        ..Emitter::new(11, 2.0, 1.0)
    };
    let ring = Emitter {
        velocity: (0.0, 20.0),
        spread: std::f64::consts::PI,
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 5,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ribbon: Some(rope(RibbonTexture::Stretch)),
        ..Emitter::new(22, 1.0, 0.5)
    };
    let chain = [ring, shell];
    let levels = plan(&chain).unwrap();
    // Shell slot 0 dies at 5; its five children are slots 0 to 4, joined 0-1-2-3-4-0.
    for j in 0..5u32 {
        let link = ribbon_in(&chain, &levels, j, 5.2).expect("a ring link");
        let next = particle_in(&chain, &levels, (j + 1) % 5, 5.2).unwrap();
        assert!(
            close(link[1].position.0, next.position.0)
                && close(link[1].position.1, next.position.1)
        );
    }
}

// Fire lights (`DECISIONS.md`, "3c step 6, fire lights").

use engine_render::particles::{FireLights, MAX_FIRE_LIGHTS, fire_lights};

/// Four white dots a second moving right at 10 for 1 s: at 1.5 s they sit at x 0, 2.5, 5 and
/// 7.5 (ages 0, 0.25, 0.5 and 0.75).
fn row_of_four(count: u32) -> Emitter {
    Emitter {
        velocity: (10.0, 0.0),
        lights: Some(FireLights {
            count,
            strength: 0.5,
            radius: 40.0,
        }),
        ..Emitter::new(51, 4.0, 1.0)
    }
}

#[test]
fn fire_lights_are_checked() {
    assert_eq!(row_of_four(1).check(), Ok(()));
    assert!(row_of_four(0).check().is_err());
    assert!(row_of_four(MAX_FIRE_LIGHTS + 1).check().is_err());
    let bad = |strength, radius| Emitter {
        lights: Some(FireLights {
            count: 2,
            strength,
            radius,
        }),
        ..row_of_four(1)
    };
    assert!(bad(-1.0, 40.0).check().is_err());
    assert!(bad(1.0, 0.0).check().is_err());
}

#[test]
fn fire_lights_sit_at_their_groups_glow_and_sum_it() {
    let one = [row_of_four(1)];
    let levels = plan(&one).unwrap();
    let lights = fire_lights(&one, &levels, 1.5);
    assert_eq!(lights.len(), 1);
    assert!(close(lights[0].position.0, 3.75) && close(lights[0].position.1, 0.0));
    assert!((lights[0].color.r - 2.0).abs() < 1e-6, "4 white × 0.5");
    // Two: split along the wider axis (x) into the two left and the two right.
    let two = [row_of_four(2)];
    let lights = fire_lights(&two, &plan(&two).unwrap(), 1.5);
    let xs: Vec<f64> = lights.iter().map(|l| l.position.0).collect();
    assert!(close(xs[0], 1.25) && close(xs[1], 6.25), "{xs:?}");
    assert!((lights[1].color.g - 1.0).abs() < 1e-6, "2 white × 0.5");
    // More lights than particles: one each.
    let many = [Emitter {
        lights: Some(FireLights {
            count: 4,
            strength: 1.0,
            radius: 10.0,
        }),
        ..Emitter::new(52, 2.0, 0.5)
    }];
    assert_eq!(fire_lights(&many, &plan(&many).unwrap(), 3.1).len(), 1);
    // None without lights asked for.
    let plain = [Emitter::new(53, 4.0, 1.0)];
    assert!(fire_lights(&plain, &plan(&plain).unwrap(), 1.5).is_empty());
}

#[test]
fn a_dimmer_particle_pulls_its_light_less() {
    // A fading row: brighter young dots on the left pull the single light left of the middle.
    let fading = [Emitter {
        color: (Color::WHITE, Color::linear(0.0, 0.0, 0.0, 0.0)),
        ..row_of_four(1)
    }];
    let lights = fire_lights(&fading, &plan(&fading).unwrap(), 1.5);
    assert!(lights[0].position.0 < 3.75, "{:?}", lights[0]);
}

// One-shot emitters (`DECISIONS.md`, "3c step 7, spectacle presets"; my detail).

use engine_render::particles::Window;

/// 10 dots a second for 0.5 s from 2 s, each living 1 s, moving right at 10.
fn once() -> Emitter {
    Emitter {
        velocity: (10.0, 0.0),
        window: Some(Window {
            start: 2.0,
            duration: 0.5,
        }),
        ..Emitter::new(61, 10.0, 1.0)
    }
}

#[test]
fn windows_are_checked() {
    assert_eq!(once().check(), Ok(()));
    let bad = Emitter {
        window: Some(Window {
            start: 0.0,
            duration: 0.0,
        }),
        ..once()
    };
    assert!(bad.check().is_err());
}

#[test]
fn a_windowed_emitter_gives_each_slot_one_life_in_its_window() {
    let e = once();
    assert_eq!(e.slots(), 5, "10 a second for 0.5 s");
    // Nothing before the window.
    assert!((0..5).all(|s| particle_at(&e, s, 1.9).is_none()));
    // Slot 3 is born at 2.3 and lives to 3.3.
    assert_eq!(particle_at(&e, 3, 2.29), None);
    let p = particle_at(&e, 3, 2.8).unwrap();
    assert!(close(p.position.0, 5.0) && close(p.life, 0.5));
    // Once only: nothing after its life, ever.
    for t in [3.31, 5.0, 50.0] {
        assert_eq!(particle_at(&e, 3, t), None, "{t}");
    }
}

#[test]
fn bursts_under_a_windowed_emitter_happen_once() {
    let child = Emitter {
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 3,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(62, 1.0, 0.5)
    };
    let chain = [child, once()];
    let levels = plan(&chain).unwrap();
    assert_eq!(
        (levels[0].copies, levels[0].slots),
        (1, 15),
        "one copy each"
    );
    // Parent slot 0 dies at 3.0 at x 10; its 3 children are there at 3.2, and never again.
    for j in 0..3 {
        let p = particle_in(&chain, &levels, j, 3.2).unwrap();
        assert!(close(p.position.0, 10.0), "{p:?}");
        assert_eq!(particle_in(&chain, &levels, j, 13.2), None);
    }
}

// The per-tier cap (`DECISIONS.md`, "M7's per-tier particle cap").

use engine_render::gpu::Tier;
use engine_render::particles::{keep_share, kept, tier_cap};

#[test]
fn each_tier_has_its_provisional_cap() {
    assert_eq!(tier_cap(Tier::Native), 200_000);
    assert_eq!(tier_cap(Tier::WebGpu), 100_000);
    assert_eq!(tier_cap(Tier::WebGl2), 50_000);
}

#[test]
fn past_the_cap_every_emitter_keeps_the_same_share() {
    assert_eq!(keep_share(1000, 200_000), 1.0, "under the cap: all");
    assert_eq!(keep_share(200_000, 200_000), 1.0);
    assert!((keep_share(400_000, 200_000) - 0.5).abs() < 1e-6);
    assert_eq!(keep_share(0, 0), 1.0, "nothing to draw");
}

#[test]
fn a_kept_slot_stays_kept_as_the_share_falls() {
    // About the share is kept, and a lower share only drops slots.
    let seed = 7;
    let at = |keep: f32| {
        (0..10_000)
            .filter(|&s| kept(seed, s, keep))
            .collect::<Vec<u32>>()
    };
    let (half, quarter) = (at(0.5), at(0.25));
    assert!((4_700..5_300).contains(&half.len()), "{}", half.len());
    assert!((2_200..2_800).contains(&quarter.len()), "{}", quarter.len());
    assert!(quarter.iter().all(|s| half.contains(s)));
    assert_eq!(at(1.0).len(), 10_000);
}
