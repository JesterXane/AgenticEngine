//! M8 step 5: a replay golden. A kitchen-like room of tiles and counter boxes, one chef walking
//! between counters and 40 wanderers driven by `Pcg32`, for 600 steps, hashed every 60.
//!
//! The same constant is checked natively and as WebAssembly. Today's shared golden stays until
//! the two builds first differ; then each target gets its own (CLAUDE.md rule 5).

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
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

#[derive(Clone, Copy, Debug)]
struct Person {
    actor: Actor,
    vel: Vec2,
    chef: bool,
}

/// A component of the test's ECS world (`DECISIONS.md`, "ECS Phase 6, the engine port").
impl Component for Person {}

impl StateHash for Person {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.actor.hash_state(hasher);
        self.vel.hash_state(hasher);
        self.chef.hash_state(hasher);
    }
}

struct Kitchen {
    world: World,
    /// Every entity, in spawn order: the order the old world's slots were visited in.
    order: Vec<Entity>,
    solids: Solids,
    grid: ActorGrid<Entity>,
    counters: Vec<IVec2>,
    target: u32,
    bumps: u32,
    rng: Pcg32,
}

impl StateHash for Kitchen {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.order.len() as u64).hash_state(hasher);
        for &e in &self.order {
            e.index().hash_state(hasher);
            self.world
                .get::<Person>(e)
                .expect("alive")
                .hash_state(hasher);
        }
        self.target.hash_state(hasher);
        self.bumps.hash_state(hasher);
        self.rng.hash_state(hasher);
    }
}

fn kitchen() -> Kitchen {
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
    let solids = Solids::new(boxes, Some(map), 32);
    let mut rng = Pcg32::new(1621, 8);
    let mut world = World::new();
    let mut order: Vec<Entity> = Vec::new();
    order.push(world.spawn((Person {
        actor: Actor::new(
            IVec2::new(30, 30),
            IVec2::new(10, 12),
            PEOPLE,
            WALLS | COUNTERS,
        ),
        vel: Vec2::ZERO,
        chef: true,
    },)));
    while order.len() < 41 {
        let pos = IVec2::new(20 + rng.below(280) as i32, 20 + rng.below(180) as i32);
        let actor = Actor::new(pos, IVec2::new(8, 8), PEOPLE, WALLS | COUNTERS);
        if !solids.collides(&actor.aabb(), actor.mask) {
            order.push(world.spawn((Person {
                actor,
                vel: Vec2::ZERO,
                chef: false,
            },)));
        }
    }
    Kitchen {
        world,
        order,
        solids,
        grid: ActorGrid::new(Aabb::new(IVec2::ZERO, IVec2::new(320, 224)), 32),
        counters: vec![
            IVec2::new(30, 150),
            IVec2::new(230, 50),
            IVec2::new(200, 170),
            IVec2::new(120, 30),
        ],
        target: 0,
        bumps: 0,
        rng,
    }
}

fn step(k: &mut Kitchen) {
    let goal = k.counters[k.target as usize];
    for &e in &k.order {
        let p = k.world.get_mut::<Person>(e).expect("alive");
        if p.chef {
            let to = (goal - p.actor.pos).as_vec2();
            if to.length() < 4.0 {
                k.target = (k.target + 1) % k.counters.len() as u32;
            }
            p.vel = to.normalized_or_zero() * 50.0;
        } else if k.rng.below(40) == 0 {
            p.vel = Vec2::new(k.rng.range_f64(-40.0, 40.0), k.rng.range_f64(-40.0, 40.0));
        }
        if p.actor.move_x(p.vel.x * DT, &k.solids).is_some() {
            p.vel.x = -p.vel.x;
            p.actor.remainder.x = 0.0;
        }
        if p.actor.move_y(p.vel.y * DT, &k.solids).is_some() {
            p.vel.y = -p.vel.y;
            p.actor.remainder.y = 0.0;
        }
    }
    k.grid.clear();
    for &e in &k.order {
        let p = k.world.get::<Person>(e).expect("alive");
        k.grid.insert(e, p.actor.aabb(), p.actor.layer);
    }
    let (chef, chef_box) = k
        .order
        .iter()
        .map(|&e| (e, k.world.get::<Person>(e).expect("alive")))
        .find(|(_, p)| p.chef)
        .map(|(e, p)| (e, p.actor.aabb()))
        .unwrap();
    let near = k.grid.query(&chef_box, PEOPLE);
    k.bumps += near.iter().filter(|&&h| h != chef).count() as u32;
}

fn run() -> Vec<(u32, u64)> {
    let mut k = kitchen();
    let mut checkpoints = vec![(0, state_hash(&k))];
    for n in 1..=600 {
        step(&mut k);
        for &e in &k.order {
            let p = k.world.get::<Person>(e).expect("alive");
            assert!(
                !k.solids.collides(&p.actor.aabb(), p.actor.mask),
                "step {n}"
            );
        }
        if n % 60 == 0 {
            checkpoints.push((n, state_hash(&k)));
        }
    }
    checkpoints
}

// GOLDEN: record on first run (native, then check the wasm build reaches the same values).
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
fn the_kitchen_replay_matches_its_golden_hashes() {
    let got = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {:#018x?}", got);
}

#[test]
fn the_kitchen_replay_is_the_same_every_run() {
    assert_eq!(run(), run());
}
