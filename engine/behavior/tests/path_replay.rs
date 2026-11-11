//! M12 step 7: a replay golden. 30 villagers walk to 6 tables and one bigger chef walks between
//! counters, all by A* on their size class's grid, smoothed and followed. A door is stamped shut
//! at step 300, and paths through it are planned again. 900 steps, hashed every 90.
//!
//! The decided plan names flow fields for the villagers; flow fields come later
//! (`DECISIONS.md`, Nov 9: "A* first, flow fields later"), so the villagers use A* here.
//! The same constant is checked natively and as WebAssembly. Today's shared golden stays until
//! the two builds first differ; then each target gets its own (CLAUDE.md rule 5).

use engine_behavior::path::{
    CellRect, FollowSettings, Follower, NavGrid, SizeClasses, Steer, StepCosts, WALL, astar, smooth,
};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec2;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const CELL: f64 = 16.0;
const DT: f64 = 1.0 / 60.0;
const HALL: [&str; 16] = [
    "########################",
    "#..........#...........#",
    "#..........#...........#",
    "#..##..##..#...........#",
    "#..........#....##.....#",
    "#..........#....##.....#",
    "#..##..##..............#",
    "#..........#...........#",
    "#..........#....##.....#",
    "#..##..##..#....##.....#",
    "#..........#...........#",
    "#..........#...........#",
    "#######.####...........#",
    "#......................#",
    "#......................#",
    "########################",
];
/// The doorway in the middle wall, at column 11, row 6.
const DOOR: CellRect = CellRect {
    x: 11,
    y: 6,
    w: 1,
    h: 1,
};
const TABLES: [(u32, u32); 6] = [(2, 2), (6, 2), (9, 4), (2, 8), (6, 8), (9, 10)];
const COUNTERS: [(u32, u32); 3] = [(14, 2), (20, 7), (14, 11)];

#[derive(Clone, Debug)]
struct Walker {
    pos: Vec2,
    class: u32,
    goal: u32,
    path: Vec<u32>,
    planned: u32,
    follower: Follower,
    waits: u32,
}

/// A component of the test's ECS world (`DECISIONS.md`, "ECS Phase 6, the engine port").
impl Component for Walker {}

impl StateHash for Walker {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.class.hash_state(hasher);
        self.goal.hash_state(hasher);
        self.path.hash_state(hasher);
        self.planned.hash_state(hasher);
        self.follower.hash_state(hasher);
        self.waits.hash_state(hasher);
    }
}

struct Hall {
    classes: SizeClasses,
    world: World,
    /// Every entity, in spawn order: the order the old world's slots were visited in.
    order: Vec<Entity>,
    step: u32,
}

impl StateHash for Hall {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.classes.base().hash_state(hasher);
        (self.order.len() as u64).hash_state(hasher);
        for &e in &self.order {
            e.index().hash_state(hasher);
            self.world
                .get::<Walker>(e)
                .expect("alive")
                .hash_state(hasher);
        }
        self.step.hash_state(hasher);
    }
}

fn settings(class: u32) -> FollowSettings {
    FollowSettings {
        speed: if class == 0 { 40.0 } else { 30.0 },
        arrive_radius: 2.0,
        waypoint_radius: 4.0,
        min_progress: 0.05,
        blocked_steps: 30,
    }
}

fn goal_for(i: u32, round: u32, class: u32) -> (u32, u32) {
    if class == 0 {
        TABLES[((i + round) % 6) as usize]
    } else {
        COUNTERS[(round % 3) as usize]
    }
}

fn plan(classes: &SizeClasses, w: &mut Walker) {
    let grid = classes.grid(w.class as usize);
    let (x, y) = (
        (w.pos.x / CELL).floor() as u32,
        (w.pos.y / CELL).floor() as u32,
    );
    let from = grid.index(x, y);
    w.planned = grid.revision();
    w.waits = 0;
    match astar(grid, from, w.goal, 4_000) {
        Ok(path) => {
            let points = smooth(grid, &path.nodes)
                .iter()
                .map(|&n| grid.center(n, Vec2::ZERO, CELL))
                .collect();
            w.path = path.nodes;
            w.follower = Follower::new(points);
        }
        Err(_) => {
            w.path.clear();
            w.follower = Follower::new(Vec::new());
            w.waits = 60;
        }
    }
}

