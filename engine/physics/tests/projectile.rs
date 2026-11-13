//! M9 step 6: a projectile's step. A `Projectile` is a flight in progress: its arc, how long
//! it has flown, how many targets it may still pass through and which it already has. Each
//! step moves it along the arc's chord for that step, and returns what it hit, in order.
//!
//! Speeds and step sizes here are powers of two apart (320 units a second, 64 steps a second),
//! and most flights have no gravity, so positions and times are exact and can be compared with
//! `assert_eq!`.
//!
//! Written before the code and first run on 2026-11-12. `a_projectile_is_a_sphere_against_walls_and_cards`
//! was written for the sphere (2026-11-12) before the projectile became one.

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_physics::{
    Aabb, Actor, Chord, HeightSpan, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileHit,
    ProjectileKind, SolidBox, SolidId, SolidRef, Solids, Struck, Trajectory, Zone,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const SHOTS: u32 = 1 << 1;
const GAME: u32 = 1 << 0;
const DT: f64 = 1.0 / 64.0;
const NO_WIND: Vec2 = Vec2::ZERO;
const ME: u32 = 1000;
const TURKEY: u32 = 7;
const DEER: u32 = 3;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// A point that nothing slows and nothing pulls down, stopped by walls, hitting game.
fn bolt() -> ProjectileKind {
    ProjectileKind {
        gravity: Vec3::ZERO,
        drag: 0.0,
        half: 0.0,
        pierce: 0,
        solid_mask: WALLS,
        target_mask: GAME,
    }
}

/// Launched from (0, 0, 1) along +y at 320 units a second: 5 units a step.
fn launch(kind: &ProjectileKind) -> Projectile<u32> {
    Projectile::launch(kind, v(0.0, 0.0, 1.0), v(0.0, 320.0, 0.0), NO_WIND)
}

fn wall_at_y(y: i32) -> Solids {
    let wall = SolidBox {
        aabb: Aabb::new(IVec2::new(-50, y), IVec2::new(100, 2)),
        layer: WALLS,
        height: None,
    };
    Solids::new(vec![wall], None, 16)
}

fn nothing() -> Solids {
    Solids::new(Vec::new(), None, 16)
}

fn body() -> HurtShape {
    HurtShape::new(vec![Zone {
        name: "body",
        min: v2(-2.0, 0.0),
        max: v2(2.0, 2.0),
        multiplier: 1.0,
        priority: 0,
    }])
}

/// A still card across the line of fire, from `near` to `far` along y.
fn target(key: u32, near: f64, far: f64, shape: &HurtShape) -> HurtTarget<'_, u32> {
    let anchor = v(0.0, 0.5 * (near + far), 0.0);
    HurtTarget {
        key,
        layer: GAME,
        card: HurtCard::facing(anchor, anchor, v2(0.0, 1.0), 0.5 * (far - near)),
        shape,
        pose: None,
    }
}

const NO_TARGETS: [HurtTarget<u32>; 0] = [];

#[test]
fn a_launched_projectile_is_at_its_origin_with_its_pierce_count() {
    let kind = ProjectileKind {
        pierce: 2,
        ..bolt()
    };
    let p = launch(&kind);
    assert_eq!(p.position(), v(0.0, 0.0, 1.0));
    assert_eq!(p.velocity(), v(0.0, 320.0, 0.0));
    assert_eq!(p.time, 0.0);
    assert_eq!(p.arc_start, 0.0);
    assert_eq!(p.pierce_left, 2);
    assert!(p.passed.is_empty());
    assert!(!p.stopped);
    assert_eq!(
        p.trajectory,
        Trajectory::new(v(0.0, 0.0, 1.0), v(0.0, 320.0, 0.0), Vec3::ZERO)
    );
}

