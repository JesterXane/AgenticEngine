//! Glue, M12 paths (`docs/design/g-ecs-glue.md`, section 5, "M12 pathfinding"; `DECISIONS.md`,
//! 2026-11-15, "Track G, ECS glue: path parts for diners"): `PathRequest`, `Path`, `PathSteer`,
//! `Nav`, `PathBudget`, `PathKinds`, `plan_paths` and `follow_paths`, and `steer` following the
//! path.

use core::f64::consts::PI;

use engine_behavior::path::{
    CellRect, FollowSettings, Follower, NavGrid, SizeClasses, Steer, StepCosts, WALL, astar, smooth,
};
use engine_behavior::sense::{
    AlarmSettings, AwarenessSettings, HearingSettings, ScentSettings, SightRays, SightSettings,
    Stature,
};
use engine_behavior::steer::{
    FlockSettings, LeaderSettings, Vehicle, WanderSettings, match_velocity,
};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::lint::FindingKind;
use engine_ecs::reflect::Reflect;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Crowd, DiceSeed, Drive, FixedDt, Key, Keys, Kind, Nav, Path, PathBudget, PathKinds,
    PathRequest, PathSteer, STEP_NOW, Scenery, SenseKind, SenseKinds, Showing, Steering, StepNow,
    Velocity, follow_paths, plan_paths, register_saved, steer, step_now,
};
use engine_physics::{Aabb, Actor, ActorGrid, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const CELL: f64 = 16.0;
const ORIGIN: Vec2 = Vec2::new(32.0, -16.0);
const ROOM: [&str; 10] = [
    "##############",
    "#......#.....#",
    "#......#.....#",
    "#..##..#..#..#",
    "#..##........#",
    "#......#..#..#",
    "#......#.....#",
    "#......#.....#",
    "#......#.....#",
    "##############",
];
/// The doorway in the middle wall, at column 7, row 4.
const DOOR: CellRect = CellRect {
    x: 7,
    y: 4,
    w: 1,
    h: 1,
};

fn follow() -> FollowSettings {
    FollowSettings {
        speed: 40.0,
        arrive_radius: 2.0,
        waypoint_radius: 4.0,
        min_progress: 0.05,
        blocked_steps: 30,
    }
}

fn classes() -> SizeClasses {
    SizeClasses::new(
        NavGrid::from_rows(&ROOM, StepCosts::default()).unwrap(),
        &[0, 1],
    )
}

fn table() -> SenseKinds {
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
            swerve: engine_behavior::steer::Swerve::Full,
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
        contain: None,
        swerve: engine_behavior::steer::Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    }])
}

fn world(per_step: u32) -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(1));
    world.insert_resource(Nav {
        classes: classes(),
        origin: ORIGIN,
        cell: CELL,
    });
    world.insert_resource(PathBudget {
        per_step,
        node_cap: 4_000,
        retry_steps: 20,
    });
    world.insert_resource(PathKinds(vec![follow()]));
    world.insert_resource(table());
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 64)));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::new(0, -16), IVec2::new(300, 200)),
        64,
    )));
    world.insert_resource(Showing::default());
    world
}

fn phases(world: &mut World) -> Phases {
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, plan_paths);
    phases.add(Phase::PrePhysics, follow_paths.after("plan_paths"));
    phases.build(world).expect("build");
    phases
}

/// The middle of cell (x, y) in world units.
fn at(x: u32, y: u32) -> Vec2 {
    ORIGIN + Vec2::new((x as f64 + 0.5) * CELL, (y as f64 + 0.5) * CELL)
}

/// A body whose middle is exactly `middle`.
fn body(middle: Vec2) -> Body {
    let corner = middle - Vec2::new(4.0, 4.0);
    let mut actor = Actor::new(
        IVec2::new(corner.x.floor() as i32, corner.y.floor() as i32),
        IVec2::new(8, 8),
        1,
        1,
    );
    actor.remainder = Vec2::new(corner.x - corner.x.floor(), corner.y - corner.y.floor());
    Body(actor)
}

fn walker(world: &mut World, key: u32, from: Vec2, goal: Vec2, class: u8) -> Entity {
    world.spawn((Key(key), Kind(0), body(from), PathRequest { goal, class }))
}

/// What M12 plans by itself: A* on the class's grid, smoothed, at cell centres.
fn planned(classes: &SizeClasses, from: Vec2, goal: Vec2, class: u8) -> Vec<Vec2> {
    let grid = classes.grid(class as usize);
    let cell = |p: Vec2| {
        let c = (p - ORIGIN) / CELL;
        grid.index(c.x.floor() as u32, c.y.floor() as u32)
    };
    let path = astar(grid, cell(from), cell(goal), 4_000).expect("reachable");
    smooth(grid, &path.nodes)
        .iter()
        .map(|&n| grid.center(n, ORIGIN, CELL))
        .collect()
}

