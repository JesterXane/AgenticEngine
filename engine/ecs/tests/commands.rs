//! Command buffers: structural changes recorded and applied together, with each entity moving at
//! most once (`docs/design/ecs.md`, "Structural changes and commands"; `DECISIONS.md`, "ECS buffered
//! spawn").

use engine_ecs::bundle::{ConstShared, PerChunk, Shared};
use engine_ecs::commands::CommandBuffer;
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Armor(u32);
impl Component for Armor {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Speed(u32);
impl Component for Speed {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds(u32);
impl ChunkComponent for Bounds {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}

#[derive(Debug)]
struct Counted(Arc<AtomicUsize>);
impl Component for Counted {}
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn count(counter: &Arc<AtomicUsize>) -> usize {
    counter.load(Ordering::Relaxed)
}

#[test]
fn nothing_happens_until_the_buffer_is_applied() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(2));
    buffer.spawn(Health(3));
    assert_eq!(world.get::<Armor>(e), None);
    assert_eq!(world.len(), 1);

    world.apply(&mut buffer);
    assert_eq!(world.get::<Armor>(e), Some(&Armor(2)));
    assert_eq!(world.len(), 2);
}

#[test]
fn applying_empties_the_buffer() {
    let mut world = World::new();
    let mut buffer = CommandBuffer::new();
    buffer.spawn(Health(1));
    assert_eq!(buffer.len(), 1);
    world.apply(&mut buffer);
    assert!(buffer.is_empty());
    world.apply(&mut buffer);
    assert_eq!(world.len(), 1);
}

#[test]
fn a_pending_spawn_gets_its_entity_when_applied() {
    let mut world = World::new();
    let mut buffer = CommandBuffer::new();
    let pending = buffer.spawn((Health(1), Armor(2)));
    let applied = world.apply(&mut buffer);
    let e = applied.entity(pending).unwrap();
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
    assert_eq!(world.get::<Armor>(e), Some(&Armor(2)));
}

#[test]
fn entities_are_numbered_in_the_order_they_were_recorded() {
    let mut world = World::new();
    let mut buffer = CommandBuffer::new();
    let a = buffer.spawn(Health(1));
    let b = buffer.spawn(Armor(2));
    let c = buffer.spawn(Health(3));
    let applied = world.apply(&mut buffer);
    let index = |p| applied.entity(p).map(Entity::index);
    assert_eq!([index(a), index(b), index(c)], [Some(0), Some(1), Some(2)]);
}

#[test]
fn later_commands_can_target_a_pending_spawn_and_it_moves_nothing() {
    let mut world = World::new();
    let mut buffer = CommandBuffer::new();
    let pending = buffer.spawn(Health(1));
    buffer.insert(pending, Armor(2));
    buffer.insert(pending, Speed(3));
    buffer.remove::<Health>(pending);
    let applied = world.apply(&mut buffer);

    let e = applied.entity(pending).unwrap();
    assert_eq!(world.get::<Health>(e), None);
    assert_eq!(world.get::<Armor>(e), Some(&Armor(2)));
    assert_eq!(world.get::<Speed>(e), Some(&Speed(3)));
    assert_eq!(
        world.row_moves(),
        0,
        "it's placed once, in its final archetype"
    );
}

#[test]
fn a_spawn_despawned_in_the_same_buffer_never_exists() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let mut buffer = CommandBuffer::new();
    let pending = buffer.spawn(Counted(drops.clone()));
    buffer.despawn(pending);
    let applied = world.apply(&mut buffer);
    assert_eq!(applied.entity(pending), None);
    assert_eq!(world.len(), 0);
    assert_eq!(count(&drops), 1);
    assert_eq!(world.archetype_count(), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "another buffer")]
fn a_pending_from_another_buffer_panics() {
    let mut world = World::new();
    let mut one = CommandBuffer::new();
    let mut other = CommandBuffer::new();
    let pending = one.spawn(Health(1));
    other.insert(pending, Armor(2));
    world.apply(&mut other);
}

#[test]
fn many_changes_to_one_entity_make_one_move() {
    let mut world = World::new();
    let e = world.spawn((Health(1), Frozen));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(2));
    buffer.remove::<Frozen>(e);
    buffer.insert(e, Speed(3));
    buffer.remove::<Armor>(e);
    buffer.insert(e, Armor(4));
    world.apply(&mut buffer);

    assert_eq!(world.row_moves(), 1);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
    assert_eq!(world.get::<Armor>(e), Some(&Armor(4)));
    assert_eq!(world.get::<Speed>(e), Some(&Speed(3)));
    assert_eq!(world.get::<Frozen>(e), None);
}