#[test]
fn a_free_flight_follows_its_arc_exactly() {
    let kind = ProjectileKind {
        gravity: v(0.0, 0.0, -981.0),
        ..bolt()
    };
    let origin = v(3.0, -2.0, 150.0);
    let velocity = v(40.0, 300.0, 120.0);
    let mut p: Projectile<u32> = Projectile::launch(&kind, origin, velocity, NO_WIND);
    let arc = Trajectory::new(origin, velocity, kind.gravity);
    let mut last_end = origin;
    for n in 1..=128 {
        let chord = p.chord(&kind, DT, NO_WIND);
        // Each step's move starts exactly where the last one ended.
        assert_eq!(chord.from, last_end);
        assert_eq!(chord.from, p.position());
        assert_eq!(chord.half, kind.half);
        assert_eq!((chord.solid_mask, chord.target_mask), (WALLS, GAME));
        let hits = p.step(ME, &kind, DT, NO_WIND, &nothing(), NO_TARGETS);
        assert!(hits.is_empty());
        assert_eq!(p.time, n as f64 / 64.0);
        let expected = arc.position(n as f64 / 64.0);
        assert_eq!(p.position(), expected);
        assert_eq!(chord.to, expected);
        assert_eq!(p.velocity(), arc.velocity_at(n as f64 / 64.0));
        last_end = chord.to;
    }
    assert!(!p.stopped);
}

#[test]
fn the_step_size_does_not_change_where_a_flight_is() {
    let kind = ProjectileKind {
        gravity: v(0.0, 0.0, -981.0),
        drag: 0.3,
        ..bolt()
    };
    let fly = |steps: u32| {
        let mut p: Projectile<u32> = Projectile::launch(
            &kind,
            v(0.0, 0.0, 150.0),
            v(40.0, 300.0, 120.0),
            v2(5.0, 0.0),
        );
        let dt = 2.0 / steps as f64;
        for _ in 0..steps {
            p.step(ME, &kind, dt, v2(5.0, 0.0), &nothing(), NO_TARGETS);
        }
        (p.time, p.position())
    };
    // 2 seconds in 128, 256 and 64 steps: the step sizes are exact, so the times are too.
    assert_eq!(fly(128), fly(256));
    assert_eq!(fly(128), fly(64));
    assert_eq!(fly(128).0, 2.0);
}

#[test]
fn a_wall_stops_the_projectile_where_its_path_meets_it() {
    let kind = bolt();
    let solids = wall_at_y(12);
    let mut p = launch(&kind);
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS)
            .is_empty()
    );
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS)
            .is_empty()
    );
    assert_eq!(p.position(), v(0.0, 10.0, 1.0));
    // The third step goes from y = 10 to 15 and meets the wall two fifths of the way.
    let hits = p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS);
    let when = 2.0 / 64.0 + DT * 0.4;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].projectile, ME);
    assert_eq!(hits[0].what, Struck::Solid(SolidRef::Box(SolidId(0))));
    assert_eq!(hits[0].time, when);
    assert!(hits[0].stopped);
    assert!((hits[0].point - v(0.0, 12.0, 1.0)).length() < 1.0e-12);
    assert!(p.stopped);
    assert_eq!(p.time, when);
    assert!((p.position() - v(0.0, 12.0, 1.0)).length() < 1.0e-12);
    // A stopped projectile stays where it is.
    let before = p.clone();
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS)
            .is_empty()
    );
    assert_eq!(p, before);
    // A layer it doesn't collide with is flown through.
    let ghost = ProjectileKind {
        solid_mask: SHOTS,
        ..bolt()
    };
    let mut p = launch(&ghost);
    for _ in 0..10 {
        assert!(
            p.step(ME, &ghost, DT, NO_WIND, &solids, NO_TARGETS)
                .is_empty()
        );
    }
    assert!(!p.stopped);
}

