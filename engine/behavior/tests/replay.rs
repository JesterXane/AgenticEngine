//! M11 step 7: a replay golden. 60 animals share one graze, alert and flee tree, reacting to a
//! scripted "player" point, for 600 steps, hashed every 60. Positions move by plain velocity.
//!
//! The same constant is checked natively and as WebAssembly. Today's shared golden stays until
//! the two builds first differ; then each target gets its own (CLAUDE.md rule 5).

use engine_behavior::{
    BrainState, Context, Curve, Dice, Status, Tree, action, condition, cooldown, option, selector,
    sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec2;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Graze,
    Alert,
    Wander,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    ThreatNear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {
    Hunger,
    Threat,
    Calm,
}

type HerdTree = Tree<Act, Cond, In>;

#[derive(Clone, Debug)]
struct Animal {
    pos: Vec2,
    vel: Vec2,
    hunger: f64,
    counter: u32,
    brain: BrainState,
    intent: Option<Act>,
}

/// A component of the test's ECS world (`DECISIONS.md`, "ECS Phase 6, the engine port").
impl Component for Animal {}

impl StateHash for Animal {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.vel.hash_state(hasher);
        self.hunger.hash_state(hasher);
        self.counter.hash_state(hasher);
        self.brain.hash_state(hasher);
        let intent: u8 = match self.intent {
            None => 0,
            Some(Act::Flee) => 1,
            Some(Act::Graze) => 2,
            Some(Act::Alert) => 3,
            Some(Act::Wander) => 4,
        };
        intent.hash_state(hasher);
    }
}

/// What the tree may read: a copy of the animal's own fields and the player's position.
struct View {
    pos: Vec2,
    hunger: f64,
    player: Vec2,
}

impl Context<Cond, In> for View {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::ThreatNear => (self.pos - self.player).length() < 40.0,
        }
    }

    fn input(&self, k: &In) -> f64 {
        let near = (self.pos - self.player).length() / 120.0;
        match k {
            In::Hunger => self.hunger,
            In::Threat => 1.0 - near,
            In::Calm => near,
        }
    }
}

fn herd_tree() -> HerdTree {
    let tree = Tree::build(selector(vec![
        sequence(vec![condition(Cond::ThreatNear), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Graze))
                .consider(In::Hunger, Curve::Ease(Ease::Linear))
                .running_bonus(0.25),
            option(action(Act::Alert))
                .consider(In::Threat, Curve::Ease(Ease::OutQuad))
                .weight(0.9),
            option(cooldown(30, action(Act::Wander))).consider(
                In::Calm,
                Curve::Piecewise(vec![(0.0, 0.0), (0.5, 0.2), (1.0, 0.6)]),
            ),
        ]),
    ]));
    match tree {
        Ok(tree) => tree,
        Err(errors) => panic!("{errors:?}"),
    }
}

struct Herd {
    tree: HerdTree,
    world: World,
    /// Every entity, in spawn order: the order the old world's slots were visited in.
    order: Vec<Entity>,
    player: Vec2,
    step: u32,
}

impl StateHash for Herd {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.order.len() as u64).hash_state(hasher);
        for &e in &self.order {
            e.index().hash_state(hasher);
            self.world
                .get::<Animal>(e)
                .expect("alive")
                .hash_state(hasher);
        }
        self.player.hash_state(hasher);
        self.step.hash_state(hasher);
    }
}

fn herd() -> Herd {
    let tree = herd_tree();
    let mut rng = Pcg32::new(SEED, 3);
    let mut world = World::new();
    let mut order: Vec<Entity> = Vec::new();
    for _ in 0..60 {
        order.push(world.spawn((Animal {
            pos: Vec2::new(rng.range_f64(0.0, 320.0), rng.range_f64(0.0, 240.0)),
            vel: Vec2::ZERO,
            hunger: rng.next_f64(),
            counter: 0,
            brain: tree.brain(),
            intent: None,
        },)));
    }
    Herd {
        tree,
        world,
        order,
        player: Vec2::ZERO,
        step: 0,
    }
}

