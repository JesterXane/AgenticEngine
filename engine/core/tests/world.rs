//! The fat-struct world: the game's entity struct in a growable array, with generational
//! handles, immediate despawn, most-recently-freed slot reuse and a flag word per entity.

use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::world::{Handle, World};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SOLID: u64 = 1 << 0;
const ENEMY: u64 = 1 << 1;
const FLYING: u64 = 1 << 2;

#[derive(Clone, Debug, Default, PartialEq)]
struct Entity {
    x: f64,
    hp: i32,
}

impl StateHash for Entity {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.x.hash_state(hasher);
        self.hp.hash_state(hasher);
    }
}

fn at(x: f64) -> Entity {
    Entity { x, hp: 1 }
}

#[test]
fn spawned_entities_are_found_by_handle() {
    let mut world = World::new();
    let a = world.spawn(at(1.0), 0);
    let b = world.spawn(at(2.0), 0);
    assert_ne!(a, b);
    assert_eq!(world.len(), 2);
    assert_eq!(world.get(a), Some(&at(1.0)));
    assert_eq!(world.get(b).map(|e| e.x), Some(2.0));
    world.get_mut(b).unwrap().hp = 5;
    assert_eq!(world.get(b).unwrap().hp, 5);
    assert!(world.contains(a));
}

#[test]
fn despawning_frees_the_slot_at_once_and_returns_the_entity() {
    let mut world = World::new();
    let a = world.spawn(at(1.0), SOLID);
    assert_eq!(world.despawn(a), Some(at(1.0)));
    assert_eq!(world.len(), 0);
    assert!(!world.contains(a));
    assert_eq!(world.get(a), None);
    assert_eq!(world.get_mut(a), None);
    assert_eq!(world.flags(a), None);
    assert_eq!(world.despawn(a), None, "already gone");
    assert!(!world.set_flags(a, ENEMY), "stale handles change nothing");
}

#[test]
fn a_reused_slot_gets_a_new_generation_so_old_handles_stay_stale() {
    let mut world = World::new();
    let old = world.spawn(at(1.0), 0);
    world.despawn(old);
    let new = world.spawn(at(2.0), 0);
    assert_eq!(new.index(), old.index(), "the freed slot is reused at once");
    assert_ne!(new.generation(), old.generation());
    assert_eq!(world.get(old), None);
    assert_eq!(world.get(new), Some(&at(2.0)));
}

#[test]
fn the_most_recently_freed_slot_is_reused_first() {
    let mut world = World::new();
    let handles: Vec<Handle> = (0..4).map(|i| world.spawn(at(i as f64), 0)).collect();
    world.despawn(handles[1]);
    world.despawn(handles[3]);
    assert_eq!(world.spawn(at(9.0), 0).index(), handles[3].index());
    assert_eq!(world.spawn(at(9.0), 0).index(), handles[1].index());
    assert_eq!(world.spawn(at(9.0), 0).index(), 4, "then the array grows");
}

#[test]
fn the_world_grows_past_its_starting_capacity() {
    let mut world = World::with_capacity(2);
    let handles: Vec<Handle> = (0..100).map(|i| world.spawn(at(i as f64), 0)).collect();
    assert_eq!(world.len(), 100);
    assert_eq!(world.get(handles[99]).unwrap().x, 99.0);
}

#[test]
fn iteration_visits_live_entities_in_slot_order() {
    let mut world = World::new();
    let h: Vec<Handle> = (0..5).map(|i| world.spawn(at(i as f64), 0)).collect();
    world.despawn(h[2]);
    let reused = world.spawn(at(7.0), 0);
    world.despawn(h[0]);
    let seen: Vec<(Handle, f64)> = world.iter().map(|(h, e)| (h, e.x)).collect();
    assert_eq!(seen, [(h[1], 1.0), (reused, 7.0), (h[3], 3.0), (h[4], 4.0)]);
    for (_, e) in world.iter_mut() {
        e.hp = 9;
    }
    assert!(world.iter().all(|(_, e)| e.hp == 9));
    assert_eq!(
        world.handles().collect::<Vec<_>>(),
        [h[1], reused, h[3], h[4]]
    );
}