#[test]
fn a_projectile_is_a_sphere_against_walls_and_cards() {
    // Since 2026-11-12 (`DECISIONS.md`, "Track G, choices revisited in the M9, M3 and M13
    // demos", M9 item 6) a projectile is a sphere of radius `half`.
    let kind = ProjectileKind {
        half: 1.0,
        ..bolt()
    };
    // A wall from y = 20 to 22, x up to 50, 10 high. A ball of radius 1 passing 0.75 beyond
    // its end and 0.75 over its top is 1.06 from its corner edge: it flies on (a cube of half
    // size 1 would have been stopped).
    let low_wall = SolidBox {
        aabb: Aabb::new(IVec2::new(-50, 20), IVec2::new(100, 2)),
        layer: WALLS,
        height: Some(HeightSpan::new(0, 10)),
    };
    let solids = Solids::new(vec![low_wall], None, 16);
    let fly = |at: Vec3| {
        let mut p: Projectile<u32> = Projectile::launch(&kind, at, v(0.0, 320.0, 0.0), NO_WIND);
        let mut hits = Vec::new();
        for _ in 0..10 {
            hits.extend(p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS));
        }
        hits
    };
    assert!(fly(v(50.75, 0.0, 10.75)).is_empty());
    // 0.5 beyond and 0.5 over it is 0.71 from the edge: stopped once its centre is within
    // sqrt(1 - 0.5) = 0.71 of the wall's near face along y.
    let hits = fly(v(50.5, 0.0, 10.5));
    assert_eq!(hits.len(), 1);
    assert!(hits[0].stopped);
    let y = 20.0 - 0.5f64.sqrt();
    assert!(
        (hits[0].point - v(50.5, y, 10.5)).length() < 1.0e-9,
        "{hits:?}"
    );

    // A fast ball doesn't tunnel through a thin card: 1,000 units a step against a card 0.02
    // thick, with neither end of the step near it.
    let small = ProjectileKind {
        half: 0.05,
        ..bolt()
    };
    let shape = body();
    let thin = target(DEER, 499.99, 500.01, &shape);
    let mut p = launch(&small);
    let fast = v(0.0, 64_000.0, 0.0);
    p = Projectile {
        trajectory: Trajectory::new(v(0.0, -300.0, 1.0), fast, Vec3::ZERO),
        ..p
    };
    let hits = p.step(ME, &small, DT, NO_WIND, &nothing(), [thin]);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].what, Struck::Target { key: DEER, zone: 0 });
    assert!((hits[0].point.y - 499.94).abs() < 1.0e-9, "{hits:?}");
}

#[test]
fn a_wall_exactly_at_a_steps_end_is_hit_once_at_the_start_of_the_next() {
    let kind = bolt();
    let solids = wall_at_y(10);
    let mut p = launch(&kind);
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS)
            .is_empty()
    );
    // The second step ends on the wall's face: only touching.
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS)
            .is_empty()
    );
    assert!(!p.stopped);
    let hits = p.step(ME, &kind, DT, NO_WIND, &solids, NO_TARGETS);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].time, 2.0 / 64.0);
    assert_eq!(hits[0].point, v(0.0, 10.0, 1.0));
    assert!(p.stopped);
}

#[test]
fn a_target_stops_a_projectile_with_no_pierce() {
    let kind = bolt();
    let shape = body();
    let targets = [
        target(DEER, 17.0, 18.0, &shape),
        target(TURKEY, 7.0, 8.0, &shape),
    ];
    let mut p = launch(&kind);
    assert!(
        p.step(ME, &kind, DT, NO_WIND, &nothing(), targets)
            .is_empty()
    );
    let hits = p.step(ME, &kind, DT, NO_WIND, &nothing(), targets);
    assert_eq!(
        hits,
        vec![ProjectileHit {
            projectile: ME,
            what: Struck::Target {
                key: TURKEY,
                zone: 0
            },
            point: hits[0].point,
            time: 1.0 / 64.0 + DT * 0.4,
            stopped: true,
        }]
    );
    assert!((hits[0].point - v(0.0, 7.0, 1.0)).length() < 1.0e-12);
    assert!(p.stopped);
    assert_eq!(p.pierce_left, 0);
}

