//! The glue's steering avoids obstacles (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue: steering
//! avoids obstacles"): an `Obstacle` on an entity with a `Body` is a circle at its middle that
//! every steered animal but itself curves round, through engine-behavior's `avoid_obstacles`,
//! first in the budget.

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, AwarenessSettings, HearingSettings, ScentSettings, SightRays, SightSettings,
    Stature,
};
use engine_behavior::steer::{
    FlockSettings, LeaderSettings, Obstacle as Circle, Swerve, Vehicle, WanderSettings,
    avoid_obstacles, flee,
};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Crowd, DiceSeed, Drive, FixedDt, Key, Keys, Kind, Moved, Obstacle, Scenery, SenseKind,
    SenseKinds, Showing, Steering, StepNow, Velocity, move_bodies, steer,
};
use engine_physics::{Aabb, Actor, ActorGrid, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SPEED: f64 = 60.0;

fn kinds() -> SenseKinds {
    SenseKinds(vec![SenseKind {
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
        // No neighbours, so only the obstacle steers.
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
            gain: 1.0,
            swerve: Swerve::Full,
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
        avoid_seconds: 1.5,
        contain: None,
        swerve: Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    }])
}

fn world() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(1));
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 64)));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(1000, 400)),
        64,
    )));
    world.insert_resource(Showing::default());
    world.insert_resource(kinds());
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, steer);
    phases.add(Phase::Physics, move_bodies);
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// An animal walking right at `SPEED` along y = `y`, with nothing but its momentum.
fn walker(world: &mut World, key: u32, y: i32) -> Entity {
    let mut car = Vehicle::new(Vec2::new(1.0, 0.0), 300.0, SPEED);
    car.velocity = Vec2::new(SPEED, 0.0);
    world.spawn((
        Key(key),
        Kind(0),
        Body(Actor::new(IVec2::new(40, y), IVec2::new(20, 20), 1, 0)),
        Velocity(Vec2::ZERO),
        Moved::default(),
        Steering(car),
        Drive {
            top_speed: SPEED,
            ..Drive::default()
        },
    ))
}

/// A still obstacle: a body with an `Obstacle`, its middle at (300, 200 + 5).
fn post(world: &mut World, key: u32, radius: f64) -> Entity {
    world.spawn((
        Key(key),
        Body(Actor::new(IVec2::new(290, 195), IVec2::new(20, 20), 0, 0)),
        Obstacle { radius },
    ))
}

/// The nearest the walker's middle came to (300, 205), and where it ended.
fn walk(with_post: bool) -> (f64, Vec2) {
    let (mut world, mut phases) = world();
    let e = walker(&mut world, 0, 190);
    if with_post {
        post(&mut world, 1, 30.0);
    }
    let centre = Vec2::new(300.0, 205.0);
    let mut nearest = f64::INFINITY;
    for _ in 0..600 {
        phases.run_step(&mut world);
        let at = world.get::<Body>(e).unwrap().middle();
        nearest = nearest.min((at - centre).length());
    }
    (nearest, world.get::<Body>(e).unwrap().middle())
}

#[test]
fn an_animal_curves_round_an_obstacle_it_would_have_walked_through() {
    let (straight, _) = walk(false);
    assert!(
        straight < 10.0,
        "without the obstacle it walks through: {straight}"
    );
    let (nearest, end) = walk(true);
    // Its own half width (10) plus the obstacle's radius (30): it never touches.
    assert!(
        nearest > 40.0,
        "it should curve round: came within {nearest}"
    );
    assert!(end.x > 400.0, "and carry on past it: ended at {end:?}");
}

#[test]
fn steer_puts_the_obstacle_first_in_the_budget_by_the_animals_half_width() {
    let (mut world, mut phases) = world();
    let e = walker(&mut world, 0, 190);
    post(&mut world, 1, 30.0);
    // Fleeing from behind too: the obstacle comes first, so it takes the budget before flee.
    let threat = Vec2::new(200.0, 200.0);
    world.get_mut::<Drive>(e).unwrap().flee_from = Some(threat);
    // Close enough to be in the corridor on the first step.
    world.get_mut::<Body>(e).unwrap().0.pos = IVec2::new(240, 190);
    let car = world.get::<Steering>(e).unwrap().0;
    let pos = world.get::<Body>(e).unwrap().middle();
    phases.run_step(&mut world);
    let mut expected = car;
    let mut budget = expected.budget(DT);
    budget.add(avoid_obstacles(
        pos,
        &expected,
        10.0,
        1.5,
        &[Circle {
            center: Vec2::new(300.0, 205.0),
            radius: 30.0,
        }],
        Swerve::Full,
    ));
    budget.add(flee(pos, &expected, threat));
    let velocity = expected.steer(budget.total(), DT);
    assert_ne!(velocity, car.velocity, "the obstacle should steer it");
    assert_eq!(world.get::<Steering>(e).unwrap().0, expected);
    assert_eq!(world.get::<Velocity>(e), Some(&Velocity(velocity)));
}

#[test]
fn an_animal_doesnt_avoid_its_own_obstacle() {
    let (mut world, mut phases) = world();
    let e = walker(&mut world, 0, 190);
    world.insert(e, Obstacle { radius: 30.0 });
    let car = world.get::<Steering>(e).unwrap().0;
    for _ in 0..30 {
        phases.run_step(&mut world);
    }
    assert_eq!(world.get::<Steering>(e).unwrap().0.velocity, car.velocity);
}

#[test]
fn an_obstacle_without_a_body_is_left_out() {
    let (mut world, mut phases) = world();
    let e = walker(&mut world, 0, 190);
    world.spawn((Key(1), Obstacle { radius: 1_000.0 }));
    let car = world.get::<Steering>(e).unwrap().0;
    phases.run_step(&mut world);
    assert_eq!(world.get::<Steering>(e).unwrap().0.velocity, car.velocity);
}

#[test]
fn an_obstacle_is_saved() {
    use engine_ecs::reflect::Reflect;
    let obstacle = Obstacle { radius: 45.0 };
    assert_eq!(
        Obstacle::from_value(&obstacle.to_value()).unwrap(),
        obstacle
    );
    let mut world = World::new();
    world.insert_resource(Keys::default());
    engine_glue::register_saved(&mut world);
    world.spawn((Key(3), obstacle));
    let values = engine_glue::world_to_slot(&world).unwrap();
    let mut fresh = World::new();
    fresh.insert_resource(Keys::default());
    engine_glue::register_saved(&mut fresh);
    let loaded = engine_glue::world_from_slot(&values, fresh).unwrap();
    let e = loaded.resource::<Keys>().unwrap().entity(Key(3)).unwrap();
    assert_eq!(loaded.get::<Obstacle>(e), Some(&obstacle));
}
