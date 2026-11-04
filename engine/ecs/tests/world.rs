//! Spawning, reading and despawning in chunks (`docs/design/ecs.md`, "Entities and storage";
//! `DECISIONS.md`, "ECS Phase 0 plan", step 2).

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::error::EcsError;
use engine_ecs::world::{World, WorldConfig};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64, f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity(f64, f64);
impl Component for Velocity {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

/// Counts its own drops, to catch a value dropped twice or never.
#[derive(Debug)]
struct Counted(Arc<AtomicUsize>);
impl Component for Counted {}
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn a_world_can_cross_threads() {
    fn check<T: Send + Sync>() {}
    check::<World>();
}

#[test]
fn a_spawned_entitys_components_read_back() {
    let mut world = World::new();
    let e = world.spawn((Position(1.0, 2.0), Velocity(3.0, 4.0)));
    assert!(world.contains(e));
    assert_eq!(world.len(), 1);
    assert_eq!(world.get::<Position>(e), Some(&Position(1.0, 2.0)));
    assert_eq!(world.get::<Velocity>(e), Some(&Velocity(3.0, 4.0)));
    assert_eq!(world.get::<Health>(e), None);
}

#[test]
fn a_single_component_is_a_bundle() {
    let mut world = World::new();
    let e = world.spawn(Health(9));
    assert_eq!(world.get::<Health>(e), Some(&Health(9)));
}

#[test]
fn an_entity_may_have_no_components() {
    let mut world = World::new();
    let e = world.spawn(());
    assert!(world.contains(e));
    assert_eq!(world.get::<Health>(e), None);
    assert!(world.despawn(e));
}

#[test]
fn a_component_changes_through_get_mut() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.get_mut::<Health>(e).unwrap().0 = 7;
    assert_eq!(world.get::<Health>(e), Some(&Health(7)));
    assert_eq!(world.get_mut::<Position>(e), None);
}

#[test]
fn the_order_a_bundle_names_components_in_does_not_change_its_archetype() {
    let mut world = World::new();
    let a = world.spawn((Position(1.0, 1.0), Health(1)));
    let b = world.spawn((Health(2), Position(2.0, 2.0)));
    assert_eq!(world.chunk_stats().len(), 1);
    assert_eq!(world.get::<Health>(a), Some(&Health(1)));
    assert_eq!(world.get::<Position>(b), Some(&Position(2.0, 2.0)));
}

#[test]
fn different_component_sets_get_different_archetypes() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.spawn(Position(0.0, 0.0));
    assert_eq!(world.chunk_stats().len(), 2);
}

#[test]
fn a_despawned_handle_reads_as_gone_even_after_its_slot_is_reused() {
    let mut world = World::new();
    let old = world.spawn(Health(1));
    assert!(world.despawn(old));
    assert!(!world.despawn(old));
    assert!(!world.contains(old));
    assert_eq!(world.get::<Health>(old), None);
    assert_eq!(world.len(), 0);

    let new = world.spawn(Health(2));
    assert_eq!(new.index(), old.index());
    assert_eq!(world.get::<Health>(old), None);
    assert_eq!(world.get::<Health>(new), Some(&Health(2)));
}

#[test]
fn despawning_fills_the_gap_with_the_last_row() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..5).map(|i| world.spawn(Health(i))).collect();
    world.despawn(made[1]);

    for (i, e) in made.iter().enumerate() {
        if i != 1 {
            assert_eq!(world.get::<Health>(*e), Some(&Health(i as u32)), "{i}");
        }
    }
    // The last entity took the freed row.
    assert_eq!(world.location(made[4]).unwrap().row(), 1);
    assert_eq!(world.chunk_stats()[0].len, 4);
}

#[test]
fn despawning_the_last_row_moves_nothing() {
    let mut world = World::new();
    let a = world.spawn(Health(1));
    let b = world.spawn(Health(2));
    world.despawn(b);
    assert_eq!(world.get::<Health>(a), Some(&Health(1)));
    assert_eq!(world.location(a).unwrap().row(), 0);
}

