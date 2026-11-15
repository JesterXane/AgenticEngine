//! The glue's side of the animals' jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the
//! animals' jitter"): harvest-1621's motion log traced its animals' jitter to causes in the
//! engine, each fixed as a setting a game turns on. These tests drive the glue's `steer` with
//! each one on, beside the same world with it off.

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, AwarenessSettings, HearingSettings, ScentSettings, SightRays, SightSettings,
    Stature,
};
use engine_behavior::steer::{
    FlockSettings, HeadingSettings, LeaderSettings, Vehicle, WanderSettings,
};
use engine_core::math::acos;
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Crowd, DiceSeed, Drive, FixedDt, Key, Keys, Kind, Moved, Scenery, SenseKind, SenseKinds,
    Showing, Steering, StepNow, Velocity, move_bodies, steer,
};
use engine_physics::{Aabb, Actor, ActorGrid, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SPEED: f64 = 60.0;
const FORCE: f64 = 600.0;

/// One kind that senses nothing, flocks with nothing, follows nothing and wanders nowhere, so
/// only what a test turns on steers it.
fn kind() -> SenseKind {
    SenseKind {
        sight: SightSettings { zones: Vec::new() },
        rays: SightRays::new(0),
        scent: ScentSettings {
            still_radius: 0.0,
            carry: 0.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 1.0,
            rate: 0.0,
        },
        hearing: HearingSettings {
            threshold: 1.0,
            gain: 0.0,
            max_noises: 0,
        },
        awareness: AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: 0.0,
            decay: 0.0,
            hold_steps: 0,
            memory_slots: 1,
            forget_steps: 1,
        },
        alarm: AlarmSettings {
            call_loudness: 0.0,
            contagion: 0.0,
            spread_steps: 0,
            call_gap_steps: 0,
        },
        flock: FlockSettings {
            radius: 0.0,
            neighbors: 0,
            personal_space: 0.0,
            separation: 0.0,
            alignment: 0.0,
            cohesion: 0.0,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 0.0,
            slowing_distance: 1.0,
            clear_ahead: 0.0,
            clear_half_width: 0.0,
        },
        wander: WanderSettings {
            distance: 0.0,
            radius: 0.0,
            jitter: 0.0,
        },
        eye_height: 1.0,
        stature: Stature {
            base: 0.0,
            height: 1.0,
        },
        avoid_seconds: 1.0,
        heading: HeadingSettings::FREE,
    }
}

/// A world with `kind` as kind 0, and `steer` then `move_bodies` scheduled.
fn world(kind: SenseKind) -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(1));
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 64)));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(2000, 2000)),
        64,
    )));
    world.insert_resource(Showing::default());
    world.insert_resource(SenseKinds(vec![kind]));
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, steer);
    phases.add(Phase::Physics, move_bodies);
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// An animal of kind 0, 20 across, its corner at `at`, heading along +x at `velocity`.
fn animal(world: &mut World, key: u32, at: IVec2, velocity: Vec2) -> Entity {
    let mut car = Vehicle::new(Vec2::new(1.0, 0.0), FORCE, SPEED);
    car.velocity = velocity;
    world.spawn((
        Key(key),
        Kind(0),
        Body(Actor::new(at, IVec2::new(20, 20), 1, 0)),
        Velocity(Vec2::ZERO),
        Moved::default(),
        Steering(car),
        Drive {
            top_speed: SPEED,
            ..Drive::default()
        },
    ))
}

fn car(world: &World, e: Entity) -> Vehicle {
    world.get::<Steering>(e).unwrap().0
}

/// The angle between two unit vectors, radians.
fn angle(a: Vec2, b: Vec2) -> f64 {
    acos(a.dot(b).clamp(-1.0, 1.0))
}

// Fix 3: the heading follows the kind's heading settings.

/// An animal standing still, facing +x, made to flee from a threat straight ahead of it: the
/// headings it takes over `steps` steps.
fn turning_round(heading: HeadingSettings, steps: usize) -> Vec<Vec2> {
    let (mut world, mut phases) = world(SenseKind { heading, ..kind() });
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    world.get_mut::<Drive>(e).unwrap().flee_from = Some(Vec2::new(1100.0, 1010.0));
    (0..steps)
        .map(|_| {
            phases.run_step(&mut world);
            car(&world, e).heading
        })
        .collect()
}

#[test]
fn with_free_heading_settings_a_fleeing_animal_turns_round_in_a_step() {
    let headings = turning_round(HeadingSettings::FREE, 1);
    assert!(
        angle(headings[0], Vec2::new(-1.0, 0.0)) < 1e-6,
        "{headings:?}"
    );
}

#[test]
fn with_a_turn_rate_the_heading_turns_round_at_that_rate() {
    // Half a turn a second: a half turn takes a second, at most PI / 120 a step.
    let rate = PI;
    let headings = turning_round(
        HeadingSettings {
            turn_rate: rate,
            ..HeadingSettings::FREE
        },
        80,
    );
    let mut before = Vec2::new(1.0, 0.0);
    for (step, h) in headings.iter().enumerate() {
        assert!(
            angle(before, *h) <= rate * DT + 1e-9,
            "step {step}: turned {} from {before:?} to {h:?}",
            angle(before, *h)
        );
        before = *h;
    }
    // Half way round after half a second, all the way round by the end.
    assert!((angle(headings[29], Vec2::new(1.0, 0.0)) - PI / 2.0).abs() < 1e-6);
    assert!(angle(headings[79], Vec2::new(-1.0, 0.0)) < 1e-6);
}

#[test]
fn below_the_kinds_min_speed_the_heading_holds() {
    // A threat straight ahead with a top speed of 0.5: it backs away slower than 1 and keeps
    // facing the way it faced.
    let (mut world, mut phases) = world(SenseKind {
        heading: HeadingSettings {
            min_speed: 1.0,
            ..HeadingSettings::FREE
        },
        ..kind()
    });
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    {
        let drive = world.get_mut::<Drive>(e).unwrap();
        drive.flee_from = Some(Vec2::new(1100.0, 1010.0));
        drive.top_speed = 0.5;
    }
    for _ in 0..30 {
        phases.run_step(&mut world);
    }
    assert!(car(&world, e).velocity.x < 0.0);
    assert_eq!(car(&world, e).heading, Vec2::new(1.0, 0.0));
}
