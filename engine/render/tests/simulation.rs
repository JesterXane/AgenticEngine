//! Compute particles' CPU reference (`DECISIONS.md`, "3c step 8, compute particles on native").

use engine_render::particles::{Emitter, particle_at};
use engine_render::simulation::{
    Field, MAX_SIMULATED, SceneCollide, SimParticle, Simulation, Simulator, Surroundings,
};
use engine_render::transform::{Affine, Transform};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

const CALM: Surroundings<'static> = Surroundings {
    wind: (1.0, 0.0),
    distance: None,
};

/// 10 a second moving right at 10, each living `life`.
fn mover(life: f64) -> Emitter {
    Emitter {
        velocity: (10.0, 0.0),
        ..Emitter::new(71, 10.0, life)
    }
}

/// Steps from 0 to `to` in 60ths of a second.
fn run(e: &Emitter, sim: &Simulation, around: &Surroundings, node: Affine, to: f64) -> Simulator {
    let mut s = Simulator::new();
    let steps = (to * 60.0).round() as usize;
    for k in 0..=steps {
        s.step(e, sim, around, node, k as f64 / 60.0);
    }
    s
}

fn live(s: &Simulator) -> Vec<SimParticle> {
    let mut v: Vec<_> = s.particles().copied().collect();
    v.sort_by(|a, b| a.age.total_cmp(&b.age));
    v
}

#[test]
fn simulations_are_checked() {
    assert_eq!(Simulation::new(100).check(), Ok(()));
    let bad = [
        Simulation::new(0),
        Simulation::new(MAX_SIMULATED + 1),
        Simulation {
            turbulence: (1.0, 0.0),
            ..Simulation::new(10)
        },
        Simulation {
            collide: Some(SceneCollide {
                radius: 1.0,
                restitution: 2.0,
                friction: 0.0,
            }),
            ..Simulation::new(10)
        },
        Simulation {
            fields: [
                Some(Field::Vortex {
                    at: (0.0, 0.0),
                    strength: 1.0,
                    radius: 0.0,
                }),
                None,
                None,
                None,
            ],
            ..Simulation::new(10)
        },
    ];
    for s in bad {
        assert!(s.check().is_err(), "{s:?}");
    }
    let e = Emitter {
        simulate: Some(Simulation::new(0)),
        ..mover(1.0)
    };
    assert!(e.check().is_err(), "an emitter checks its simulation");
}

#[test]
fn it_starts_empty_and_births_on_the_emitter_s_schedule() {
    let e = mover(5.0);
    let sim = Simulation::new(100);
    let mut s = Simulator::new();
    s.step(&e, &sim, &CALM, Affine::IDENTITY, 0.0);
    assert_eq!(s.particles().count(), 0, "the first step starts the clock");
    s.step(&e, &sim, &CALM, Affine::IDENTITY, 0.5);
    // Births at 0.1, 0.2, ... 0.5, each moved on from its birth.
    let ps = live(&s);
    assert_eq!(ps.len(), 5);
    for (p, age) in ps.iter().zip([0.0, 0.1, 0.2, 0.3, 0.4]) {
        assert!(
            (p.age - age).abs() < 1e-9 && close(p.position.0, 10.0 * p.age),
            "{p:?}"
        );
    }
}

#[test]
fn without_forces_it_matches_closed_form() {
    // Constant velocity moves exactly under Euler: with a pool of the emitter's slots, each
    // simulated particle is the closed form's of the same slot.
    let e = mover(0.75);
    let sim = Simulation::new(e.slots());
    let s = run(&e, &sim, &CALM, Affine::IDENTITY, 2.0);
    let mut n = 0;
    for p in s.particles() {
        let c = particle_at(&e, p.slot, 2.0).expect("the closed form's too");
        assert!((c.position.0 - p.position.0).abs() < 1e-6, "{p:?} {c:?}");
        n += 1;
    }
    assert_eq!(
        n,
        (0..e.slots())
            .filter(|&k| particle_at(&e, k, 2.0).is_some())
            .count()
    );
}

#[test]
fn a_full_pool_replaces_its_oldest() {
    let e = mover(10.0);
    let s = run(&e, &Simulation::new(3), &CALM, Affine::IDENTITY, 1.0);
    let ages: Vec<f64> = live(&s).iter().map(|p| p.age).collect();
    assert_eq!(ages.len(), 3);
    assert!(ages.iter().all(|&a| a < 0.25), "the newest three: {ages:?}");
}