#[test]
fn entities_roll_over_to_a_new_chunk_when_one_fills() {
    let mut world = World::new();
    let first = world.spawn(Health(0));
    let capacity = world.chunk_stats()[0].capacity;
    let made: Vec<Entity> = (1..=capacity).map(|i| world.spawn(Health(i))).collect();

    let stats = world.chunk_stats();
    assert_eq!(stats.len(), 2);
    assert_eq!(stats[0].len, capacity);
    assert_eq!(stats[1].len, 1);
    assert_eq!(world.location(first).unwrap().chunk(), 0);
    assert_eq!(world.location(*made.last().unwrap()).unwrap().chunk(), 1);
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.get::<Health>(*e), Some(&Health(i as u32 + 1)));
    }
}

#[test]
fn a_gap_in_a_full_chunk_is_used_once_the_newest_chunk_fills() {
    let mut world = World::new();
    let first = world.spawn(Health(0));
    let capacity = world.chunk_stats()[0].capacity;
    for i in 1..capacity {
        world.spawn(Health(i));
    }
    assert_eq!(world.chunk_stats().len(), 1);
    world.despawn(first);
    world.spawn(Health(100));
    assert_eq!(world.chunk_stats().len(), 1);
    assert_eq!(world.chunk_stats()[0].len, capacity);
}

#[test]
fn despawn_drops_a_value_exactly_once() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let a = world.spawn(Counted(drops.clone()));
    let b = world.spawn(Counted(drops.clone()));
    let c = world.spawn(Counted(drops.clone()));

    world.despawn(a);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    world.despawn(c);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
    assert!(world.contains(b));
    world.despawn(b);
    assert_eq!(drops.load(Ordering::Relaxed), 3);
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 3);
}

#[test]
fn dropping_a_world_drops_what_is_left() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    for _ in 0..1000 {
        world.spawn((Counted(drops.clone()), Health(1)));
    }
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(world);
    assert_eq!(drops.load(Ordering::Relaxed), 1000);
}

#[test]
fn a_tag_is_in_the_signature_without_a_column() {
    let mut world = World::new();
    let tagged = world.spawn((Health(1), Frozen));
    let plain = world.spawn(Health(2));
    assert_eq!(world.get::<Frozen>(tagged), Some(&Frozen));
    assert_eq!(world.get::<Frozen>(plain), None);
    let stats = world.chunk_stats();
    assert_eq!(stats.len(), 2);
    assert_eq!(world.column_count(tagged), Some(1));
    assert_eq!(world.get::<Health>(tagged), Some(&Health(1)));
}

#[test]
fn every_chunk_is_visited_with_its_columns() {
    let mut world = World::new();
    let a = world.spawn((Position(1.0, 0.0), Velocity(1.0, 0.0)));
    let b = world.spawn((Position(2.0, 0.0), Velocity(2.0, 0.0), Health(1)));
    let c = world.spawn(Position(3.0, 0.0));

    let mut seen = Vec::new();
    world.for_each_chunk::<(&mut Position, &Velocity)>(|entities, (positions, velocities)| {
        for ((position, velocity), entity) in positions.iter_mut().zip(velocities).zip(entities) {
            position.0 += velocity.0 * 10.0;
            seen.push(*entity);
        }
    });

    seen.sort();
    assert_eq!(seen, [a, b]);
    assert_eq!(world.get::<Position>(a), Some(&Position(11.0, 0.0)));
    assert_eq!(world.get::<Position>(b), Some(&Position(22.0, 0.0)));
    assert_eq!(world.get::<Position>(c), Some(&Position(3.0, 0.0)));
}

#[test]
fn a_visit_spans_chunks_in_creation_order_and_skips_empty_ones() {
    let mut world = World::new();
    let first = world.spawn(Health(0));
    let capacity = world.chunk_stats()[0].capacity;
    for i in 1..=capacity {
        world.spawn(Health(i));
    }
    let mut lens = Vec::new();
    world.for_each_chunk::<&Health>(|entities, healths| {
        assert_eq!(entities.len(), healths.len());
        lens.push(healths.len() as u32);
    });
    assert_eq!(lens, [capacity, 1]);
    assert_eq!(world.get::<Health>(first), Some(&Health(0)));
}

#[test]
fn a_visit_for_a_component_no_entity_has_does_nothing() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.for_each_chunk::<&Position>(|_, _| panic!("nothing should match"));
}

