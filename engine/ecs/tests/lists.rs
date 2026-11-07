//! The relation index's list arena (`DECISIONS.md`, "ECS relation gate miss, step 11"): each owner's
//! list, found by entity index, in one arena in the order made.

use engine_ecs::entity::Entity;
use engine_ecs::storage::Lists;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn entity(index: u32, generation: u32) -> Entity {
    Entity::from_bits(u64::from(index) | (u64::from(generation) << 32))
}

#[test]
fn each_owner_keeps_its_own_list_in_the_order_pushed() {
    let mut lists = Lists::new();
    let (a, b) = (entity(3, 0), entity(9, 0));
    for i in 0..5 {
        lists.push(a, i);
        lists.push(b, 100 + i);
    }
    assert_eq!(lists.get(a), [0, 1, 2, 3, 4]);
    assert_eq!(lists.get(b), [100, 101, 102, 103, 104]);
    assert_eq!(lists.get(entity(4, 0)), [] as [i32; 0]);
    lists.get_mut(a)[1] = 7;
    assert_eq!(lists.get(a), [0, 7, 2, 3, 4]);
}

#[test]
fn another_generation_at_the_same_index_sees_nothing() {
    let mut lists = Lists::new();
    lists.push(entity(2, 0), 'x');
    assert_eq!(lists.get(entity(2, 1)), [] as [char; 0]);
    assert_eq!(lists.take(entity(2, 1)), Vec::<char>::new());
    assert_eq!(lists.get(entity(2, 0)), ['x']);
}

#[test]
#[should_panic(expected = "still has a list")]
fn a_new_generation_cant_push_over_an_old_list() {
    let mut lists = Lists::new();
    lists.push(entity(2, 0), 1);
    lists.push(entity(2, 1), 2);
}

#[test]
fn removing_keeps_the_order_and_an_empty_list_goes() {
    let mut lists = Lists::new();
    let a = entity(0, 0);
    for i in 0..4 {
        lists.push(a, i);
    }
    assert_eq!(lists.remove(a, 1), 1);
    assert_eq!(lists.get(a), [0, 2, 3]);
    assert_eq!(lists.take(a), [0, 2, 3]);
    assert!(lists.get(a).is_empty());
    assert_eq!(lists.owners(), 0);
    lists.push(a, 9);
    assert_eq!(lists.get(a), [9]);
}

#[test]
fn lists_made_in_order_lie_in_order() {
    let mut lists = Lists::new();
    for index in 0..100 {
        for i in 0..10 {
            lists.push(entity(index, 0), index * 10 + i);
        }
    }
    // Each list ends where the next begins: a visit in owner order reads straight through.
    let firsts: Vec<*const u32> = (0..100).map(|i| lists.get(entity(i, 0)).as_ptr()).collect();
    for pair in firsts.windows(2) {
        let gap = (pair[1] as usize - pair[0] as usize) / size_of::<u32>();
        assert!(gap <= 16, "lists lie close together, {gap} apart");
    }
}

#[test]
fn growing_lists_keep_their_values_and_compaction_reclaims_space() {
    let mut lists = Lists::new();
    // Interleaved, so no list can grow in place, and every growth moves one.
    for i in 0..1_000u32 {
        for owner in 0..8 {
            lists.push(entity(owner, 0), i * 8 + owner);
        }
    }
    for owner in 0..8 {
        let expected: Vec<u32> = (0..1_000).map(|i| i * 8 + owner).collect();
        assert_eq!(lists.get(entity(owner, 0)), expected);
    }
    assert!(
        lists.arena_len() <= 2 * 8 * 1_024,
        "holes past half are compacted: {}",
        lists.arena_len()
    );
}

#[derive(Debug)]
struct Counted(Arc<AtomicUsize>);
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn every_value_drops_exactly_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    {
        let mut lists = Lists::new();
        for i in 0..300u32 {
            lists.push(entity(i % 7, 0), Counted(drops.clone()));
        }
        drop(lists.remove(entity(0, 0), 0));
        assert_eq!(drops.load(Ordering::Relaxed), 1);
        drop(lists.take(entity(1, 0)));
        let taken = 1 + 300 / 7 + 1;
        assert_eq!(drops.load(Ordering::Relaxed), taken);
    }
    assert_eq!(
        drops.load(Ordering::Relaxed),
        300,
        "the rest drop with the arena"
    );
}