#[test]
fn a_piercing_projectile_passes_through_and_is_stopped_by_the_next_target() {
    let kind = ProjectileKind {
        pierce: 1,
        ..bolt()
    };
    let shape = body();
    let solids = wall_at_y(30);
    // The turkey is thick: from y = 7 to 15, so the projectile is still inside it a step later.
    let targets = [
        target(DEER, 17.0, 18.0, &shape),
        target(TURKEY, 7.0, 15.0, &shape),
    ];
    let mut p = launch(&kind);
    assert!(p.step(ME, &kind, DT, NO_WIND, &solids, targets).is_empty());
    // Step 2, y = 5 to 10: into the turkey, and on through it.
    let hits = p.step(ME, &kind, DT, NO_WIND, &solids, targets);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].what,
        Struck::Target {
            key: TURKEY,
            zone: 0
        }
    );
    assert!(!hits[0].stopped);
    assert_eq!(hits[0].time, 1.0 / 64.0 + DT * 0.4);
    assert!(!p.stopped);
    assert_eq!(p.pierce_left, 0);
    assert_eq!(p.passed, vec![TURKEY]);
    assert_eq!(p.time, 2.0 / 64.0);
    // Step 3, y = 10 to 15: still inside the turkey, which is not hit again.
    assert!(p.step(ME, &kind, DT, NO_WIND, &solids, targets).is_empty());
    // Step 4, y = 15 to 20: the deer, with no pierce left.
    let hits = p.step(ME, &kind, DT, NO_WIND, &solids, targets);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].what, Struck::Target { key: DEER, zone: 0 });
    assert!(hits[0].stopped);
    assert_eq!(hits[0].time, 3.0 / 64.0 + DT * 0.4);
    assert!(p.stopped);
    assert_eq!(p.passed, vec![TURKEY]);
}

#[test]
fn two_targets_in_one_step_come_back_in_order() {
    let kind = ProjectileKind {
        pierce: 5,
        ..bolt()
    };
    let shape = body();
    let solids = wall_at_y(9);
    // Step 2 goes from y = 5 to 10: the turkey at 6, the deer at 8, then the wall at 9.
    let targets = [
        target(DEER, 8.0, 8.5, &shape),
        target(TURKEY, 6.0, 6.5, &shape),
    ];
    let mut p = launch(&kind);
    assert!(p.step(ME, &kind, DT, NO_WIND, &solids, targets).is_empty());
    let hits = p.step(ME, &kind, DT, NO_WIND, &solids, targets);
    let what: Vec<Struck<u32>> = hits.iter().map(|h| h.what).collect();
    assert_eq!(
        what,
        vec![
            Struck::Target {
                key: TURKEY,
                zone: 0
            },
            Struck::Target { key: DEER, zone: 0 },
            Struck::Solid(SolidRef::Box(SolidId(0))),
        ]
    );
    let stops: Vec<bool> = hits.iter().map(|h| h.stopped).collect();
    assert_eq!(stops, [false, false, true]);
    assert!(hits[0].time < hits[1].time && hits[1].time < hits[2].time);
    assert_eq!(p.pierce_left, 3);
    assert_eq!(p.passed, vec![TURKEY, DEER]);
    assert!(p.stopped);
    assert_eq!(p.time, hits[2].time);
}

#[test]
fn steady_wind_keeps_one_arc_and_a_change_of_wind_starts_a_new_one() {
    let arrow = ProjectileKind {
        gravity: v(0.0, 0.0, -981.0),
        drag: 0.5,
        ..bolt()
    };
    let (origin, velocity) = (v(0.0, 0.0, 150.0), v(0.0, 3000.0, 400.0));
    let breeze = v2(300.0, 0.0);
    let gust = v2(-200.0, 100.0);
    let mut p: Projectile<u32> = Projectile::launch(&arrow, origin, velocity, breeze);
    let first = Trajectory::with_drag(origin, velocity, arrow.gravity, 0.5, v(300.0, 0.0, 0.0));
    for n in 1..=32 {
        p.step(ME, &arrow, DT, breeze, &nothing(), NO_TARGETS);
        assert_eq!(p.position(), first.position(n as f64 / 64.0));
        assert_eq!(p.arc_start, 0.0);
    }
    assert_eq!(p.trajectory, first);
    // The wind changes after half a second: a new arc from that point and velocity.
    let second = first.restarted(0.5, v(-200.0, 100.0, 0.0));
    for n in 1..=32 {
        p.step(ME, &arrow, DT, gust, &nothing(), NO_TARGETS);
        assert_eq!(p.arc_start, 0.5);
        assert_eq!(p.time, 0.5 + n as f64 / 64.0);
        assert_eq!(p.position(), second.position(n as f64 / 64.0));
    }
    assert_eq!(p.trajectory, second);
    // The gust pushes the arrow back toward -x compared with the steady breeze.
    assert!(p.position().x < first.position(1.0).x);
}