#[test]
fn changes_that_cancel_out_make_no_move() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let at = world.location(e);
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(2));
    buffer.remove::<Armor>(e);
    world.apply(&mut buffer);
    assert_eq!(world.row_moves(), 0);
    assert_eq!(world.location(e), at);
    assert_eq!(world.get::<Armor>(e), None);
}

#[test]
fn replacing_what_an_entity_has_makes_no_move() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Counted(drops.clone()));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Counted(drops.clone()));
    world.apply(&mut buffer);
    assert_eq!(world.row_moves(), 0);
    assert_eq!(count(&drops), 1);
}

#[test]
fn a_value_overwritten_in_the_buffer_is_dropped_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Counted(drops.clone()));
    buffer.insert(e, Counted(drops.clone()));
    world.apply(&mut buffer);
    assert_eq!(count(&drops), 1);
    drop(world);
    assert_eq!(count(&drops), 2);
}

#[test]
fn a_removed_value_is_dropped_once_by_the_move() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn((Counted(drops.clone()), Health(1)));
    let mut buffer = CommandBuffer::new();
    buffer.remove::<Counted>(e);
    buffer.insert(e, Armor(1));
    world.apply(&mut buffer);
    assert_eq!(world.row_moves(), 1);
    assert_eq!(count(&drops), 1);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn removing_what_an_entity_lacks_does_nothing() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.register::<Armor>().unwrap();
    let mut buffer = CommandBuffer::new();
    buffer.remove::<Armor>(e);
    buffer.remove::<Speed>(e);
    world.apply(&mut buffer);
    assert_eq!(world.row_moves(), 0);
}

#[test]
fn a_despawn_wins_over_everything_around_it() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Counted(drops.clone()));
    let keep = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(1));
    buffer.despawn(e);
    buffer.insert(e, Counted(drops.clone()));
    world.apply(&mut buffer);
    assert!(!world.contains(e));
    assert_eq!(world.row_moves(), 0);
    assert_eq!(count(&drops), 2);
    assert_eq!(world.get::<Health>(keep), Some(&Health(1)));
}

#[test]
fn commands_on_a_handle_that_went_stale_do_nothing() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Counted(drops.clone()));
    buffer.remove::<Health>(e);
    world.despawn(e);
    world.apply(&mut buffer);
    assert_eq!(world.len(), 0);
    assert_eq!(count(&drops), 1);
}

#[test]
fn a_stale_handle_and_the_live_one_in_its_slot_stay_separate() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let stale = world.spawn(Health(1));
    world.despawn(stale);
    let live = world.spawn(Health(2));
    assert_eq!(stale.index(), live.index());

    let mut buffer = CommandBuffer::new();
    buffer.insert(live, Armor(1));
    buffer.insert(stale, Counted(drops.clone()));
    buffer.insert(live, Speed(2));
    buffer.insert(stale, Armor(9));
    buffer.despawn(stale);
    world.apply(&mut buffer);

    assert!(world.contains(live));
    assert_eq!(world.get::<Armor>(live), Some(&Armor(1)));
    assert_eq!(world.get::<Speed>(live), Some(&Speed(2)));
    assert_eq!(world.get::<Counted>(live).map(|_| ()), None);
    assert_eq!(count(&drops), 1);
}

#[test]
fn a_buffer_can_be_applied_many_times() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    for i in 0..5 {
        buffer.insert(e, Armor(i));
        world.apply(&mut buffer);
        assert_eq!(world.get::<Armor>(e), Some(&Armor(i)));
        buffer.remove::<Armor>(e);
        world.apply(&mut buffer);
        assert_eq!(world.get::<Armor>(e), None);
    }
    assert_eq!(world.row_moves(), 10);
}

#[test]
fn one_buffer_can_go_to_two_worlds() {
    // Component ids are per world, so nothing about a buffer may carry a world's ids across.
    let mut first = World::new();
    first.register::<Speed>().unwrap();
    let a = first.spawn(Health(1));
    let mut second = World::new();
    let b = second.spawn(Armor(1));

    let mut buffer = CommandBuffer::new();
    buffer.insert(a, Armor(5));
    first.apply(&mut buffer);
    buffer.insert(b, Armor(6));
    second.apply(&mut buffer);
    assert_eq!(first.get::<Armor>(a), Some(&Armor(5)));
    assert_eq!(second.get::<Armor>(b), Some(&Armor(6)));
}

