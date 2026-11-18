//! Track I step 3, platformer creatures in the ECS (`DECISIONS.md`, 2026-11-18, "Track I step 3,
//! platformer actions in the glue"): a `PlatformAct` from the game's tree becomes requests
//! (`platform_actions`), routes are planned under a budget (`plan_platform_routes`) and followed
//! into `PlatformMove` (`follow_platform_routes`), which the test's controller acts on with the
//! creature's own speeds and gravity.

use engine_behavior::path::{Intent, MoveProfile, NavZones, PlatformGraph, PlatformSettings};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Key, Keys, Kind, PlatformAct, PlatformAction, PlatformBudget, PlatformKind,
    PlatformKinds, PlatformMove, PlatformNav, PlatformRoute, Scenery, feet, follow_platform_routes,
    plan_platform_routes, platform_actions,
};
use engine_physics::{Aabb, Actor, SolidBox, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

const HOPPER: &str = r#"
[movement]
walk = 120.0
jump_height = 96.0
jump_speed = 200.0
gravity = 2000.0
max_fall = 900.0
size = [20, 30]
kinds = ["walk", "jump"]
"#;

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// Ground A (0 to 300), a gap, ground B (380 to 700) with a ledge C (560 to 700) 70 above its far
/// end, a gap, ground D (780 to 1080); all at y 400 but the ledge, at 330.
fn room() -> Solids {
    Solids::new(
        vec![
            b(0, 400, 300, 40),
            b(380, 400, 320, 40),
            b(560, 330, 140, 20),
            b(780, 400, 300, 40),
        ],
        None,
        64,
    )
}

fn profile() -> MoveProfile {
    MoveProfile::read(HOPPER).unwrap()
}

fn world(per_step: u32, flee_reach: u64) -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    let solids = room();
    world.insert_resource(PlatformNav {
        graphs: vec![PlatformGraph::build(
            &solids,
            &NavZones::default(),
            &profile(),
        )],
    });
    world.insert_resource(Scenery(solids));
    world.insert_resource(PlatformKinds(vec![PlatformKind {
        graph: 0,
        follow: PlatformSettings {
            arrive_radius: 4.0,
            point_radius: 3.0,
            min_progress: 0.5,
            blocked_steps: 90,
        },
        chase_steps: 30,
        flee_reach,
    }]));
    world.insert_resource(PlatformBudget {
        per_step,
        node_cap: 1000,
        retry_steps: 30,
    });
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, platform_actions);
    phases.add(
        Phase::PrePhysics,
        plan_platform_routes.after("platform_actions"),
    );
    phases.add(
        Phase::PrePhysics,
        follow_platform_routes.after("plan_platform_routes"),
    );
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// A creature with its feet at (`x`, `y`).
fn creature(world: &mut World, key: u32, x: i32, y: i32, act: Option<PlatformAction>) -> Entity {
    world.spawn((
        Key(key),
        Kind(0),
        Body(Actor::new(
            IVec2::new(x - 10, y - 30),
            IVec2::new(20, 30),
            1,
            u32::MAX,
        )),
        PlatformAct::new(act),
    ))
}

/// The test's controller: each creature's `PlatformMove`, acted on at the profile's speeds and
/// gravity. `vy` holds each one's fall speed.
fn act(world: &mut World, vy: &mut [(Entity, f64)]) {
    let p = profile();
    let solids = world.resource::<Scenery>().unwrap().0.clone();
    for (e, v) in vy.iter_mut() {
        let intent = world.get::<PlatformMove>(*e).map(|m| m.0);
        let body = &mut world.get_mut::<Body>(*e).unwrap().0;
        let vx = match intent {
            Some(Intent::Run(d)) => d * p.walk,
            Some(Intent::Jump(d)) => {
                *v = -p.jump_launch();
                d * p.jump_speed
            }
            Some(Intent::Air(d)) => d * p.jump_speed,
            _ => 0.0,
        };
        body.move_x(vx * DT, &solids);
        *v = (*v + p.gravity * DT).min(p.max_fall);
        if body.move_y(*v * DT, &solids).is_some() {
            *v = 0.0;
            body.remainder.y = 0.0;
        }
    }
}

fn run(world: &mut World, phases: &mut Phases, vy: &mut [(Entity, f64)], steps: usize) {
    for _ in 0..steps {
        phases.run_step(world);
        act(world, vy);
    }
}

fn at(world: &World, e: Entity) -> (f64, f64) {
    feet(world.get::<Body>(e).unwrap())
}

fn moving(world: &World, e: Entity) -> Intent {
    world.get::<PlatformMove>(e).unwrap().0
}

#[test]
fn go_to_reaches_a_ledge_across_a_gap() {
    let (mut w, mut phases) = world(4, 0);
    let e = creature(
        &mut w,
        1,
        40,
        400,
        Some(PlatformAction::GoTo(Vec2::new(640.0, 330.0))),
    );
    let mut vy = vec![(e, 0.0)];
    run(&mut w, &mut phases, &mut vy, 400);
    assert_eq!(moving(&w, e), Intent::Arrived);
    let (x, y) = at(&w, e);
    assert!(
        (x - 640.0).abs() <= 4.0 && y == 330.0,
        "on the ledge: {x}, {y}"
    );
}