fn hall() -> Hall {
    let base = NavGrid::from_rows(&HALL, StepCosts::default()).unwrap();
    let classes = SizeClasses::new(base, &[0, 1]);
    let mut world = World::new();
    let mut order: Vec<Entity> = Vec::new();
    let mut rng = Pcg32::new(1621, 21);
    let mut spawned = 0;
    while spawned < 31 {
        let class = if spawned == 30 { 1 } else { 0 };
        let grid = classes.grid(class as usize);
        // The chef starts in the kitchen, on the right; villagers anywhere.
        let (x, y) = if class == 1 {
            (16, 2)
        } else {
            (1 + rng.below(22), 1 + rng.below(14))
        };
        if !grid.passable_at(x as i64, y as i64) {
            continue;
        }
        let (gx, gy) = goal_for(spawned, 0, class);
        let mut w = Walker {
            pos: grid.center(grid.index(x, y), Vec2::ZERO, CELL),
            class,
            goal: grid.index(gx, gy),
            path: Vec::new(),
            planned: 0,
            follower: Follower::new(Vec::new()),
            waits: 0,
        };
        plan(&classes, &mut w);
        order.push(world.spawn((w,)));
        spawned += 1;
    }
    Hall {
        classes,
        world,
        order,
        step: 0,
    }
}

fn step(h: &mut Hall) {
    if h.step == 300 {
        h.classes.stamp(DOOR, WALL);
    }
    for &handle in &h.order {
        let w = h.world.get_mut::<Walker>(handle).expect("alive");
        if w.waits > 0 {
            w.waits -= 1;
            if w.waits == 0 {
                plan(&h.classes, w);
            }
            continue;
        }
        let grid = h.classes.grid(w.class as usize);
        if grid.changed_since(w.planned, &w.path) {
            plan(&h.classes, w);
        }
        match w.follower.update(w.pos, &settings(w.class)) {
            Steer::Move(v) => w.pos += v * DT,
            Steer::Repath => plan(&h.classes, w),
            Steer::Arrived => {
                let round = h.step / 60 + 1;
                let (gx, gy) = goal_for(handle.index(), round, w.class);
                w.goal = h.classes.grid(w.class as usize).index(gx, gy);
                plan(&h.classes, w);
            }
        }
    }
    h.step += 1;
}

fn run() -> Vec<(u32, u64)> {
    let mut h = hall();
    let mut checkpoints = vec![(0, state_hash(&h))];
    for n in 1..=900 {
        step(&mut h);
        if n % 90 == 0 {
            checkpoints.push((n, state_hash(&h)));
        }
    }
    checkpoints
}

// GOLDEN: record on first run (native, then check the wasm build reaches the same values).
const GOLDEN: [u64; 11] = [
    0xb34b85ed4361cfde,
    0x3479d33bfd07cc1b,
    0x5964058a344ecb37,
    0xa048fe06bc2ceb42,
    0x48bd47b836e1f34b,
    0xa3b98a9b7c5cc4b2,
    0xf22eb603a9d0a910,
    0x8cfcba796fbb8013,
    0x036ebef7d27bed97,
    0x540fa6933e505451,
    0xd5b6c0bc37f13ab9,
];

#[test]
fn the_hall_replay_matches_its_golden_hashes() {
    let got = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_hall_replay_is_the_same_every_run() {
    assert_eq!(run(), run());
}

#[test]
fn nobody_plans_through_the_shut_door() {
    let mut h = hall();
    for _ in 0..900 {
        step(&mut h);
        if h.step > 300 {
            let door = h.classes.base().index(DOOR.x, DOOR.y);
            for &e in &h.order {
                let w = h.world.get::<Walker>(e).expect("alive");
                assert!(!w.path.contains(&door), "step {}", h.step);
            }
        }
    }
}
