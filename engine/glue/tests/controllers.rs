//! Track C step 2, the controller in the glue (`DECISIONS.md`, 2026-11-18, "Track C step 2, the
//! controller in the glue"): a `Controller` steps the entity's own `Body` from its `Pad`, its
//! events keyed in `ControllerEvents`; track I's `PlatformMove` becomes the pad directly; and a
//! creature's hand-written `[movement]` profile is checked against its tuning.

use engine_behavior::path::{Intent, MoveProfile, NavZones, PlatformGraph, PlatformSettings};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Controller, ControllerEvents, ControllerKinds, FixedDt, Key, Keys, Kind, Pad,
    PlatformAct, PlatformAction, PlatformBudget, PlatformKind, PlatformKinds, PlatformMove,
    PlatformNav, Scenery, Takeovers, feet, follow_platform_routes, pads_from_moves,
    plan_platform_routes, platform_actions, profile_promises, step_controllers,
};
use engine_physics::{Aabb, Actor, SolidBox, Solids};
use engine_platformer::{Controls, Event, Powers, Tuning, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
/// lanternfold's numbers: a box 56 by 120, running 430, jumping 270 in 0.36 s.
const TUNING: &str = include_str!("../../platformer/tests/data/movement.toml");

/// A profile for the tuning that promises no more than it can do: it rises less, falls as fast as
/// the controller falls, and moves across slower.
const PROFILE: &str = r#"
[movement]
walk = 430.0
jump_height = 250.0
jump_speed = 380.0
gravity = 6666.0
max_fall = 1350.0
size = [56, 120]
kinds = ["walk", "jump"]
"#;

fn tuning() -> Tuning {
    read_tuning(TUNING).unwrap()
}

fn profile() -> MoveProfile {
    MoveProfile::read(PROFILE).unwrap()
}

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// Ground A (0 to 800), a gap of 150, ground B (950 to 1800), all at y 1000.
fn room() -> Solids {
    Solids::new(vec![b(0, 1000, 800, 200), b(950, 1000, 850, 200)], None, 64)
}

fn base_world() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(Scenery(room()));
    world.insert_resource(ControllerKinds(vec![tuning()]));
    world.insert_resource(ControllerEvents::default());
    world
}

fn controlled(world: &mut World, key: u32, x: i32) -> Entity {
    world.spawn((
        Key(key),
        Kind(0),
        Body(Actor::new(
            IVec2::new(x, 880),
            IVec2::new(56, 120),
            1,
            u32::MAX,
        )),
        Controller::new(Powers::ALL),
        Pad::default(),
    ))
}

#[test]
fn a_pad_steps_the_entitys_body_as_the_controller_steps_its_own() {
    let mut world = base_world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, step_controllers);
    phases.build(&mut world).expect("build");
    let e = controlled(&mut world, 1, 100);
    let mut alone = engine_platformer::Body::new((100.0, 880.0), (56.0, 120.0));
    let solids = room();
    let mut jumped = 0;
    for step in 0..240 {
        let c = Controls {
            run: if step < 60 { 1.0 } else { -0.5 },
            jump_pressed: step == 30 || step == 150,
            jump_held: step < 60 || (150..170).contains(&step),
            dash_pressed: step == 200,
            climb: 0.0,
        };
        world.get_mut::<Pad>(e).unwrap().0 = c;
        phases.run_step(&mut world);
        let want = alone.step(&c, Powers::ALL, &tuning(), &solids, DT);
        assert_eq!(world.get::<Body>(e).unwrap().0, alone.actor, "step {step}");
        let events = &world.resource::<ControllerEvents>().unwrap().0;
        let got: Vec<Event> = events.iter().map(|(_, ev)| *ev).collect();
        assert_eq!(got, want, "step {step}");
        assert!(events.iter().all(|(k, _)| *k == Key(1)));
        jumped += got.iter().filter(|ev| **ev == Event::Jumped).count();
    }
    assert_eq!(jumped, 2, "both presses jumped");
}

#[test]
fn the_profile_check_warns_where_a_profile_promises_more() {
    assert_eq!(
        profile_promises(&profile(), &tuning()),
        Vec::<String>::new()
    );
    let high =
        MoveProfile::read(&PROFILE.replace("jump_height = 250.0", "jump_height = 300.0")).unwrap();
    let warnings = profile_promises(&high, &tuning());
    assert!(
        warnings.iter().any(|w| w.contains("jump_height")),
        "{warnings:?}"
    );
    let far =
        MoveProfile::read(&PROFILE.replace("jump_speed = 380.0", "jump_speed = 600.0")).unwrap();
    let warnings = profile_promises(&far, &tuning());
    assert!(warnings.iter().any(|w| w.contains("reach")), "{warnings:?}");
    let fast = MoveProfile::read(&PROFILE.replace("walk = 430.0", "walk = 500.0")).unwrap();
    let warnings = profile_promises(&fast, &tuning());
    assert!(warnings.iter().any(|w| w.contains("walk")), "{warnings:?}");
}

