//! Enable bits turn a component on and off without moving data, and chunk components hold one
//! value per chunk (`docs/design/ecs.md`, "Other storage classes"; `DECISIONS.md`, "ECS Phase 0
//! plan", step 4).

use engine_ecs::bundle::PerChunk;
use engine_ecs::component::{ChunkComponent, Component, ComponentId};
use engine_ecs::entity::Entity;
use engine_ecs::storage::{CellSpec, ChunkLayout, LayoutSpec};
use engine_ecs::world::World;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shield(u32);
impl Component for Shield {
    const ENABLEABLE: bool = true;
}

/// An enableable tag, the plan's own example of what enable bits are for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stunned;
impl Component for Stunned {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds {
    min: f64,
    max: f64,
}
impl ChunkComponent for Bounds {}

#[test]
fn a_new_component_starts_enabled() {
    let mut world = World::new();
    let e = world.spawn(Shield(1));
    assert_eq!(world.is_enabled::<Shield>(e), Some(true));
}

#[test]
fn toggling_does_not_move_the_row_or_change_the_value() {
    let mut world = World::new();
    let e = world.spawn((Health(1), Shield(2)));
    let at = world.location(e);

    assert!(world.set_enabled::<Shield>(e, false));
    assert_eq!(world.is_enabled::<Shield>(e), Some(false));
    assert_eq!(world.location(e), at);
    assert_eq!(world.transitions_computed(), 0);
    assert_eq!(world.get::<Shield>(e), Some(&Shield(2)));

    assert!(world.set_enabled::<Shield>(e, true));
    assert_eq!(world.is_enabled::<Shield>(e), Some(true));
    assert_eq!(world.location(e), at);
}

#[test]
fn a_tag_can_be_toggled_though_it_has_no_column() {
    let mut world = World::new();
    let e = world.spawn((Health(1), Stunned));
    assert_eq!(world.column_count(e), Some(1));
    assert!(world.set_enabled::<Stunned>(e, false));
    assert_eq!(world.is_enabled::<Stunned>(e), Some(false));
    assert!(world.set_enabled::<Stunned>(e, true));
    assert_eq!(world.is_enabled::<Stunned>(e), Some(true));
}

#[test]
fn toggling_what_an_entity_lacks_or_a_stale_handle_does_nothing() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.register::<Shield>().unwrap();
    assert!(!world.set_enabled::<Shield>(e, false));
    assert_eq!(world.is_enabled::<Shield>(e), None);

    let gone = world.spawn(Shield(1));
    world.despawn(gone);
    assert!(!world.set_enabled::<Shield>(gone, false));
    assert_eq!(world.is_enabled::<Shield>(gone), None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "ENABLEABLE")]
fn toggling_a_component_not_marked_enableable_panics() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.set_enabled::<Health>(e, false);
}

#[test]
fn each_rows_bit_is_its_own_across_a_word_boundary() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..130).map(|i| world.spawn(Shield(i))).collect();
    for e in made.iter().step_by(3) {
        world.set_enabled::<Shield>(*e, false);
    }
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.is_enabled::<Shield>(*e), Some(i % 3 != 0), "{i}");
    }
}

#[test]
fn a_row_filling_a_gap_brings_its_bit() {
    let mut world = World::new();
    let a = world.spawn(Shield(1));
    let b = world.spawn(Shield(2));
    let c = world.spawn(Shield(3));
    world.set_enabled::<Shield>(c, false);
    world.despawn(a);
    assert_eq!(world.location(c).unwrap().row(), 0);
    assert_eq!(world.is_enabled::<Shield>(c), Some(false));
    assert_eq!(world.is_enabled::<Shield>(b), Some(true));
}

#[test]
fn a_row_reusing_a_slot_past_the_end_starts_enabled() {
    let mut world = World::new();
    let a = world.spawn(Shield(1));
    let b = world.spawn(Shield(2));
    world.set_enabled::<Shield>(b, false);
    world.despawn(b);
    let c = world.spawn(Shield(3));
    assert_eq!(world.location(c).unwrap().row(), 1);
    assert_eq!(world.is_enabled::<Shield>(c), Some(true));
    assert_eq!(world.is_enabled::<Shield>(a), Some(true));
}

#[test]
fn a_move_to_another_archetype_keeps_the_bit() {
    let mut world = World::new();
    let e = world.spawn((Shield(1), Stunned));
    world.set_enabled::<Shield>(e, false);
    world.insert(e, Health(5));
    assert_eq!(world.is_enabled::<Shield>(e), Some(false));
    assert_eq!(world.is_enabled::<Stunned>(e), Some(true));
    world.remove::<Health>(e);
    assert_eq!(world.is_enabled::<Shield>(e), Some(false));
}