#[test]
fn flags_are_kept_per_entity_and_filter_iteration() {
    let mut world = World::new();
    let wall = world.spawn(at(0.0), SOLID);
    let bat = world.spawn(at(1.0), ENEMY | FLYING);
    let crab = world.spawn(at(2.0), ENEMY | SOLID);
    assert_eq!(world.flags(bat), Some(ENEMY | FLYING));
    let matching = |world: &World<Entity>, mask| -> Vec<Handle> {
        world.iter_matching(mask).map(|(h, _)| h).collect()
    };
    assert_eq!(matching(&world, ENEMY), [bat, crab]);
    assert_eq!(
        matching(&world, ENEMY | SOLID),
        [crab],
        "every bit in the mask"
    );
    assert_eq!(
        matching(&world, 0),
        [wall, bat, crab],
        "no bits: everything"
    );
    assert!(world.set_flags(bat, ENEMY));
    assert_eq!(matching(&world, FLYING), []);
    for (_, e) in world.iter_matching_mut(SOLID) {
        e.hp = 0;
    }
    assert_eq!(world.get(wall).unwrap().hp, 0);
    assert_eq!(world.get(bat).unwrap().hp, 1);
}

#[test]
fn a_reused_slot_starts_with_its_new_flags() {
    let mut world = World::new();
    let a = world.spawn(at(0.0), SOLID | ENEMY);
    world.despawn(a);
    let b = world.spawn(at(0.0), FLYING);
    assert_eq!(world.flags(b), Some(FLYING));
}

#[test]
fn handles_hash_and_compare_by_index_and_generation() {
    let mut world = World::<Entity>::new();
    let a = world.spawn(at(0.0), 0);
    world.despawn(a);
    let b = world.spawn(at(0.0), 0);
    assert_ne!(state_hash(&a), state_hash(&b));
    assert!(a < b, "ordered by index, then generation");
}

fn scripted() -> World<Entity> {
    let mut world = World::new();
    let h: Vec<Handle> = (0..6)
        .map(|i| world.spawn(at(i as f64 * 1.5), if i % 2 == 0 { SOLID } else { ENEMY }))
        .collect();
    world.despawn(h[4]);
    world.despawn(h[1]);
    world.spawn(at(-2.0), FLYING);
    world.set_flags(h[0], SOLID | ENEMY);
    world
}

#[test]
fn the_state_hash_covers_entities_flags_generations_and_the_free_order() {
    assert_eq!(state_hash(&scripted()), state_hash(&scripted()));

    // The same live entities, but different slots free: future spawns would differ.
    let mut a = World::new();
    let a1 = a.spawn(at(0.0), 0);
    let a2 = a.spawn(at(0.0), 0);
    a.despawn(a1);
    a.despawn(a2);
    let mut b = World::new();
    let b1 = b.spawn(at(0.0), 0);
    let b2 = b.spawn(at(0.0), 0);
    b.despawn(b2);
    b.despawn(b1);
    assert_ne!(state_hash(&a), state_hash(&b));

    let mut flagged = scripted();
    let first = flagged.handles().next().unwrap();
    flagged.set_flags(first, 0);
    assert_ne!(state_hash(&flagged), state_hash(&scripted()));
}

/// Recorded natively on Oct 30, 2026; the WebAssembly build must match.
const SCRIPTED_GOLDEN: u64 = 0x04b1_340e_ca5e_38f8;

#[test]
fn the_scripted_world_matches_its_golden_hash() {
    assert_eq!(
        state_hash(&scripted()),
        SCRIPTED_GOLDEN,
        "got {:#018x}",
        state_hash(&scripted())
    );
}
