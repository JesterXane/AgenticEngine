//! Sparse sets: components added and removed often, with no archetype move (`docs/design/ecs.md`,
//! "Other storage classes"; `DECISIONS.md`, "ECS Phase 0 plan", step 6).

use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::error::EcsError;
use engine_ecs::world::World;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

/// A sparse tag.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Marked;
impl Component for Marked {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Debug)]
struct Counted(Arc<AtomicUsize>);
impl Component for Counted {
    const STORAGE: Storage = Storage::Sparse;
}
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn count(counter: &Arc<AtomicUsize>) -> usize {
    counter.load(Ordering::Relaxed)
}

#[test]
fn adding_and_removing_moves_nothing() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let at = world.location(e);
    let archetypes = world.archetype_count();

    assert!(world.insert(e, Burning(5)));
    assert_eq!(world.get::<Burning>(e), Some(&Burning(5)));
    assert_eq!(world.location(e), at);
    assert_eq!(world.transitions_computed(), 0);
    assert_eq!(world.archetype_count(), archetypes);

    assert_eq!(world.remove::<Burning>(e), Some(Burning(5)));
    assert_eq!(world.get::<Burning>(e), None);
    assert_eq!(world.location(e), at);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn a_sparse_component_in_a_bundle_stays_out_of_the_archetype() {
    let mut world = World::new();
    let plain = world.spawn(Health(1));
    let burning = world.spawn((Health(2), Burning(7)));
    assert_eq!(
        world.location(plain).unwrap().archetype(),
        world.location(burning).unwrap().archetype()
    );
    assert_eq!(world.column_count(burning), Some(1));
    assert_eq!(world.get::<Burning>(burning), Some(&Burning(7)));
    assert_eq!(world.get::<Burning>(plain), None);
    assert_eq!(world.get::<Health>(burning), Some(&Health(2)));
}

#[test]
fn a_bundle_of_only_sparse_components_works() {
    let mut world = World::new();
    let e = world.spawn(Burning(1));
    assert_eq!(world.column_count(e), Some(0));
    assert_eq!(world.get::<Burning>(e), Some(&Burning(1)));
}

#[test]
fn a_value_changes_through_get_mut() {
    let mut world = World::new();
    let e = world.spawn(Burning(1));
    world.get_mut::<Burning>(e).unwrap().0 = 9;
    assert_eq!(world.get::<Burning>(e), Some(&Burning(9)));
}

#[test]
fn inserting_what_is_there_replaces_it_and_drops_the_old_value() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.insert(e, Counted(drops.clone()));
    world.insert(e, Counted(drops.clone()));
    assert_eq!(count(&drops), 1);
    assert_eq!(world.sparse_len::<Counted>(), 1);
    drop(world);
    assert_eq!(count(&drops), 2);
}

#[test]
fn removing_the_value_gives_it_to_the_caller() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Counted(drops.clone()));
    let value = world.remove::<Counted>(e).unwrap();
    assert_eq!(count(&drops), 0);
    drop(value);
    assert_eq!(count(&drops), 1);
    assert_eq!(world.remove::<Counted>(e).map(|_| ()), None);
}

#[test]
fn despawning_drops_the_value_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let a = world.spawn((Health(1), Counted(drops.clone())));
    let b = world.spawn((Health(2), Counted(drops.clone())));
    world.despawn(a);
    assert_eq!(count(&drops), 1);
    assert_eq!(world.sparse_len::<Counted>(), 1);
    assert!(world.get::<Counted>(b).is_some());
    drop(world);
    assert_eq!(count(&drops), 2);
}

#[test]
fn a_new_entity_in_a_reused_slot_doesnt_inherit_the_value() {
    let mut world = World::new();
    let old = world.spawn(Burning(1));
    world.despawn(old);
    let new = world.spawn(Health(2));
    assert_eq!(new.index(), old.index());
    assert_eq!(world.get::<Burning>(new), None);
    assert_eq!(world.get::<Burning>(old), None);
}