#[test]
fn hitstop_holds_it_and_a_jump_starts_it_again() {
    let e = mover(5.0);
    let sim = Simulation::new(100);
    let mut s = run(&e, &sim, &CALM, Affine::IDENTITY, 1.0);
    let before = s.clone();
    s.step(&e, &sim, &CALM, Affine::IDENTITY, 1.0);
    assert_eq!(s, before, "the same time changes nothing");
    s.step(&e, &sim, &CALM, Affine::IDENTITY, 5.0);
    assert_eq!(
        s.particles().count(),
        0,
        "more than a second on starts again"
    );
}

#[test]
fn world_space_particles_stay_where_they_were_born() {
    let e = Emitter::new(72, 10.0, 5.0);
    let sim = Simulation {
        world_space: true,
        ..Simulation::new(100)
    };
    let mut s = Simulator::new();
    s.step(&e, &sim, &CALM, Transform::at(100.0, 0.0).matrix(), 0.0);
    s.step(&e, &sim, &CALM, Transform::at(100.0, 0.0).matrix(), 0.1);
    // The emitter moves away; its particle stays at x 100.
    s.step(&e, &sim, &CALM, Transform::at(200.0, 0.0).matrix(), 0.2);
    let xs: Vec<f64> = live(&s).iter().map(|p| p.position.0).collect();
    assert!(xs.contains(&100.0), "{xs:?}");
    assert!(
        xs.contains(&200.0),
        "the new one is born where it is now: {xs:?}"
    );
}

#[test]
fn particles_bounce_off_the_scene_and_stay_out_of_it() {
    // A floor at y 10 (the distance falls to 0 there and below it).
    let floor = |p: (f64, f64)| 10.0 - p.1;
    let around = Surroundings {
        wind: (1.0, 0.0),
        distance: Some(&floor),
    };
    let e = Emitter {
        gravity: (0.0, 100.0),
        ..Emitter::new(73, 2.0, 3.0)
    };
    let sim = Simulation {
        collide: Some(SceneCollide {
            radius: 1.0,
            restitution: 0.5,
            friction: 0.0,
        }),
        ..Simulation::new(10)
    };
    let mut s = Simulator::new();
    let mut bounced = false;
    for k in 0..=180 {
        s.step(&e, &sim, &around, Affine::IDENTITY, k as f64 / 60.0);
        for p in s.particles() {
            assert!(p.position.1 <= 9.0 + 1e-9, "kept its radius out: {p:?}");
            bounced |= p.velocity.1 < -1.0;
        }
    }
    assert!(bounced, "something bounced back up");
}

#[test]
fn wind_and_fields_push() {
    let still = Emitter::new(74, 10.0, 2.0);
    let windy = Simulation {
        wind: 50.0,
        ..Simulation::new(100)
    };
    let around = Surroundings {
        wind: (1.0, 1.0),
        distance: None,
    };
    let s = run(&still, &windy, &around, Affine::IDENTITY, 1.0);
    assert!(
        s.particles().all(|p| p.age == 0.0 || p.position.0 > 0.0),
        "pushed along +x"
    );
    let pull = Simulation {
        fields: [
            Some(Field::Attractor {
                at: (0.0, 50.0),
                strength: 100.0,
                radius: 100.0,
            }),
            None,
            None,
            None,
        ],
        ..Simulation::new(100)
    };
    let s = run(&still, &pull, &CALM, Affine::IDENTITY, 1.0);
    assert!(
        s.particles().all(|p| p.age == 0.0 || p.position.1 > 0.0),
        "pulled toward y 50"
    );
    let swirl = Simulation {
        fields: [
            Some(Field::Vortex {
                at: (0.0, 50.0),
                strength: 100.0,
                radius: 100.0,
            }),
            None,
            None,
            None,
        ],
        ..Simulation::new(100)
    };
    let s = run(&still, &swirl, &CALM, Affine::IDENTITY, 1.0);
    // At the origin the centre is straight down (+y): a swirl pushes across it, along -x.
    assert!(
        s.particles().all(|p| p.age == 0.0 || p.position.0 < 0.0),
        "swirled"
    );
}