#[test]
fn a_request_becomes_the_path_m12_plans_and_is_followed_as_m12_follows_it() {
    let mut world = world(8);
    let mut phases = phases(&mut world);
    let (from, goal) = (at(1, 1), at(12, 8));
    let e = walker(&mut world, 0, from, goal, 0);
    phases.run_step(&mut world);
    assert!(
        world.get::<PathRequest>(e).is_none(),
        "the request is used up"
    );
    let path = world.get::<Path>(e).expect("planned");
    let points = planned(&classes(), from, goal, 0);
    assert_eq!(path.follower().waypoints(), points.as_slice());
    assert_eq!(path.goal(), goal);
    // Followed from the body's middle with the kind's settings, as M12's follower does.
    let mut follower = Follower::new(points);
    let expected = follower.update(from, &follow());
    assert_eq!(world.get::<PathSteer>(e), Some(&PathSteer(expected)));
    assert!(matches!(expected, Steer::Move(_)));
}

#[test]
fn a_bigger_class_plans_on_its_inflated_grid() {
    let mut world = world(8);
    let mut phases = phases(&mut world);
    let (from, goal) = (at(2, 6), at(5, 7));
    let e = walker(&mut world, 0, from, goal, 1);
    // A cell beside a wall is a wall to class 1 (clearance 1), so it can't go there.
    let cramped = walker(&mut world, 1, from, at(1, 1), 1);
    phases.run_step(&mut world);
    let path = world.get::<Path>(e).expect("planned");
    assert_eq!(
        path.follower().waypoints(),
        planned(&classes(), from, goal, 1).as_slice()
    );
    assert!(world.get::<Path>(cramped).unwrap().waiting());
}

#[test]
fn at_most_per_step_requests_are_planned_a_step_in_key_order() {
    let mut world = world(2);
    let mut phases = phases(&mut world);
    // Spawned out of key order.
    let es: Vec<(u32, Entity)> = [4u32, 0, 3, 1, 2]
        .into_iter()
        .map(|k| (k, walker(&mut world, k, at(1, 1 + k), at(12, 8), 0)))
        .collect();
    let planned_keys = |w: &World| {
        let mut keys: Vec<u32> = es
            .iter()
            .filter(|(_, e)| w.get::<Path>(*e).is_some())
            .map(|(k, _)| *k)
            .collect();
        keys.sort();
        keys
    };
    phases.run_step(&mut world);
    assert_eq!(planned_keys(&world), vec![0, 1]);
    phases.run_step(&mut world);
    assert_eq!(planned_keys(&world), vec![0, 1, 2, 3]);
    phases.run_step(&mut world);
    assert_eq!(planned_keys(&world), vec![0, 1, 2, 3, 4]);
}

#[test]
fn an_unreachable_goal_stands_still_and_tries_again_after_the_retry_steps() {
    let mut world = world(8);
    let mut phases = phases(&mut world);
    // The door shut: the right room can't be reached.
    world
        .resource_mut::<Nav>()
        .unwrap()
        .classes
        .stamp(DOOR, WALL);
    let e = walker(&mut world, 0, at(1, 1), at(12, 8), 0);
    phases.run_step(&mut world);
    let path = world.get::<Path>(e).expect("a path, waiting");
    assert!(path.waiting());
    assert_eq!(
        world.get::<PathSteer>(e),
        Some(&PathSteer(Steer::Move(Vec2::ZERO)))
    );
    for _ in 0..19 {
        phases.run_step(&mut world);
        assert!(world.get::<Path>(e).unwrap().waiting());
    }
    // Opened again before the retry: the 20th step after plans it.
    let id = engine_behavior::path::StampId(0);
    assert!(world.resource_mut::<Nav>().unwrap().classes.unstamp(id));
    phases.run_step(&mut world);
    assert!(!world.get::<Path>(e).unwrap().waiting());
    assert!(
        !world
            .get::<Path>(e)
            .unwrap()
            .follower()
            .waypoints()
            .is_empty()
    );
}

#[test]
fn a_path_through_a_cell_stamped_shut_is_planned_again_round_it() {
    let mut world = world(8);
    let mut phases = phases(&mut world);
    let e = walker(&mut world, 0, at(5, 4), at(10, 4), 0);
    phases.run_step(&mut world);
    let door = classes().base().index(DOOR.x, DOOR.y);
    assert!(world.get::<Path>(e).unwrap().nodes().contains(&door));
    world
        .resource_mut::<Nav>()
        .unwrap()
        .classes
        .stamp(DOOR, WALL);
    phases.run_step(&mut world);
    let path = world.get::<Path>(e).unwrap();
    // The room has no other way through, so it waits.
    assert!(path.waiting(), "no path round the shut door: it waits");
    assert!(!path.nodes().contains(&door));
}