fn step(h: &mut Herd) {
    let t = h.step as f64;
    h.player = Vec2::new(160.0 + 120.0 * cos(t * 0.02), 120.0 + 80.0 * sin(t * 0.031));
    // The brain system.
    for &handle in &h.order {
        let a = h.world.get_mut::<Animal>(handle).expect("alive");
        let view = View {
            pos: a.pos,
            hunger: a.hunger,
            player: h.player,
        };
        let dice = Dice {
            seed: SEED,
            entity: handle.index(),
            step: h.step,
        };
        h.tree.tick(&mut a.brain, &view, dice);
        a.intent = h.tree.intent(&a.brain).copied();
    }
    // The game's own systems carry the intents out and report.
    for &handle in &h.order {
        let a = h.world.get_mut::<Animal>(handle).expect("alive");
        let away = a.pos - h.player;
        match a.intent {
            Some(Act::Flee) => {
                a.vel = away.normalized_or_zero() * 60.0;
                if away.length() > 80.0 {
                    a.brain.report(Status::Success);
                }
            }
            Some(Act::Graze) => {
                a.vel = Vec2::ZERO;
                a.hunger -= 0.01;
                if a.hunger <= 0.1 {
                    a.brain.report(Status::Success);
                }
            }
            Some(Act::Alert) => {
                a.vel = Vec2::ZERO;
                a.counter += 1;
                if a.counter >= 20 {
                    a.counter = 0;
                    a.brain.report(Status::Success);
                }
            }
            Some(Act::Wander) => {
                if a.brain.intent_is_new() {
                    let angle = engine_core::hash::to_unit_f64(engine_core::hash::hash2(
                        handle.index(),
                        h.step,
                        SEED,
                    )) * core::f64::consts::TAU;
                    a.vel = Vec2::new(cos(angle), sin(angle)) * 20.0;
                    a.counter = 0;
                }
                a.counter += 1;
                if a.counter >= 45 {
                    a.counter = 0;
                    a.brain.report(Status::Success);
                }
            }
            None => a.vel = a.vel * 0.9,
        }
        a.hunger = (a.hunger + 0.002).min(1.0);
        a.pos += a.vel * DT;
        a.pos = Vec2::new(a.pos.x.clamp(0.0, 320.0), a.pos.y.clamp(0.0, 240.0));
    }
    h.step += 1;
}

fn run() -> Vec<(u32, u64)> {
    let mut h = herd();
    let mut checkpoints = vec![(0, state_hash(&h))];
    for n in 1..=600 {
        step(&mut h);
        if n % 60 == 0 {
            checkpoints.push((n, state_hash(&h)));
        }
    }
    checkpoints
}

// GOLDEN: record on first run (native, then check the wasm build reaches the same values).
const GOLDEN: [u64; 11] = [
    0x19cc0f346f6be756,
    0x681d64574bc07475,
    0x4f9040d92e0607a6,
    0xe23f91650174da9d,
    0x47632bc6b6331a44,
    0x6f6bed0d53bff69d,
    0x379e8617366e20b4,
    0x555b268b515c6143,
    0xf57f45855b0969ce,
    0x96274bf29ff0c7b0,
    0x78de70673f4dbf5a,
];

#[test]
fn the_herd_replay_matches_its_golden_hashes() {
    let got = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_herd_replay_is_the_same_every_run() {
    assert_eq!(run(), run());
}

#[test]
fn the_herd_uses_every_action() {
    let mut h = herd();
    let mut seen = [false; 4];
    for _ in 0..600 {
        step(&mut h);
        for &e in &h.order {
            let a = h.world.get::<Animal>(e).expect("alive");
            if let Some(act) = a.intent {
                seen[act as usize] = true;
            }
        }
    }
    assert_eq!(seen, [true; 4], "flee, graze, alert, wander");
}