#[test]
fn a_creature_crosses_a_gap_on_the_controller_driven_by_its_intents() {
    let mut world = base_world();
    world.insert_resource(PlatformNav {
        graphs: vec![PlatformGraph::build(
            &room(),
            &NavZones::default(),
            &profile(),
        )],
    });
    world.insert_resource(PlatformKinds(vec![PlatformKind {
        graph: 0,
        follow: PlatformSettings {
            arrive_radius: 8.0,
            point_radius: 8.0,
            min_progress: 0.5,
            blocked_steps: 90,
        },
        chase_steps: 30,
        flee_reach: 0,
    }]));
    world.insert_resource(PlatformBudget {
        per_step: 4,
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
    phases.add(
        Phase::PrePhysics,
        pads_from_moves.after("follow_platform_routes"),
    );
    phases.add(Phase::Physics, step_controllers);
    phases.build(&mut world).expect("build");
    let e = controlled(&mut world, 1, 100);
    world.insert(
        e,
        PlatformAct::new(Some(PlatformAction::GoTo(Vec2::new(1400.0, 1000.0)))),
    );
    let mut arrived = None;
    let mut jumps = 0;
    for step in 0..600 {
        phases.run_step(&mut world);
        jumps += world
            .resource::<ControllerEvents>()
            .unwrap()
            .0
            .iter()
            .filter(|(_, ev)| *ev == Event::Jumped)
            .count();
        if world.get::<PlatformMove>(e).map(|m| m.0) == Some(Intent::Arrived) {
            arrived = Some(step);
            break;
        }
    }
    let at = feet(world.get::<Body>(e).unwrap());
    assert!(arrived.is_some(), "never arrived; at {at:?}");
    assert!(
        (at.0 - 1400.0).abs() <= 8.0 && at.1 == 1000.0,
        "on B: {at:?}"
    );
    assert_eq!(jumps, 1, "one jump over the gap");
}

/// A test takeover move: holds the body still, no gravity, until jump is pressed.
#[derive(Clone, Debug)]
struct Hold;

impl engine_platformer::Move for Hold {
    fn boxed(&self) -> Box<dyn engine_platformer::Move> {
        Box::new(self.clone())
    }

    fn step(
        &mut self,
        motion: &mut engine_platformer::Motion,
        _actor: &mut Actor,
        c: &Controls,
        _t: &Tuning,
        _solids: &Solids,
        _dt: f64,
    ) -> engine_platformer::MoveStep {
        motion.vel = (0.0, 0.0);
        engine_platformer::MoveStep {
            events: Vec::new(),
            done: c.jump_pressed,
        }
    }
}

#[test]
fn a_takeover_move_steps_the_body_through_the_glue() {
    let mut world = base_world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, step_controllers);
    phases.build(&mut world).expect("build");
    let e = controlled(&mut world, 1, 100);
    // Lifted 300 off the floor, in an updraft zone that holds it there.
    world.get_mut::<Body>(e).unwrap().0.pos.y = 580;
    let zone = engine_platformer::MoveZone {
        name: "updraft".into(),
        shape: engine_physics::TriggerShape::Box(Aabb::new(
            IVec2::new(0, 500),
            IVec2::new(300, 300),
        )),
        needs_climb: false,
        start: |_| Box::new(Hold),
    };
    world.insert(e, Takeovers(engine_platformer::Moves::new(vec![zone])));
    for _ in 0..30 {
        phases.run_step(&mut world);
    }
    assert_eq!(
        world.get::<Body>(e).unwrap().0.pos.y,
        580,
        "held, not fallen"
    );
    assert_eq!(
        world.get::<Takeovers>(e).unwrap().0.active(),
        Some("updraft")
    );
    world.get_mut::<Pad>(e).unwrap().0.jump_pressed = true;
    phases.run_step(&mut world);
    world.get_mut::<Pad>(e).unwrap().0.jump_pressed = false;
    for _ in 0..60 {
        phases.run_step(&mut world);
    }
    assert!(world.get::<Takeovers>(e).unwrap().0.active().is_none());
    assert_eq!(
        feet(world.get::<Body>(e).unwrap()).1,
        1000.0,
        "released, it fell to the floor"
    );
}

/// Track C step 5 (`DECISIONS.md`, 2026-11-18, "Track C step 5, the arc preview"): a standing
/// controller's previewed arcs as the overlay's lines, one per step of each arc.
#[cfg(feature = "debug-view")]
#[test]
fn a_standing_controllers_arcs_become_overlay_lines() {
    use engine_render::debug::{DebugKind, DebugShape};
    let mut world = base_world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, step_controllers);
    phases.build(&mut world).expect("build");
    let e = controlled(&mut world, 1, 100);
    for _ in 0..5 {
        phases.run_step(&mut world);
    }
    let (body, controller) = (
        world.get::<Body>(e).unwrap().0,
        world.get::<Controller>(e).unwrap().clone(),
    );
    let arcs = engine_platformer::preview(
        &controller.motion,
        &body,
        controller.powers,
        &tuning(),
        &room(),
    );
    let shapes = engine_glue::arc_shapes(&arcs);
    let steps: usize = arcs.iter().map(|a| a.points.len() - 1).sum();
    assert_eq!(shapes.len(), steps);
    assert!(shapes.iter().all(|s| matches!(
        s,
        DebugShape::Line {
            kind: DebugKind::Arc,
            ..
        }
    )));
    let DebugShape::Line { from, .. } = &shapes[0] else {
        unreachable!()
    };
    assert_eq!(*from, feet(&Body(body)), "from the feet");
}