#[test]
fn arriving_is_reported_and_a_repath_asks_for_a_new_plan() {
    let mut world = world(8);
    let mut phases = phases(&mut world);
    let goal = at(3, 1);
    let e = walker(&mut world, 0, at(3, 1), goal, 0);
    phases.run_step(&mut world);
    assert_eq!(world.get::<PathSteer>(e), Some(&PathSteer(Steer::Arrived)));
    // A walker held still is blocked: after `blocked_steps` the follower asks for a repath,
    // which is reported, and the next step plans again.
    let f = walker(&mut world, 1, at(1, 1), at(5, 8), 0);
    let mut saw_repath = false;
    for _ in 0..40 {
        phases.run_step(&mut world);
        if world.get::<PathSteer>(f) == Some(&PathSteer(Steer::Repath)) {
            saw_repath = true;
            phases.run_step(&mut world);
            assert!(!world.get::<Path>(f).unwrap().waiting());
            assert!(
                matches!(world.get::<PathSteer>(f), Some(PathSteer(Steer::Move(_)))),
                "planned afresh and moving again"
            );
            break;
        }
    }
    assert!(saw_repath, "a walker held still should ask for a repath");
}

#[test]
fn steer_follows_the_path_by_matching_its_velocity() {
    let mut world = world(8);
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, plan_paths);
    phases.add(Phase::PrePhysics, follow_paths.after("plan_paths"));
    phases.add(Phase::PrePhysics, steer.after("follow_paths"));
    phases.build(&mut world).expect("build");
    let from = at(1, 1);
    let car = Vehicle::new(Vec2::new(1.0, 0.0), 2_000.0, 40.0);
    let e = walker(&mut world, 0, from, at(12, 8), 0);
    world.insert(e, Steering(car));
    world.insert(e, Velocity(Vec2::ZERO));
    world.insert(
        e,
        Drive {
            top_speed: 40.0,
            ..Drive::default()
        },
    );
    phases.run_step(&mut world);
    let Some(PathSteer(Steer::Move(v))) = world.get::<PathSteer>(e).copied() else {
        panic!("it should be moving");
    };
    let mut expected = car;
    let mut budget = expected.budget(DT);
    budget.add(match_velocity(&expected, v));
    let velocity = expected.steer(budget.total(), DT);
    assert_eq!(world.get::<Velocity>(e), Some(&Velocity(velocity)));
}

#[test]
fn a_request_is_saved_and_a_path_is_opaque_on_purpose() {
    let request = PathRequest {
        goal: Vec2::new(3.5, -2.0),
        class: 1,
    };
    assert_eq!(
        PathRequest::from_value(&request.to_value()).unwrap(),
        request
    );
    let mut world = world(8);
    register_saved(&mut world);
    let mut phases = phases(&mut world);
    walker(&mut world, 0, at(1, 1), at(12, 8), 0);
    walker(&mut world, 1, at(1, 2), at(12, 8), 0);
    phases.run_step(&mut world);
    let lint = world.reflection_lint();
    let unmarked: Vec<&str> = lint
        .findings
        .iter()
        .filter(|f| f.kind == FindingKind::OpaqueComponent)
        .map(|f| f.name.as_str())
        .collect();
    assert!(unmarked.is_empty(), "{unmarked:?}");
    for name in ["Path", "PathSteer"] {
        assert!(lint.opaque_on_purpose.iter().any(|n| n == name), "{name}");
    }
}

#[test]
fn a_new_request_stands_the_entity_still_until_it_is_planned() {
    // Budget 1: the new request for key 1 waits a step behind key 0's.
    let mut world = world(1);
    let mut phases = phases(&mut world);
    let e = walker(&mut world, 1, at(3, 1), at(3, 1), 0);
    phases.run_step(&mut world);
    assert_eq!(world.get::<PathSteer>(e), Some(&PathSteer(Steer::Arrived)));
    // A new goal while an old path says arrived: until the new one is planned, stand still,
    // rather than report the old arrival.
    walker(&mut world, 0, at(1, 1), at(12, 8), 0);
    world.insert(
        e,
        PathRequest {
            goal: at(12, 8),
            class: 0,
        },
    );
    phases.run_step(&mut world);
    assert!(world.get::<PathRequest>(e).is_some(), "not planned yet");
    assert_eq!(
        world.get::<PathSteer>(e),
        Some(&PathSteer(Steer::Move(Vec2::ZERO)))
    );
    phases.run_step(&mut world);
    assert!(world.get::<PathRequest>(e).is_none());
    assert!(
        matches!(world.get::<PathSteer>(e), Some(PathSteer(Steer::Move(v))) if *v != Vec2::ZERO)
    );
}
