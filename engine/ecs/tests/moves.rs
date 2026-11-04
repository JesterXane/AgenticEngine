//! Adding and removing components moves a row between archetypes, along edges computed once
//! (`docs/design/ecs.md`, "Archetypes and chunks"; `DECISIONS.md`, "ECS Phase 0 plan", step 3).

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity(f64);
impl Component for Velocity {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Debug)]
struct Counted(Arc<AtomicUsize>);
impl Component for Counted {}
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn counter() -> Arc<AtomicUsize> {
    Arc::new(AtomicUsize::new(0))
}

fn count(counter: &Arc<AtomicUsize>) -> usize {
    counter.load(Ordering::Relaxed)
}

#[test]
fn inserting_a_component_keeps_the_others() {
    let mut world = World::new();
    let e = world.spawn(Position(1.0));
    assert!(world.insert(e, Velocity(2.0)));
    assert_eq!(world.get::<Position>(e), Some(&Position(1.0)));
    assert_eq!(world.get::<Velocity>(e), Some(&Velocity(2.0)));
    assert_eq!(world.len(), 1);
}

#[test]
fn inserting_moves_the_row_to_the_new_archetype() {
    let mut world = World::new();
    let e = world.spawn(Position(1.0));
    let before = world.location(e).unwrap().archetype();
    world.insert(e, Velocity(2.0));
    assert_ne!(world.location(e).unwrap().archetype(), before);
}

#[test]
fn inserting_what_is_already_there_replaces_it_without_moving() {
    let drops = counter();
    let mut world = World::new();
    let e = world.spawn(Counted(drops.clone()));
    let at = world.location(e);

    assert!(world.insert(e, Counted(drops.clone())));
    assert_eq!(count(&drops), 1, "the old value is dropped");
    assert_eq!(world.location(e), at);
    drop(world);
    assert_eq!(count(&drops), 2);
}

#[test]
fn inserting_on_a_stale_handle_does_nothing() {
    let drops = counter();
    let mut world = World::new();
    let e = world.spawn(Position(1.0));
    world.despawn(e);
    assert!(!world.insert(e, Counted(drops.clone())));
    assert_eq!(count(&drops), 1, "the unused value is dropped");
    assert_eq!(world.len(), 0);
}

#[test]
fn removing_a_component_returns_it_and_keeps_the_others() {
    let mut world = World::new();
    let e = world.spawn((Position(1.0), Velocity(2.0)));
    assert_eq!(world.remove::<Velocity>(e), Some(Velocity(2.0)));
    assert_eq!(world.get::<Velocity>(e), None);
    assert_eq!(world.get::<Position>(e), Some(&Position(1.0)));
}

#[test]
fn removing_what_is_not_there_does_nothing() {
    let mut world = World::new();
    let e = world.spawn(Position(1.0));
    let at = world.location(e);
    assert_eq!(world.remove::<Velocity>(e), None);
    assert_eq!(world.remove::<Health>(e), None);
    assert_eq!(world.location(e), at);
}

#[test]
fn removing_from_a_stale_handle_does_nothing() {
    let mut world = World::new();
    let e = world.spawn(Position(1.0));
    world.despawn(e);
    assert_eq!(world.remove::<Position>(e), None);
}

#[test]
fn a_removed_value_is_the_callers_to_drop() {
    let drops = counter();
    let mut world = World::new();
    let e = world.spawn((Counted(drops.clone()), Position(1.0)));
    let value = world.remove::<Counted>(e).unwrap();
    assert_eq!(count(&drops), 0);
    drop(value);
    assert_eq!(count(&drops), 1);
    drop(world);
    assert_eq!(count(&drops), 1);
}

#[test]
fn a_moved_value_is_not_dropped_by_the_move() {
    let drops = counter();
    let mut world = World::new();
    let e = world.spawn(Counted(drops.clone()));
    world.insert(e, Position(1.0));
    world.remove::<Position>(e);
    world.insert(e, Velocity(1.0));
    assert_eq!(count(&drops), 0);
    world.despawn(e);
    assert_eq!(count(&drops), 1);
}

#[test]
fn the_row_a_move_leaves_is_filled_by_the_last_row() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..4).map(|i| world.spawn(Health(i))).collect();
    world.insert(made[0], Position(0.0));

    assert_eq!(world.location(made[3]).unwrap().row(), 0);
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.get::<Health>(*e), Some(&Health(i as u32)), "{i}");
    }
}