#[test]
fn wind_does_nothing_to_a_projectile_without_drag() {
    let ball = ProjectileKind {
        gravity: v(0.0, 0.0, -981.0),
        ..bolt()
    };
    let (origin, velocity) = (v(0.0, 0.0, 150.0), v(0.0, 3000.0, 400.0));
    let mut p: Projectile<u32> = Projectile::launch(&ball, origin, velocity, v2(300.0, 0.0));
    let arc = Trajectory::new(origin, velocity, ball.gravity);
    for n in 1..=64 {
        let wind = if n % 2 == 0 {
            v2(300.0, 0.0)
        } else {
            v2(-500.0, 250.0)
        };
        p.step(ME, &ball, DT, wind, &nothing(), NO_TARGETS);
        assert_eq!(p.position(), arc.position(n as f64 / 64.0));
        assert_eq!(p.arc_start, 0.0);
    }
}

#[test]
fn a_lobbed_ball_lands_on_a_floor_that_only_shots_meet() {
    // The floor is a solid on a shot-only layer just under height 0: it stops projectiles and
    // leaves walkers alone.
    let floor = SolidBox {
        aabb: Aabb::new(IVec2::new(-10_000, -10_000), IVec2::new(20_000, 20_000)),
        layer: SHOTS,
        height: Some(HeightSpan::new(-50, 0)),
    };
    let solids = Solids::new(vec![floor], None, 2_000);
    let ball = ProjectileKind {
        gravity: v(0.0, 0.0, -981.0),
        solid_mask: WALLS | SHOTS,
        ..bolt()
    };
    let (origin, velocity) = (v(0.0, 0.0, 150.0), v(0.0, 2000.0, 300.0));
    let mut p: Projectile<u32> = Projectile::launch(&ball, origin, velocity, NO_WIND);
    let mut landed = Vec::new();
    for _ in 0..200 {
        landed = p.step(ME, &ball, 1.0 / 60.0, NO_WIND, &solids, NO_TARGETS);
        if p.stopped {
            break;
        }
    }
    assert_eq!(landed.len(), 1);
    assert_eq!(landed[0].what, Struck::Solid(SolidRef::Box(SolidId(0))));
    assert!(landed[0].point.z.abs() < 1.0e-9, "{:?}", landed[0].point);
    // The true landing time solves 150 + 300 t - 490.5 t^2 = 0. The step's straight chord
    // sags under the arc by at most g dt^2 / 8, so the time read off it is close.
    let exact = (300.0 + (300.0f64 * 300.0 + 4.0 * 490.5 * 150.0).sqrt()) / 981.0;
    assert!(
        (landed[0].time - exact).abs() < 1.0e-4,
        "{}",
        landed[0].time
    );
    assert!((landed[0].point.y - 2000.0 * exact).abs() < 0.2);
    // A walker whose mask leaves the shot layer out crosses the same ground freely.
    let mut walker = Actor::new(IVec2::new(0, 0), IVec2::new(10, 10), 1, WALLS);
    assert_eq!(walker.move_x(25.0, &solids), None);
    assert_eq!(walker.pos, IVec2::new(25, 0));
}

#[test]
fn a_projectile_hashes_its_state_in_order() {
    let kind = ProjectileKind {
        pierce: 1,
        ..bolt()
    };
    let shape = body();
    let targets = [target(TURKEY, 7.0, 8.0, &shape)];
    let mut p = launch(&kind);
    p.step(ME, &kind, DT, NO_WIND, &nothing(), targets);
    p.step(ME, &kind, DT, NO_WIND, &nothing(), targets);
    assert_eq!(p.passed, vec![TURKEY]);
    let mut expected = StateHasher::new();
    p.trajectory.hash_state(&mut expected);
    p.arc_start.hash_state(&mut expected);
    p.time.hash_state(&mut expected);
    p.pierce_left.hash_state(&mut expected);
    p.passed.hash_state(&mut expected);
    p.stopped.hash_state(&mut expected);
    assert_eq!(state_hash(&p), expected.finish());
    // The list of targets passed through is part of the state.
    let mut other = p.clone();
    other.passed.clear();
    assert_ne!(state_hash(&p), state_hash(&other));
}

