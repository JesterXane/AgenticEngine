//! Entity handles, the free list and location records (`DECISIONS.md`, "ECS Phase 0 plan",
//! step 1; `docs/design/ecs.md`, "Entities and storage").

use engine_ecs::entity::{Entities, Entity, Location};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_handle_is_eight_bytes_and_a_location_record_is_eight_bytes() {
    assert_eq!(size_of::<Entity>(), 8);
    assert_eq!(size_of::<Location>(), 8);
}

#[test]
fn handles_round_trip_through_their_bits() {
    let mut entities = Entities::new();
    let first = entities.alloc();
    let second = entities.alloc();
    assert_eq!(Entity::from_bits(first.to_bits()), first);
    assert_eq!(Entity::from_bits(second.to_bits()), second);
    assert_ne!(first.to_bits(), second.to_bits());
}

#[test]
fn indices_count_up_from_zero_until_a_slot_is_freed() {
    let mut entities = Entities::new();
    let made: Vec<u32> = (0..4).map(|_| entities.alloc().index()).collect();
    assert_eq!(made, [0, 1, 2, 3]);
    assert_eq!(entities.len(), 4);
}

#[test]
fn a_freed_handle_reads_as_gone_even_after_its_slot_is_reused() {
    let mut entities = Entities::new();
    let old = entities.alloc();
    assert!(entities.contains(old));

    assert!(entities.free(old));
    assert!(!entities.contains(old));
    assert_eq!(entities.len(), 0);

    let new = entities.alloc();
    assert_eq!(new.index(), old.index());
    assert_ne!(new.generation(), old.generation());
    assert!(entities.contains(new));
    assert!(!entities.contains(old));
}

#[test]
fn freeing_a_stale_handle_does_nothing() {
    let mut entities = Entities::new();
    let old = entities.alloc();
    assert!(entities.free(old));
    assert!(!entities.free(old));
    let new = entities.alloc();
    assert!(!entities.free(old));
    assert!(entities.contains(new));
    assert_eq!(entities.len(), 1);
}

#[test]
fn the_most_recently_freed_slot_is_reused_first() {
    let mut entities = Entities::new();
    let a = entities.alloc();
    let b = entities.alloc();
    let c = entities.alloc();
    entities.free(a);
    entities.free(c);
    entities.free(b);
    assert_eq!(entities.alloc().index(), b.index());
    assert_eq!(entities.alloc().index(), c.index());
    assert_eq!(entities.alloc().index(), a.index());
    assert_eq!(entities.alloc().index(), 3);
}

#[test]
fn a_location_keeps_its_three_parts() {
    let at = Location::new(7, 1234, 581);
    assert_eq!(at.archetype(), 7);
    assert_eq!(at.chunk(), 1234);
    assert_eq!(at.row(), 581);

    let max = Location::new(
        Location::MAX_ARCHETYPE,
        Location::MAX_CHUNK,
        Location::MAX_ROW,
    );
    assert_eq!(max.archetype(), Location::MAX_ARCHETYPE);
    assert_eq!(max.chunk(), Location::MAX_CHUNK);
    assert_eq!(max.row(), Location::MAX_ROW);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "archetype")]
fn a_location_past_its_archetype_range_panics() {
    let _ = Location::new(Location::MAX_ARCHETYPE + 1, 0, 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "chunk")]
fn a_location_past_its_chunk_range_panics() {
    let _ = Location::new(0, Location::MAX_CHUNK + 1, 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "row")]
fn a_location_past_its_row_range_panics() {
    let _ = Location::new(0, 0, Location::MAX_ROW + 1);
}

#[test]
fn location_records_follow_the_handle_and_go_with_it() {
    let mut entities = Entities::new();
    let e = entities.alloc();
    assert_eq!(entities.location(e), Some(Location::UNPLACED));

    let at = Location::new(1, 2, 3);
    entities.set_location(e, at);
    assert_eq!(entities.location(e), Some(at));

    entities.free(e);
    assert_eq!(entities.location(e), None);

    let reused = entities.alloc();
    assert_eq!(entities.location(reused), Some(Location::UNPLACED));
    assert_eq!(entities.location(e), None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "stale")]
fn setting_a_stale_handles_location_panics() {
    let mut entities = Entities::new();
    let e = entities.alloc();
    entities.free(e);
    entities.set_location(e, Location::new(0, 0, 0));
}

#[test]
fn a_slot_whose_generation_runs_out_is_retired_rather_than_wrapped() {
    let mut entities = Entities::new();
    let e = entities.alloc();
    entities.set_generation_for_test(e.index(), u32::MAX - 1);
    let last = Entity::from_bits(u64::from(e.index()) | (u64::from(u32::MAX - 1) << 32));
    assert!(entities.contains(last));

    assert!(entities.free(last));
    assert!(!entities.contains(last));
    let after = Entity::from_bits(u64::from(e.index()) | (u64::from(u32::MAX) << 32));
    assert!(!entities.contains(after));
    // The retired slot never comes back, so a new handle can't equal an old one.
    assert_eq!(entities.alloc().index(), e.index() + 1);
    assert_eq!(entities.alloc().index(), e.index() + 2);
}

#[test]
fn a_handle_from_a_slot_never_allocated_reads_as_gone() {
    let entities = Entities::new();
    assert!(!entities.contains(Entity::from_bits(99)));
    assert_eq!(entities.location(Entity::from_bits(99)), None);
}

#[test]
fn handles_sort_by_index_then_generation() {
    let a = Entity::from_bits(5);
    let b = Entity::from_bits(5 | (1 << 32));
    let c = Entity::from_bits(6);
    let mut sorted = [c, b, a];
    sorted.sort();
    assert_eq!(sorted, [a, b, c]);
}