#[test]
fn a_component_gained_by_a_move_starts_enabled() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.insert(e, Shield(1));
    assert_eq!(world.is_enabled::<Shield>(e), Some(true));
}

#[test]
fn a_masked_visit_reports_each_rows_bit() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..10).map(|i| world.spawn(Shield(i))).collect();
    world.set_enabled::<Shield>(made[2], false);
    world.set_enabled::<Shield>(made[7], false);

    let mut enabled = Vec::new();
    world.for_each_chunk_masked::<&Shield, Shield>(|entities, shields, mask| {
        assert_eq!(mask.len(), entities.len());
        for row in mask.enabled_rows() {
            enabled.push(shields[row].0);
        }
    });
    assert_eq!(enabled, [0, 1, 3, 4, 5, 6, 8, 9]);
}

#[test]
fn a_masked_visit_works_on_a_tag_and_skips_archetypes_without_it() {
    let mut world = World::new();
    let a = world.spawn((Health(1), Stunned));
    let b = world.spawn((Health(2), Stunned));
    world.spawn(Health(3));
    world.set_enabled::<Stunned>(a, false);

    let mut seen = Vec::new();
    world.for_each_chunk_masked::<&Health, Stunned>(|entities, healths, mask| {
        for row in mask.enabled_rows() {
            seen.push((entities[row], healths[row]));
        }
    });
    assert_eq!(seen, [(b, Health(2))]);
}

#[test]
fn enable_bits_take_room_from_the_chunk() {
    let id = ComponentId::from_index;
    let columns = [(id(0), CellSpec::of::<Health>())];
    let plain = ChunkLayout::new(16_384, &columns).unwrap();
    let masked = ChunkLayout::build(
        16_384,
        &LayoutSpec {
            columns: &columns,
            enableable: &[id(0), id(1)],
            per_chunk: &[],
        },
    )
    .unwrap();
    assert!(masked.capacity() < plain.capacity());
    let words = masked.capacity().div_ceil(64);
    assert!(masked.entities_offset() >= plain.entities_offset() + 2 * 8 * words);
    assert_eq!(masked.enable_count(), 2);
}

#[test]
fn a_chunk_component_starts_as_its_default_and_is_shared_by_the_chunk() {
    let mut world = World::new();
    let a = world.spawn((Health(1), PerChunk::<Bounds>::new()));
    let b = world.spawn((Health(2), PerChunk::<Bounds>::new()));
    assert_eq!(world.chunk_component::<Bounds>(a), Some(&Bounds::default()));

    world.chunk_component_mut::<Bounds>(a).unwrap().max = 9.0;
    assert_eq!(world.chunk_component::<Bounds>(b).unwrap().max, 9.0);
}

#[test]
fn each_chunk_has_its_own_chunk_component() {
    let mut world = World::new();
    let first = world.spawn((Health(0), PerChunk::<Bounds>::new()));
    let capacity = world.chunk_stats()[0].capacity;
    let mut last = first;
    for i in 1..=capacity {
        last = world.spawn((Health(i), PerChunk::<Bounds>::new()));
    }
    assert_ne!(
        world.location(first).unwrap().chunk(),
        world.location(last).unwrap().chunk()
    );
    world.chunk_component_mut::<Bounds>(first).unwrap().max = 1.0;
    assert_eq!(world.chunk_component::<Bounds>(last).unwrap().max, 0.0);
}

#[test]
fn an_entity_without_it_reads_as_none() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.spawn((Health(1), PerChunk::<Bounds>::new()));
    assert_eq!(world.chunk_component::<Bounds>(e), None);
    assert_eq!(world.chunk_component_mut::<Bounds>(e), None);
}

#[test]
fn a_chunk_component_needs_no_column_of_its_own() {
    let mut world = World::new();
    let e = world.spawn((Health(1), PerChunk::<Bounds>::new()));
    assert_eq!(world.column_count(e), Some(1));
}

#[test]
fn the_chunk_component_and_a_same_named_row_component_are_separate() {
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Both(u32);
    impl Component for Both {}
    impl ChunkComponent for Both {}

    let mut world = World::new();
    let e = world.spawn((Both(5), PerChunk::<Both>::new()));
    assert_eq!(world.get::<Both>(e), Some(&Both(5)));
    assert_eq!(world.chunk_component::<Both>(e), Some(&Both(0)));
    world.chunk_component_mut::<Both>(e).unwrap().0 = 7;
    assert_eq!(world.get::<Both>(e), Some(&Both(5)));
}