#[test]
fn column_memory_is_aligned_to_64_bytes() {
    let mut world = World::new();
    world.spawn((Position(0.0, 0.0), Health(1)));
    world.for_each_chunk::<(&Position, &Health)>(|_, (positions, healths)| {
        assert_eq!(positions.as_ptr() as usize % 64, 0);
        assert_eq!(healths.as_ptr() as usize % 64, 0);
    });
}

#[test]
fn an_over_aligned_component_is_stored_aligned() {
    #[repr(align(128))]
    #[derive(Debug, PartialEq)]
    struct Wide(u8);
    impl Component for Wide {}

    let mut world = World::new();
    let made: Vec<Entity> = (0..10).map(|i| world.spawn(Wide(i))).collect();
    for (i, e) in made.iter().enumerate() {
        let value = world.get::<Wide>(*e).unwrap();
        assert_eq!(value.0, i as u8);
        assert_eq!(std::ptr::from_ref(value) as usize % 128, 0);
    }
}

#[test]
fn the_chunk_size_can_be_chosen() {
    let mut small = World::with_config(WorldConfig { chunk_bytes: 4096 }).unwrap();
    small.spawn(Health(1));
    let mut large = World::with_config(WorldConfig {
        chunk_bytes: 65_536,
    })
    .unwrap();
    large.spawn(Health(1));
    assert!(large.chunk_stats()[0].capacity > small.chunk_stats()[0].capacity * 10);
    assert_eq!(WorldConfig::default().chunk_bytes, 16_384);
}

#[test]
fn a_bad_chunk_size_is_an_error() {
    for chunk_bytes in [0, 100, 2048, 5000, 1 << 19] {
        let result = World::with_config(WorldConfig { chunk_bytes });
        assert!(
            matches!(result, Err(EcsError::BadChunkSize { .. })),
            "{chunk_bytes}"
        );
    }
}

#[test]
fn a_component_too_big_for_a_chunk_is_an_error_when_registered() {
    struct Huge(#[allow(dead_code)] [u8; 20_000]);
    impl Component for Huge {}

    let mut world = World::new();
    let error = world.register::<Huge>().unwrap_err();
    assert!(
        matches!(error, EcsError::ComponentTooLarge { .. }),
        "{error}"
    );
    assert!(error.to_string().contains("Huge"), "{error}");
}

#[test]
fn a_component_over_1_kb_gets_a_lint() {
    struct Big(#[allow(dead_code)] [u8; 1025]);
    impl Component for Big {}
    struct AtTheLine(#[allow(dead_code)] [u8; 1024]);
    impl Component for AtTheLine {}

    let mut world = World::new();
    world.register::<AtTheLine>().unwrap();
    assert!(world.lints().is_empty());
    world.register::<Big>().unwrap();
    assert_eq!(world.lints().len(), 1);
    assert!(world.lints()[0].contains("Big"), "{}", world.lints()[0]);
    // Registering again doesn't repeat it.
    world.register::<Big>().unwrap();
    assert_eq!(world.lints().len(), 1);
}

#[test]
fn a_zero_sized_component_that_needs_dropping_is_an_error() {
    struct Loud;
    impl Component for Loud {}
    impl Drop for Loud {
        fn drop(&mut self) {}
    }

    let mut world = World::new();
    let error = world.register::<Loud>().unwrap_err();
    assert!(matches!(error, EcsError::ZeroSizedDrop { .. }), "{error}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "twice")]
fn a_bundle_naming_a_component_twice_panics() {
    let mut world = World::new();
    world.spawn((Health(1), Health(2)));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "twice")]
fn a_visit_naming_a_component_twice_panics() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.for_each_chunk::<(&mut Health, &Health)>(|_, _| {});
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "does not fit")]
fn components_that_fit_alone_but_not_together_panic_at_spawn() {
    struct Half(#[allow(dead_code)] [u8; 9000]);
    impl Component for Half {}
    struct OtherHalf(#[allow(dead_code)] [u8; 9000]);
    impl Component for OtherHalf {}

    let mut world = World::new();
    world.spawn((Half([0; 9000]), OtherHalf([0; 9000])));
}