#[test]
fn commands_reach_every_storage_kind() {
    let mut world = World::new();
    let existing = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(existing, Burning(2));
    buffer.insert(existing, Shared::new(Team(3)));
    buffer.insert(existing, ConstShared::new(Team(4)));
    buffer.insert(existing, PerChunk::<Bounds>::new());
    buffer.insert(existing, Frozen);
    let pending = buffer.spawn((
        Health(5),
        Burning(6),
        Shared::new(Team(3)),
        ConstShared::new(Team(4)),
        PerChunk::<Bounds>::new(),
        Frozen,
    ));
    let applied = world.apply(&mut buffer);
    let spawned = applied.entity(pending).unwrap();

    for e in [existing, spawned] {
        assert_eq!(world.get::<Frozen>(e), Some(&Frozen), "{e:?}");
        assert_eq!(world.shared::<Team>(e), Some(&Team(3)), "{e:?}");
        assert_eq!(world.const_shared::<Team>(e), Some(&Team(4)), "{e:?}");
        assert_eq!(
            world.chunk_component::<Bounds>(e),
            Some(&Bounds(0)),
            "{e:?}"
        );
    }
    assert_eq!(world.get::<Burning>(existing), Some(&Burning(2)));
    assert_eq!(world.get::<Burning>(spawned), Some(&Burning(6)));
    assert_eq!(world.row_moves(), 1);
    // Both share the one archetype and one const value, so one chunk.
    assert_eq!(
        world.location(existing).unwrap().chunk(),
        world.location(spawned).unwrap().chunk()
    );
}

#[test]
fn commands_remove_every_storage_kind() {
    let mut world = World::new();
    let e = world.spawn((
        Health(1),
        Burning(2),
        Shared::new(Team(3)),
        ConstShared::new(Team(4)),
        PerChunk::<Bounds>::new(),
    ));
    let mut buffer = CommandBuffer::new();
    buffer.remove::<Burning>(e);
    buffer.remove_shared::<Team>(e);
    buffer.remove_const_shared::<Team>(e);
    buffer.remove_per_chunk::<Bounds>(e);
    world.apply(&mut buffer);

    assert_eq!(world.row_moves(), 1);
    assert_eq!(world.get::<Burning>(e), None);
    assert_eq!(world.shared::<Team>(e), None);
    assert_eq!(world.const_shared::<Team>(e), None);
    assert_eq!(world.chunk_component::<Bounds>(e), None);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn changing_a_const_value_by_command_moves_within_the_archetype() {
    let mut world = World::new();
    let e = world.spawn((Health(1), ConstShared::new(Team(1))));
    let archetype = world.location(e).unwrap().archetype();
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, ConstShared::new(Team(2)));
    world.apply(&mut buffer);
    assert_eq!(world.row_moves(), 1);
    assert_eq!(world.location(e).unwrap().archetype(), archetype);
    assert_eq!(world.const_shared::<Team>(e), Some(&Team(2)));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn a_bits_on_row_keeps_them_through_a_commanded_move() {
    #[derive(Debug, PartialEq)]
    struct Shield;
    impl Component for Shield {
        const ENABLEABLE: bool = true;
    }

    let mut world = World::new();
    let e = world.spawn(Shield);
    world.set_enabled::<Shield>(e, false);
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(1));
    world.apply(&mut buffer);
    assert_eq!(world.is_enabled::<Shield>(e), Some(false));
}

#[test]
fn several_buffers_apply_in_order_and_coalesce_together() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut first = CommandBuffer::new();
    let mut second = CommandBuffer::new();
    first.insert(e, Armor(1));
    let a = first.spawn(Speed(1));
    second.insert(e, Armor(2));
    second.insert(e, Speed(2));
    let b = second.spawn(Speed(3));

    let applied = world.apply_all(&mut [&mut first, &mut second]);
    assert_eq!(world.row_moves(), 1);
    assert_eq!(world.get::<Armor>(e), Some(&Armor(2)));
    assert_eq!(world.get::<Speed>(e), Some(&Speed(2)));
    assert_eq!(
        world.get::<Speed>(applied.entity(a).unwrap()),
        Some(&Speed(1))
    );
    assert_eq!(
        world.get::<Speed>(applied.entity(b).unwrap()),
        Some(&Speed(3))
    );
    assert!(first.is_empty() && second.is_empty());
}

#[test]
fn a_buffer_can_be_sent_to_another_thread() {
    fn check<T: Send>() {}
    check::<CommandBuffer>();
}

#[test]
fn dropping_an_unapplied_buffer_drops_its_values() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut buffer = CommandBuffer::new();
    buffer.spawn(Counted(drops.clone()));
    drop(buffer);
    assert_eq!(count(&drops), 1);
}