#[test]
fn patrol_goes_back_and_forth() {
    let (mut w, mut phases) = world(4, 0);
    let e = creature(
        &mut w,
        1,
        450,
        400,
        Some(PlatformAction::Patrol {
            a: Vec2::new(420.0, 400.0),
            b: Vec2::new(520.0, 400.0),
        }),
    );
    let mut vy = vec![(e, 0.0)];
    let mut ends = Vec::new();
    for _ in 0..400 {
        phases.run_step(&mut w);
        if moving(&w, e) == Intent::Arrived {
            let x = at(&w, e).0.round();
            if ends.last() != Some(&x) {
                ends.push(x);
            }
        }
        act(&mut w, &mut vy);
    }
    assert!(ends.len() >= 4, "{ends:?}");
    for pair in ends.windows(2) {
        assert!(
            (pair[0] - pair[1]).abs() > 90.0,
            "alternates ends: {ends:?}"
        );
    }
}

#[test]
fn chase_follows_its_target_onto_another_platform() {
    let (mut w, mut phases) = world(4, 0);
    let target = creature(&mut w, 2, 900, 400, None);
    let chaser = creature(&mut w, 1, 40, 400, Some(PlatformAction::Chase(Key(2))));
    let mut vy = vec![(chaser, 0.0), (target, 0.0)];
    run(&mut w, &mut phases, &mut vy, 500);
    assert_eq!(moving(&w, chaser), Intent::Arrived, "{:?}", at(&w, chaser));
    assert!((at(&w, chaser).0 - 900.0).abs() <= 4.0);
    // The target is carried back to A: the chaser's next plan follows it there.
    w.get_mut::<Body>(target).unwrap().0.pos = IVec2::new(90, 370);
    run(&mut w, &mut phases, &mut vy, 600);
    let (x, y) = at(&w, chaser);
    assert!(
        (x - 100.0).abs() <= 4.0 && y == 400.0,
        "back on A: {x}, {y}"
    );
}

#[test]
fn flee_runs_to_the_farthest_floor_it_can_reach() {
    // The threat stands on A. With the reach to get anywhere, the fleeing creature on B goes up
    // over the ledge to D, the floor farthest away.
    let (mut w, mut phases) = world(4, 60_000);
    let threat = creature(&mut w, 2, 40, 400, None);
    let runner = creature(&mut w, 1, 420, 400, Some(PlatformAction::Flee(Key(2))));
    let mut vy = vec![(runner, 0.0), (threat, 0.0)];
    run(&mut w, &mut phases, &mut vy, 600);
    let (x, y) = at(&w, runner);
    assert!(
        (x - 930.0).abs() <= 4.0 && y == 400.0,
        "on D's middle: {x}, {y}"
    );

    // With no reach, its own floor is the only one: it goes to B's middle.
    let (mut w, mut phases) = world(4, 0);
    creature(&mut w, 2, 40, 400, None);
    let runner = creature(&mut w, 1, 420, 400, Some(PlatformAction::Flee(Key(2))));
    let mut vy = vec![(runner, 0.0)];
    run(&mut w, &mut phases, &mut vy, 300);
    assert!((at(&w, runner).0 - 540.0).abs() <= 4.0);
}

#[test]
fn the_budget_plans_a_few_a_step_in_key_order_and_no_action_stands() {
    let (mut w, mut phases) = world(1, 0);
    let goal = Some(PlatformAction::GoTo(Vec2::new(200.0, 400.0)));
    let later = creature(&mut w, 7, 40, 400, goal);
    let first = creature(&mut w, 3, 60, 400, goal);
    phases.run_step(&mut w);
    assert!(w.get::<PlatformRoute>(first).is_some());
    assert!(w.get::<PlatformRoute>(later).is_none(), "planned next step");
    phases.run_step(&mut w);
    assert!(w.get::<PlatformRoute>(later).is_some());
    w.get_mut::<PlatformAct>(first).unwrap().set(None);
    phases.run_step(&mut w);
    assert!(w.get::<PlatformRoute>(first).is_none());
    assert_eq!(moving(&w, first), Intent::Run(0.0));
}

#[test]
fn a_rebuilt_graph_replans_and_the_creature_still_arrives() {
    let (mut w, mut phases) = world(4, 0);
    let e = creature(
        &mut w,
        1,
        40,
        400,
        Some(PlatformAction::GoTo(Vec2::new(640.0, 330.0))),
    );
    let mut vy = vec![(e, 0.0)];
    run(&mut w, &mut phases, &mut vy, 30);
    // A box far off joins the room: the graph is rebuilt, and its fingerprint changes.
    let mut solids = room();
    solids.add_box(b(1400, 400, 100, 40));
    let rebuilt = PlatformGraph::build(&solids, &NavZones::default(), &profile());
    w.insert_resource(PlatformNav {
        graphs: vec![rebuilt],
    });
    w.insert_resource(Scenery(solids));
    phases.run_step(&mut w);
    assert_eq!(moving(&w, e), Intent::Run(0.0), "stands for the repath");
    act(&mut w, &mut vy);
    run(&mut w, &mut phases, &mut vy, 400);
    assert_eq!(moving(&w, e), Intent::Arrived);
}