#[test]
fn moving_the_only_row_leaves_an_empty_chunk() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.insert(e, Position(0.0));
    let stats = world.chunk_stats();
    assert_eq!(stats[0].len, 0);
    assert_eq!(stats[1].len, 1);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn tags_move_like_any_component() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    assert!(world.insert(e, Frozen));
    assert_eq!(world.get::<Frozen>(e), Some(&Frozen));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
    assert_eq!(world.remove::<Frozen>(e), Some(Frozen));
    assert_eq!(world.get::<Frozen>(e), None);
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn a_tag_inserted_twice_stays_one_tag() {
    let mut world = World::new();
    let e = world.spawn(Frozen);
    let at = world.location(e);
    assert!(world.insert(e, Frozen));
    assert_eq!(world.location(e), at);
}

#[test]
fn an_entity_can_lose_every_component_and_gain_them_back() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.remove::<Health>(e);
    assert_eq!(world.column_count(e), Some(0));
    world.insert(e, Health(2));
    assert_eq!(world.get::<Health>(e), Some(&Health(2)));
}

#[test]
fn each_transition_is_computed_once() {
    let mut world = World::new();
    let e = world.spawn(Position(0.0));
    assert_eq!(world.transitions_computed(), 0);

    world.insert(e, Velocity(0.0));
    assert_eq!(world.transitions_computed(), 1);
    // Removing walks the same edge backward, so it needs no computing.
    world.remove::<Velocity>(e);
    assert_eq!(world.transitions_computed(), 1);

    for _ in 0..100 {
        world.insert(e, Velocity(0.0));
        world.remove::<Velocity>(e);
    }
    assert_eq!(world.transitions_computed(), 1);
    assert_eq!(world.archetype_count(), 2);
}

#[test]
fn reaching_one_archetype_by_two_routes_makes_only_one() {
    let mut world = World::new();
    let a = world.spawn(Position(0.0));
    world.insert(a, Velocity(0.0));
    world.insert(a, Health(0));
    let b = world.spawn(Position(0.0));
    world.insert(b, Health(0));
    world.insert(b, Velocity(0.0));
    assert_eq!(
        world.location(a).unwrap().archetype(),
        world.location(b).unwrap().archetype()
    );
}

#[test]
fn a_move_fills_new_chunks_as_needed() {
    let mut world = World::new();
    let first = world.spawn(Health(0));
    let capacity = world.chunk_stats()[0].capacity;
    let mut made = vec![first];
    for i in 1..capacity {
        made.push(world.spawn(Health(i)));
    }
    for e in &made {
        world.insert(*e, Position(1.0));
    }
    let target = world.location(made[0]).unwrap().archetype();
    let chunks: Vec<_> = world
        .chunk_stats()
        .into_iter()
        .filter(|s| s.archetype == target)
        .collect();
    assert!(chunks.len() >= 2, "{chunks:?}");
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.get::<Health>(*e), Some(&Health(i as u32)), "{i}");
        assert_eq!(world.get::<Position>(*e), Some(&Position(1.0)), "{i}");
    }
}

#[test]
fn a_full_chunk_takes_rows_again_once_a_move_makes_room() {
    let mut world = World::new();
    let first = world.spawn(Health(0));
    let capacity = world.chunk_stats()[0].capacity;
    for i in 1..capacity {
        world.spawn(Health(i));
    }
    world.insert(first, Position(0.0));
    let again = world.spawn(Health(99));
    assert_eq!(world.location(again).unwrap().chunk(), 0);
}

// Native only: on Wasm a panic aborts, so it can't be caught.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_drop_that_panics_while_replacing_a_value_leaves_the_world_usable() {
    #[derive(Debug)]
    struct Bomb(bool);
    impl Component for Bomb {}
    impl Drop for Bomb {
        fn drop(&mut self) {
            if self.0 {
                self.0 = false;
                if !std::thread::panicking() {
                    panic!("bomb");
                }
            }
        }
    }

    let mut world = World::new();
    let other = world.spawn((Health(1), Position(1.0)));
    let e = world.spawn(Health(2));
    let last = world.spawn(Health(3));
    world.insert(e, Bomb(true));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.insert(e, Bomb(false));
    }));
    assert!(result.is_err());
    assert_eq!(world.get::<Health>(e), Some(&Health(2)));
    assert_eq!(world.get::<Health>(last), Some(&Health(3)));
    assert_eq!(world.get::<Health>(other), Some(&Health(1)));
    world.remove::<Bomb>(e);
    assert!(world.despawn(e));
}

#[test]
fn a_removal_that_drops_the_value_leaves_locations_right_first() {
    // The value is returned, so the caller's drop runs after every location is settled.
    let drops = counter();
    let mut world = World::new();
    let a = world.spawn((Counted(drops.clone()), Health(1)));
    let b = world.spawn((Counted(drops.clone()), Health(2)));
    drop(world.remove::<Counted>(a));
    assert_eq!(count(&drops), 1);
    assert_eq!(world.get::<Health>(a), Some(&Health(1)));
    assert_eq!(world.get::<Health>(b), Some(&Health(2)));
    assert_eq!(world.location(b).unwrap().row(), 0);
}