// Native only: on Wasm a panic aborts, so it can't be caught.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_panicking_drop_in_a_commanded_move_leaves_locations_right() {
    use std::sync::atomic::AtomicBool;
    static ARMED: AtomicBool = AtomicBool::new(true);

    #[derive(Debug)]
    struct Bomb(#[allow(dead_code)] u8);
    impl Component for Bomb {}
    impl Drop for Bomb {
        fn drop(&mut self) {
            if ARMED.swap(false, Ordering::Relaxed) {
                panic!("bomb");
            }
        }
    }

    let mut world = World::new();
    let e = world.spawn((Bomb(0), Health(1)));
    let other = world.spawn((Bomb(0), Health(2)));
    let mut buffer = CommandBuffer::new();
    buffer.remove::<Bomb>(e);
    buffer.insert(e, Armor(1));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.apply(&mut buffer);
    }));
    assert!(result.is_err());
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
    assert_eq!(world.get::<Armor>(e), Some(&Armor(1)));
    assert_eq!(world.get::<Bomb>(e).map(|_| ()), None);
    assert_eq!(world.get::<Health>(other), Some(&Health(2)));
    assert_eq!(world.location(other).unwrap().row(), 0);
}

#[test]
fn a_bulk_spawn_fills_chunks_in_order() {
    let mut world = World::new();
    let made = world.spawn_batch((0..2000).map(|i| (Health(i), Armor(i))));
    assert_eq!(made.len(), 2000);
    assert_eq!(world.len(), 2000);
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.get::<Health>(*e), Some(&Health(i as u32)));
        assert_eq!(world.get::<Armor>(*e), Some(&Armor(i as u32)));
    }
    let stats = world.chunk_stats();
    assert!(stats.len() > 1);
    let full = stats.iter().filter(|s| s.len == s.capacity).count();
    assert_eq!(full, stats.len() - 1, "only the last chunk has room");
}

#[test]
fn a_bulk_spawn_of_nothing_makes_nothing() {
    let mut world = World::new();
    let made = world.spawn_batch(std::iter::empty::<Health>());
    assert!(made.is_empty());
    assert_eq!(world.len(), 0);
}

#[test]
fn a_bulk_spawn_can_hold_const_values() {
    let mut world = World::new();
    let made = world.spawn_batch((0..6).map(|i| (Health(i), ConstShared::new(Team(i % 2)))));
    assert_eq!(world.const_shared::<Team>(made[0]), Some(&Team(0)));
    assert_eq!(world.const_shared::<Team>(made[1]), Some(&Team(1)));
    assert_eq!(world.chunk_stats().len(), 2);
}

#[test]
fn churn_counts_adds_and_removes_on_existing_entities() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let spawned_with = world.spawn(Armor(1));
    assert_eq!(world.churn::<Armor>().adds, 0, "spawning isn't churn");

    world.insert(e, Armor(1));
    world.insert(e, Armor(2));
    world.remove::<Armor>(e);
    world.insert(spawned_with, Armor(3));
    let armor = world.churn::<Armor>();
    assert_eq!((armor.adds, armor.removes), (1, 1), "a replace isn't churn");

    world.despawn(e);
    assert_eq!(world.churn::<Armor>().removes, 1, "despawning isn't churn");
    assert_eq!(world.churn::<Speed>().adds, 0, "an unused type has none");
}

#[test]
fn churn_counts_sparse_and_commanded_changes() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.insert(e, Burning(1));
    world.remove::<Burning>(e);
    world.remove::<Burning>(e);
    let burning = world.churn::<Burning>();
    assert_eq!((burning.adds, burning.removes), (1, 1));

    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(1));
    buffer.insert(e, Burning(1));
    world.apply(&mut buffer);
    assert_eq!(world.churn::<Armor>().adds, 1);
    assert_eq!(world.churn::<Burning>().adds, 2);

    let mut buffer = CommandBuffer::new();
    buffer.remove::<Armor>(e);
    buffer.remove::<Burning>(e);
    world.apply(&mut buffer);
    assert_eq!(world.churn::<Armor>().removes, 1);
    assert_eq!(world.churn::<Burning>().removes, 2);
}

#[test]
fn a_cancelled_change_is_not_churn() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    buffer.insert(e, Armor(1));
    buffer.remove::<Armor>(e);
    world.apply(&mut buffer);
    let armor = world.churn::<Armor>();
    assert_eq!((armor.adds, armor.removes), (0, 0));
}
