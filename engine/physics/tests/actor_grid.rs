//! M8 step 4: the dynamic actor grid, rebuilt each step, answering overlap queries with a layer
//! and mask. Actors don't block each other; these queries are how they find each other.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, ActorGrid};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const CHEF: u32 = 1 << 0;
const DINER: u32 = 1 << 1;
const PROP: u32 = 1 << 2;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn random_box(rng: &mut Pcg32) -> Aabb {
    b(
        range(rng, -50, 250),
        range(rng, -50, 250),
        range(rng, 0, 40),
        range(rng, 0, 40),
    )
}

fn random_actor(rng: &mut Pcg32) -> Actor {
    let aabb = random_box(rng);
    Actor::new(
        aabb.pos,
        aabb.size,
        [CHEF, DINER, PROP][rng.below(3) as usize],
        0,
    )
}

/// The actors, keyed by plain numbers as the grid's tests do (`DECISIONS.md`, "ECS Phase 6, the
/// engine port"): a key is a slot, and a removed actor's slot stays empty, so keys aren't reused.
#[derive(Default)]
struct Actors(Vec<Option<Actor>>);

impl Actors {
    fn spawn(&mut self, actor: Actor) -> u32 {
        self.0.push(Some(actor));
        (self.0.len() - 1) as u32
    }

    fn despawn(&mut self, key: u32) {
        self.0[key as usize] = None;
    }

    fn contains(&self, key: u32) -> bool {
        self.0.get(key as usize).is_some_and(Option::is_some)
    }

    fn get(&self, key: u32) -> Option<&Actor> {
        self.0.get(key as usize).and_then(Option::as_ref)
    }

    fn iter(&self) -> impl Iterator<Item = (u32, &Actor)> {
        self.0
            .iter()
            .enumerate()
            .filter_map(|(k, a)| a.as_ref().map(|a| (k as u32, a)))
    }

    fn len(&self) -> usize {
        self.iter().count()
    }

    fn keys(&self) -> Vec<u32> {
        self.iter().map(|(k, _)| k).collect()
    }
}

fn rebuild(grid: &mut ActorGrid<u32>, world: &Actors) {
    grid.clear();
    for (key, actor) in world.iter() {
        grid.insert(key, actor.aabb(), actor.layer);
    }
}

fn brute_force(world: &Actors, query: &Aabb, mask: u32) -> Vec<u32> {
    let mut out: Vec<u32> = world
        .iter()
        .filter(|(_, a)| a.layer & mask != 0 && a.aabb().overlaps(query))
        .map(|(k, _)| k)
        .collect();
    out.sort();
    out
}

#[test]
fn queries_equal_brute_force_and_come_back_sorted() {
    let mut rng = Pcg32::new(85, 1);
    for case in 0..300 {
        let mut world = Actors::default();
        for _ in 0..60 {
            world.spawn(random_actor(&mut rng));
        }
        // Grid bounds smaller than the actors' spread: items outside still answer.
        let cell = [1, 8, 32, 500][case % 4];
        let mut grid = ActorGrid::new(b(0, 0, 200, 200), cell);
        rebuild(&mut grid, &world);
        for _ in 0..30 {
            let query = random_box(&mut rng);
            let mask = [CHEF, DINER | PROP, u32::MAX, 0][rng.below(4) as usize];
            let got = grid.query(&query, mask);
            assert_eq!(got, brute_force(&world, &query, mask), "case {case}");
            assert!(got.windows(2).all(|w| w[0] < w[1]), "sorted, no repeats");
        }
    }
}

#[test]
fn a_despawned_actor_is_never_returned() {
    let mut rng = Pcg32::new(86, 1);
    let mut world = Actors::default();
    let mut grid = ActorGrid::new(b(0, 0, 200, 200), 16);
    let everything = b(-1000, -1000, 3000, 3000);
    for step in 0..200 {
        if world.len() < 40 || rng.below(2) == 0 {
            world.spawn(random_actor(&mut rng));
        }
        let keys = world.keys();
        if !keys.is_empty() && rng.below(2) == 0 {
            let gone = keys[rng.below(keys.len() as u32) as usize];
            world.despawn(gone);
        }
        rebuild(&mut grid, &world);
        for h in grid.query(&everything, u32::MAX) {
            assert!(world.contains(h), "step {step}: {h:?}");
        }
        assert_eq!(
            grid.query(&everything, u32::MAX),
            brute_force(&world, &everything, u32::MAX)
        );
    }
}

#[test]
fn touching_actors_dont_overlap_and_layers_filter() {
    let mut world = Actors::default();
    let chef = world.spawn(Actor::new(IVec2::new(0, 0), IVec2::new(10, 10), CHEF, 0));
    let diner = world.spawn(Actor::new(IVec2::new(10, 0), IVec2::new(10, 10), DINER, 0));
    let prop = world.spawn(Actor::new(IVec2::new(5, 5), IVec2::new(10, 10), PROP, 0));
    let mut grid = ActorGrid::new(b(0, 0, 100, 100), 10);
    rebuild(&mut grid, &world);
    let chef_box = world.get(chef).unwrap().aabb();
    assert_eq!(grid.query(&chef_box, u32::MAX), [chef, prop]);
    assert_eq!(grid.query(&chef_box, DINER), Vec::<u32>::new());
    assert_eq!(grid.query(&b(9, 0, 2, 2), DINER | CHEF), [chef, diner]);
}

#[test]
fn clearing_empties_the_grid() {
    let mut world = Actors::default();
    let h = world.spawn(Actor::new(IVec2::ZERO, IVec2::new(4, 4), CHEF, 0));
    let mut grid = ActorGrid::new(b(0, 0, 64, 64), 8);
    grid.insert(h, b(0, 0, 4, 4), CHEF);
    assert_eq!(grid.len(), 1);
    grid.clear();
    assert_eq!(grid.len(), 0);
    assert!(grid.query(&b(0, 0, 4, 4), u32::MAX).is_empty());
}

#[test]
#[should_panic(expected = "cell")]
fn a_cell_size_below_1_is_refused() {
    let _ = ActorGrid::<u32>::new(b(0, 0, 10, 10), 0);
}