#[test]
fn stale_handles_do_nothing() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Burning(1));
    world.despawn(e);
    assert!(!world.insert(e, Counted(drops.clone())));
    assert_eq!(count(&drops), 1);
    assert_eq!(world.sparse_len::<Counted>(), 0);
    assert_eq!(world.get::<Burning>(e), None);
    assert_eq!(world.get_mut::<Burning>(e), None);
    assert_eq!(world.remove::<Burning>(e), None);
    assert_eq!(world.is_enabled::<Burning>(e), None);
}

#[test]
fn removing_one_leaves_the_others_right() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..5).map(|i| world.spawn(Burning(i))).collect();
    world.remove::<Burning>(made[1]);
    for (i, e) in made.iter().enumerate() {
        let expected = (i != 1).then_some(Burning(i as u32));
        assert_eq!(world.get::<Burning>(*e).copied(), expected, "{i}");
    }
    assert_eq!(world.sparse_len::<Burning>(), 4);
}

#[test]
fn entities_far_apart_each_keep_their_value() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..10_000).map(|i| world.spawn(Health(i))).collect();
    for e in made.iter().step_by(2_500) {
        world.insert(*e, Burning(e.index()));
    }
    let last = *made.last().unwrap();
    world.insert(last, Burning(last.index()));
    for e in made.iter().step_by(2_500).chain([&last]) {
        assert_eq!(world.get::<Burning>(*e), Some(&Burning(e.index())));
    }
    assert_eq!(world.get::<Burning>(made[1]), None);
    assert_eq!(world.sparse_len::<Burning>(), 5);
}

#[test]
fn a_visit_goes_through_the_dense_array() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..4)
        .map(|i| world.spawn((Health(i), Burning(i))))
        .collect();
    world.spawn(Health(99));
    world.remove::<Burning>(made[0]);

    let mut seen = Vec::new();
    world.for_each_sparse::<Burning>(|entity, value| {
        value.0 += 100;
        seen.push(entity);
    });
    // The last took the removed one's place, so the order is deterministic but not insertion.
    assert_eq!(seen, [made[3], made[1], made[2]]);
    assert_eq!(world.get::<Burning>(made[3]), Some(&Burning(103)));
}

#[test]
fn a_visit_for_a_type_never_used_does_nothing() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.for_each_sparse::<Burning>(|_, _| panic!("nothing should match"));
    assert_eq!(world.sparse_len::<Burning>(), 0);
}

#[test]
fn a_sparse_tag_reads_back() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    assert!(world.insert(e, Marked));
    assert_eq!(world.get::<Marked>(e), Some(&Marked));
    assert_eq!(world.remove::<Marked>(e), Some(Marked));
    assert_eq!(world.get::<Marked>(e), None);
}

#[test]
fn a_sparse_component_ignores_the_row_size_limits() {
    struct Huge(#[allow(dead_code)] Box<[u8; 20_000]>, [u8; 20_000]);
    impl Component for Huge {
        const STORAGE: Storage = Storage::Sparse;
    }

    let mut world = World::new();
    let e = world.spawn(Health(1));
    assert!(world.insert(e, Huge(Box::new([0; 20_000]), [7; 20_000])));
    assert_eq!(world.get::<Huge>(e).unwrap().1[19_999], 7);
    assert!(world.lints().is_empty(), "storing it sparse is the fix");
}

#[test]
fn enableable_and_sparse_together_is_an_error() {
    struct Both;
    impl Component for Both {
        const ENABLEABLE: bool = true;
        const STORAGE: Storage = Storage::Sparse;
    }

    let mut world = World::new();
    let error = world.register::<Both>().unwrap_err();
    assert!(
        matches!(error, EcsError::SparseEnableable { .. }),
        "{error}"
    );
}

#[test]
fn a_sparse_component_is_always_on() {
    let mut world = World::new();
    let e = world.spawn(Burning(1));
    let without = world.spawn(Health(1));
    assert_eq!(world.is_enabled::<Burning>(e), Some(true));
    assert_eq!(world.is_enabled::<Burning>(without), None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "for_each_sparse")]
fn a_chunk_visit_naming_a_sparse_component_panics() {
    let mut world = World::new();
    world.spawn((Health(1), Burning(1)));
    world.for_each_chunk::<(&Health, &Burning)>(|_, _| {});
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "twice")]
fn a_bundle_naming_a_sparse_component_twice_panics() {
    let mut world = World::new();
    world.spawn((Burning(1), Burning(2)));
}