/// Two zones for the footprint cases.
fn blocks() -> HurtShape {
    let zone = |name, min, max| Zone {
        name,
        min,
        max,
        multiplier: 1.0,
        priority: 0,
    };
    HurtShape::new(vec![
        zone("low", v2(-30.0, 0.0), v2(30.0, 20.0)),
        zone("top", v2(5.0, 35.0), v2(20.0, 50.0)),
    ])
    // A frame on which the top zone reaches far to the left: footprints must cover it too.
    .with_frame(
        engine_core::animation::ClipId(1),
        0,
        1,
        v2(-45.0, 0.0),
        v2(-35.0, 9.0),
    )
}

#[test]
fn footprints_overlap_whenever_a_chord_hits_a_card() {
    // The broadphase helpers: a game puts each card's footprint in an `ActorGrid` and asks it
    // with each chord's footprint. They must never lose a hit.
    let shape = blocks();
    let mut rng = Pcg32::new(1621, 15);
    let (mut hits, mut near_misses) = (0, 0);
    for case in 0..20_000 {
        let point = |rng: &mut Pcg32, reach: f64| {
            v(
                rng.range_f64(-reach, reach),
                rng.range_f64(-reach, reach),
                rng.range_f64(-10.0, 60.0),
            )
        };
        let anchor = point(&mut rng, 40.0);
        let previous = anchor + point(&mut rng, 15.0) * 0.5;
        let angle = rng.range_f64(-3.1, 3.1);
        let forward = v2(engine_core::math::cos(angle), engine_core::math::sin(angle));
        let card = HurtCard::facing(
            v(anchor.x, anchor.y, 0.0),
            v(previous.x, previous.y, 0.0),
            forward,
            rng.range_f64(0.0, 6.0),
        );
        let chord = Chord {
            from: point(&mut rng, 90.0),
            to: point(&mut rng, 90.0),
            half: [0.0, 0.5, 3.0][case % 3],
            solid_mask: 0,
            target_mask: GAME,
        };
        let pose = [None, Some((engine_core::animation::ClipId(1), 0))][case % 2];
        let overlap = chord.footprint().overlaps(&card.footprint(&shape));
        if card
            .sweep(&shape, pose, chord.from, chord.to, chord.half)
            .is_some()
        {
            hits += 1;
            assert!(overlap, "case {case}: {chord:?} hits {card:?}");
        } else if !overlap {
            near_misses += 1;
        }
    }
    // The helpers are worth having only if they also rule moves out.
    assert!(hits >= 200, "{hits} hits");
    assert!(near_misses >= 200, "{near_misses} moves ruled out");
}

#[test]
fn footprints_are_whole_unit_boxes_around_the_move_and_the_card() {
    let chord = Chord {
        from: v(2.5, -3.5, 9.0),
        to: v(7.25, 1.5, 4.0),
        half: 0.0,
        solid_mask: 0,
        target_mask: 0,
    };
    assert_eq!(
        chord.footprint(),
        Aabb::new(IVec2::new(2, -4), IVec2::new(6, 6))
    );
    // A projectile with size reaches one and a half times its half size further, which covers
    // a cube turned to any card.
    let fat = Chord { half: 2.0, ..chord };
    assert_eq!(
        fat.footprint(),
        Aabb::new(IVec2::new(-1, -7), IVec2::new(12, 12))
    );
    // A card facing along +y whose zones reach 45 to its left (on one frame) and 30 to its
    // right, 2.25 thick either side, moving from x = 10.5 to x = 20.5.
    let card = HurtCard::facing(v(20.5, 100.5, 0.0), v(10.5, 100.5, 0.0), v2(0.0, 1.0), 2.25);
    assert_eq!(
        card.footprint(&blocks()),
        Aabb::new(IVec2::new(-35, 98), IVec2::new(86, 5))
    );
}
