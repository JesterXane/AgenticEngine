//! Track B3b, moving solids in the ECS (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the
//! plan"): a `SolidBody` with a `MovingSolid` goes to its target each step by whole units, carrying
//! and pushing every `Body` (B3a); a `SolidPath` sets the target along waypoints; squishes name
//! the actor's and the solid's entities in `Squishes`.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, FixedDt, MovingSolid, Scenery, SolidBody, SolidLinks, SolidPath, Squishes,
    follow_solid_paths, move_solids, sync_solids,
};
use engine_physics::{Aabb, Actor, SolidBox, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

/// A wall from x 300; the systems in order: sync, paths, moves.
fn world() -> (World, Phases) {
    let wall = SolidBox {
        aabb: b(300, -500, 50, 1000),
        layer: 1,
        height: None,
    };
    let mut world = World::new();
    world.insert_resource(Scenery(Solids::new(vec![wall], None, 32)));
    world.insert_resource(SolidLinks::default());
    world.insert_resource(Squishes::default());
    world.insert_resource(FixedDt(1.0 / 60.0));
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, sync_solids);
    phases.add(Phase::PrePhysics, follow_solid_paths.after("sync_solids"));
    phases.add(Phase::PrePhysics, move_solids.after("follow_solid_paths"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

fn platform(at: (i32, i32)) -> SolidBody {
    SolidBody {
        aabb: b(at.0, at.1, 100, 20),
        layer: 1,
        enabled: true,
    }
}

fn body(x: i32, y: i32) -> Body {
    Body(Actor::new(
        IVec2::new(x, y),
        IVec2::new(10, 20),
        1,
        u32::MAX,
    ))
}

#[test]
fn a_moving_solid_goes_to_its_target_carrying_its_rider() {
    let (mut world, mut phases) = world();
    let lift = world.spawn((
        platform((0, 100)),
        MovingSolid {
            target: (0.0, 100.0),
        },
    ));
    let rider = world.spawn((body(40, 80),));
    phases.run_step(&mut world);
    world.get_mut::<MovingSolid>(lift).unwrap().target = (25.7, 90.2);
    phases.run_step(&mut world);
    assert_eq!(
        world.get::<SolidBody>(lift).unwrap().aabb.pos,
        IVec2::new(25, 90)
    );
    assert_eq!(world.get::<Body>(rider).unwrap().0.pos, IVec2::new(65, 70));
    // The box in the solids agrees, so sync_solids leaves it there next step.
    phases.run_step(&mut world);
    let handle = world.resource::<SolidLinks>().unwrap().0[&lift];
    let solids = &world.resource::<Scenery>().unwrap().0;
    assert_eq!(solids.box_of(handle).unwrap().aabb.pos, IVec2::new(25, 90));
}

#[test]
fn a_squish_names_the_actor_and_the_solid() {
    let (mut world, mut phases) = world();
    let lift = world.spawn((
        platform((0, 100)),
        MovingSolid {
            target: (0.0, 100.0),
        },
    ));
    let caught = world.spawn((body(280, 100),));
    phases.run_step(&mut world);
    world.get_mut::<MovingSolid>(lift).unwrap().target = (195.0, 100.0);
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<Squishes>().unwrap().0,
        vec![(caught, lift)]
    );
    // Cleared each step.
    phases.run_step(&mut world);
    assert!(world.resource::<Squishes>().unwrap().0.is_empty());
}

#[test]
fn a_path_goes_back_and_forth() {
    let (mut world, mut phases) = world();
    let lift = world.spawn((
        platform((0, 100)),
        MovingSolid {
            target: (0.0, 100.0),
        },
        SolidPath::new(vec![(0.0, 100.0), (120.0, 100.0)], 60.0, true),
    ));
    let at = |world: &World| world.get::<SolidBody>(lift).unwrap().aabb.pos.x;
    for _ in 0..60 {
        phases.run_step(&mut world);
    }
    assert_eq!(at(&world), 60, "60 units a second, a second in");
    for _ in 0..90 {
        phases.run_step(&mut world);
    }
    assert_eq!(at(&world), 90, "to the end at 2 s, and 30 back");
}

#[test]
fn a_closed_path_loops() {
    let (mut world, mut phases) = world();
    let lift = world.spawn((
        platform((0, 100)),
        MovingSolid {
            target: (0.0, 100.0),
        },
        SolidPath::new(vec![(0.0, 100.0), (60.0, 100.0), (60.0, 40.0)], 60.0, false),
    ));
    // Around the triangle: 60 + 60 + the diagonal back (about 84.85), about 204.85 units. 4 s at
    // 60 a second is 240 units: 35.15 into the second lap, on the first leg.
    for _ in 0..240 {
        phases.run_step(&mut world);
    }
    let pos = world.get::<SolidBody>(lift).unwrap().aabb.pos;
    assert_eq!(pos, IVec2::new(35, 100), "round once, and on again");
}

/// The replay: a lift on a path with a rider, hashed every 10 steps. Recorded on its first run
/// (2026-11-30).
#[test]
fn a_lift_on_a_path_replays() {
    const GOLDEN: u64 = 0x7247_d3e1_e65b_545d;
    let (mut world, mut phases) = world();
    let lift = world.spawn((
        platform((0, 100)),
        MovingSolid {
            target: (0.0, 100.0),
        },
        SolidPath::new(vec![(0.0, 100.0), (150.0, 40.0)], 45.0, true),
    ));
    let rider = world.spawn((body(40, 80),));
    let mut hasher = StateHasher::new();
    for step in 0..300 {
        phases.run_step(&mut world);
        if step % 10 == 9 {
            world.get::<Body>(rider).unwrap().hash_state(&mut hasher);
            world
                .get::<SolidBody>(lift)
                .unwrap()
                .aabb
                .pos
                .hash_state(&mut hasher);
        }
    }
    let (r, l) = (
        world.get::<Body>(rider).unwrap().0,
        world.get::<SolidBody>(lift).unwrap().aabb,
    );
    assert_eq!(r.pos.y + 20, l.pos.y, "still riding");
    assert_eq!(hasher.finish(), GOLDEN, "got {:#x}", hasher.finish());
}