#[test]
fn a_chunk_component_can_be_tested_before_touching_any_row() {
    let mut world = World::new();
    let a = world.spawn((Health(0), PerChunk::<Bounds>::new()));
    let capacity = world.chunk_stats()[0].capacity;
    let mut b = a;
    for i in 1..=capacity {
        b = world.spawn((Health(i), PerChunk::<Bounds>::new()));
    }
    world.chunk_component_mut::<Bounds>(b).unwrap().max = 100.0;

    let mut visited = Vec::new();
    world.for_each_chunk_component::<Bounds>(|bounds, entities| {
        if bounds.max > 50.0 {
            visited.extend_from_slice(entities);
        }
        bounds.min = -1.0;
    });
    assert_eq!(visited, [b]);
    assert_eq!(world.chunk_component::<Bounds>(a).unwrap().min, -1.0);
}

#[test]
fn a_row_moving_away_leaves_the_chunk_component_behind() {
    let mut world = World::new();
    let a = world.spawn((Health(1), PerChunk::<Bounds>::new()));
    let b = world.spawn((Health(2), PerChunk::<Bounds>::new()));
    world.chunk_component_mut::<Bounds>(a).unwrap().max = 3.0;
    world.insert(a, Shield(1));
    assert_eq!(world.chunk_component::<Bounds>(b).unwrap().max, 3.0);
    // The target archetype's new chunk starts at the default.
    assert_eq!(world.chunk_component::<Bounds>(a).unwrap().max, 0.0);
}

#[test]
fn a_chunk_components_value_is_dropped_once_with_its_chunk() {
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    #[derive(Default)]
    struct Tracked(#[allow(dead_code)] Option<Arc<u8>>);
    impl ChunkComponent for Tracked {}
    impl Drop for Tracked {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::Relaxed);
        }
    }

    let mut world = World::new();
    world.spawn((Health(1), PerChunk::<Tracked>::new()));
    world.spawn((Health(2), PerChunk::<Tracked>::new()));
    assert_eq!(DROPS.load(Ordering::Relaxed), 0);
    drop(world);
    assert_eq!(DROPS.load(Ordering::Relaxed), 1);
}

#[test]
fn an_over_aligned_chunk_component_is_stored_aligned() {
    #[repr(align(256))]
    #[derive(Default)]
    struct Wide(u8);
    impl ChunkComponent for Wide {}

    let mut world = World::new();
    let e = world.spawn((Health(1), PerChunk::<Wide>::new()));
    let value = world.chunk_component::<Wide>(e).unwrap();
    assert_eq!(value.0, 0);
    assert_eq!(std::ptr::from_ref(value) as usize % 256, 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "zero-sized")]
fn a_zero_sized_chunk_component_panics() {
    #[derive(Default)]
    struct Nothing;
    impl ChunkComponent for Nothing {}

    let mut world = World::new();
    world.spawn(PerChunk::<Nothing>::new());
}

#[test]
fn a_visit_gets_rows_and_the_chunk_component_together() {
    let mut world = World::new();
    let first = world.spawn((Health(0), PerChunk::<Bounds>::new()));
    let capacity = world.chunk_stats()[0].capacity;
    let mut last = first;
    for i in 1..=capacity {
        last = world.spawn((Health(i), PerChunk::<Bounds>::new()));
    }
    world.spawn(Health(999));
    world.chunk_component_mut::<Bounds>(last).unwrap().max = 50.0;

    let mut touched = 0;
    let mut visits = 0;
    world.for_each_chunk_with::<&mut Health, Bounds>(|_, healths, bounds| {
        visits += 1;
        // The chunk's value says whether its rows need touching at all.
        if bounds.max > 10.0 {
            for health in healths {
                health.0 += 1000;
                touched += 1;
            }
        }
        bounds.min = 1.0;
    });
    assert_eq!(visits, 2, "only chunks with the component");
    assert_eq!(touched, 1);
    assert_eq!(world.get::<Health>(last), Some(&Health(capacity + 1000)));
    assert_eq!(world.get::<Health>(first), Some(&Health(0)));
    assert_eq!(world.chunk_component::<Bounds>(first).unwrap().min, 1.0);
}

#[test]
fn a_visit_for_a_chunk_component_nobody_has_does_nothing() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.for_each_chunk_with::<&Health, Bounds>(|_, _, _| panic!("nothing should match"));
}
