//! Glue step 2: M8's kitchen replay run through the glue (`docs/design/g-ecs-glue.md`, section 8,
//! "New replays through the glue"). The scenario of `engine/physics/tests/replay.rs`: a room of
//! tiles and counter boxes, one chef walking between counters and 40 wanderers driven by a
//! `Pcg32`, 600 steps, hashed every 60. Here the people are `Key`, `Body`, `Velocity` and `Moved`,
//! moved by the glue's `move_bodies` and found by its `crowd`, in `Phases`. The wanderers' dice,
//! the chef's walk, the bounces and the count of who the chef meets stay the test's own systems,
//! as a game's would.
//!
//! The hash reads the same fields in the same order as the plain replay's, by key (keys 0 to 40
//! equal the plain replay's `e.index()`), so it aims at the plain replay's golden constants.

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::Component;
use engine_ecs::query::{Has, Query, QueryState, With, Without};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    Body, Crowd, FixedDt, Key, Keys, Moved, STEP_NOW, Scenery, StepNow, Velocity, crowd,
    move_bodies, step_now,
};
use engine_physics::{Aabb, Actor, ActorGrid, SolidBox, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const COUNTERS: u32 = 1 << 1;
const PEOPLE: u32 = 1 << 0;
const DT: f64 = 1.0 / 60.0;
const ROOM: [&str; 14] = [
    "####################",
    "#..................#",
    "#..................#",
    "#....####..........#",
    "#..................#",
    "#..........#.......#",
    "#..........#.......#",
    "#..................#",
    "#..................#",
    "#...........####...#",
    "#..................#",
    "#..................#",
    "#..................#",
    "####################",
];

/// The chef: the plain replay's `Person::chef`.
#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Chef;

/// The test's own state, as the plain replay's `Kitchen` fields beside its world.
struct Kitchen {
    counters: Vec<IVec2>,
    target: u32,
    bumps: u32,
}

struct Dice(Pcg32);

/// The chef heads for the current counter, and moves on to the next when there; each wanderer
/// changes its velocity one step in 40, by the shared dice, in spawn order.
fn walk(
    mut kitchen: ResMut<Kitchen>,
    mut dice: ResMut<Dice>,
    mut chef: Query<(&Body, &mut Velocity), With<Chef>>,
    mut wanderers: Query<&mut Velocity, Without<Chef>>,
) {
    let goal = kitchen.counters[kitchen.target as usize];
    chef.for_each(|(body, vel)| {
        let to = (goal - body.0.pos).as_vec2();
        if to.length() < 4.0 {
            kitchen.target = (kitchen.target + 1) % kitchen.counters.len() as u32;
        }
        vel.0 = to.normalized_or_zero() * 50.0;
    });
    wanderers.for_each(|vel| {
        if dice.0.below(40) == 0 {
            vel.0 = Vec2::new(dice.0.range_f64(-40.0, 40.0), dice.0.range_f64(-40.0, 40.0));
        }
    });
}

/// A bump turns the velocity round on that axis and drops the remainder, as the plain replay does.
fn bounce(mut people: Query<(&mut Body, &mut Velocity, &Moved)>) {
    people.for_each(|(body, vel, moved)| {
        if moved.hit_x.is_some() {
            vel.0.x = -vel.0.x;
            body.0.remainder.x = 0.0;
        }
        if moved.hit_y.is_some() {
            vel.0.y = -vel.0.y;
            body.0.remainder.y = 0.0;
        }
    });
}

/// Counts the people the chef overlaps in the crowd.
fn count(
    grid: Res<Crowd>,
    mut kitchen: ResMut<Kitchen>,
    mut chef: Query<(&Key, &Body), With<Chef>>,
) {
    chef.for_each(|(&key, body)| {
        let near = grid.0.query(&body.0.aabb(), PEOPLE);
        kitchen.bumps += near.iter().filter(|&&k| k != key).count() as u32;
    });
}

fn room() -> Solids {
    let tile = IVec2::new(16, 16);
    let mut map = TileMap::from_rows(IVec2::ZERO, tile, &ROOM, WALLS);
    map.outside_solid = true;
    let boxes = vec![
        SolidBox {
            aabb: Aabb::new(IVec2::new(40, 170), IVec2::new(60, 12)),
            layer: COUNTERS,
            height: None,
        },
        SolidBox {
            aabb: Aabb::new(IVec2::new(250, 40), IVec2::new(12, 50)),
            layer: COUNTERS,
            height: None,
        },
    ];
    Solids::new(boxes, Some(map), 32)
}

fn kitchen() -> (World, Phases) {
    let solids = room();
    let mut rng = Pcg32::new(1621, 8);
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(320, 224)),
        32,
    )));
    let key = world.resource_mut::<Keys>().unwrap().next_key();
    let chef = Actor::new(
        IVec2::new(30, 30),
        IVec2::new(10, 12),
        PEOPLE,
        WALLS | COUNTERS,
    );
    world.spawn((
        key,
        Body(chef),
        Velocity(Vec2::ZERO),
        Moved::default(),
        Chef,
    ));
    let mut people = 1;
    while people < 41 {
        let pos = IVec2::new(20 + rng.below(280) as i32, 20 + rng.below(180) as i32);
        let actor = Actor::new(pos, IVec2::new(8, 8), PEOPLE, WALLS | COUNTERS);
        if !solids.collides(&actor.aabb(), actor.mask) {
            let key = world.resource_mut::<Keys>().unwrap().next_key();
            world.spawn((key, Body(actor), Velocity(Vec2::ZERO), Moved::default()));
            people += 1;
        }
    }
    world.insert_resource(Scenery(solids));
    world.insert_resource(Kitchen {
        counters: vec![
            IVec2::new(30, 150),
            IVec2::new(230, 50),
            IVec2::new(200, 170),
            IVec2::new(120, 30),
        ],
        target: 0,
        bumps: 0,
    });
    world.insert_resource(Dice(rng));

    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, walk.after("crowd"));
    // The plain replay counts who the chef meets after the moves, so the crowd is filled again here
    // (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue step 2: when the crowd grid is built").
    phases.add(Phase::PostPhysics, crowd);
    phases.add(Phase::PostPhysics, count.after("crowd"));
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, bounce.after("move_bodies"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// The plain replay's hash: the count, then each person by key (its `e.index()` there), then the
/// kitchen's own state.
fn hash(world: &mut World) -> u64 {
    let mut people: Vec<(Key, Actor, Vec2, bool)> = Vec::new();
    QueryState::<(&Key, &Body, &Velocity, Has<Chef>)>::new(world)
        .for_each(world, |(&key, body, vel, chef)| {
            people.push((key, body.0, vel.0, chef))
        });
    people.sort_by_key(|p| p.0);
    let mut hasher = StateHasher::new();
    (people.len() as u64).hash_state(&mut hasher);
    for (key, actor, vel, chef) in &people {
        key.hash_state(&mut hasher);
        actor.hash_state(&mut hasher);
        vel.hash_state(&mut hasher);
        chef.hash_state(&mut hasher);
    }
    let kitchen = world.resource::<Kitchen>().unwrap();
    kitchen.target.hash_state(&mut hasher);
    kitchen.bumps.hash_state(&mut hasher);
    world.resource::<Dice>().unwrap().0.hash_state(&mut hasher);
    hasher.finish()
}

fn run() -> Vec<(u32, u64)> {
    let (mut world, mut phases) = kitchen();
    let mut checkpoints = vec![(0, hash(&mut world))];
    for n in 1..=600 {
        phases.run_step(&mut world);
        let solids = world.resource::<Scenery>().unwrap().0.clone();
        let mut inside = Vec::new();
        QueryState::<(&Key, &Body)>::new(&mut world).for_each(&mut world, |(key, body)| {
            if solids.collides(&body.0.aabb(), body.0.mask) {
                inside.push(*key);
            }
        });
        assert!(inside.is_empty(), "step {n}: {inside:?} inside a solid");
        if n % 60 == 0 {
            checkpoints.push((n, hash(&mut world)));
        }
    }
    checkpoints
}

/// The plain replay's golden, copied from `engine/physics/tests/replay.rs` (`GOLDEN`).
// Recorded again on 2026-11-15, natively and checked on WebAssembly, when M8's moves began to
// count touch (`Touch::Hits`, the owner's answer, DECISIONS.md, 2026-11-15, "Track G, the
// animals' jitter"): a move of no whole unit toward a wall a body touches is now a hit, so
// the wanderers, which turn round on a hit, bounce off a wall they press into a step or more
// sooner. Step 0 is unchanged; every checkpoint from step 60 on moved.
const GOLDEN: [u64; 11] = [
    0x55ccb1d26284281b,
    0x26b239e55c503054,
    0x79845c5e3f9f1a04,
    0x14c2ff5712f7ba58,
    0xdb8b687f211d22d5,
    0x73e006297865ac24,
    0x43899ad205e64a9c,
    0x9d87801a813a0bce,
    0xd75abc8da3521538,
    0x542a650d83090b1d,
    0xc006ef8cdadb8e65,
];

#[test]
fn the_kitchen_through_the_glue_matches_the_plain_replays_golden() {
    let got = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {:#018x?}", got);
}

#[test]
fn the_kitchen_through_the_glue_is_the_same_every_run() {
    assert_eq!(run(), run());
}
