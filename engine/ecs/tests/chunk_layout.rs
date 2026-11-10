//! How a chunk's fixed block of memory is divided (`docs/design/ecs.md`, "Archetypes and
//! chunks"; `DECISIONS.md`, "ECS Phase 0 plan", step 2).

use engine_ecs::component::{Component, ComponentId};
use engine_ecs::storage::{
    CellSpec, ChunkLayout, HEADER_BYTES, LayoutError, LayoutSpec, MAX_COLUMNS,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Eight(#[allow(dead_code)] u64);
impl Component for Eight {}

struct Four(#[allow(dead_code)] u32);
impl Component for Four {}

#[repr(align(128))]
struct Wide(#[allow(dead_code)] u8);
impl Component for Wide {}

struct Huge(#[allow(dead_code)] [u8; 20_000]);
impl Component for Huge {}

const CHUNK: u32 = 16_384;

fn id(n: u32) -> ComponentId {
    ComponentId::from_index(n)
}

fn plans_example() -> ChunkLayout {
    ChunkLayout::new(
        CHUNK,
        &[
            (id(0), CellSpec::of::<Eight>()),
            (id(1), CellSpec::of::<Eight>()),
            (id(2), CellSpec::of::<Four>()),
        ],
    )
    .unwrap()
}

#[test]
fn every_row_component_has_two_ticks_and_a_tracked_one_has_two_per_row() {
    let columns = [
        (id(0), CellSpec::of::<Eight>()),
        (id(2), CellSpec::of::<Four>()),
    ];
    // Component 1 is a tag: no column, but ticks all the same.
    let ticked = [id(0), id(1), id(2)];
    let plain = ChunkLayout::build(
        CHUNK,
        &LayoutSpec {
            columns: &columns,
            ticked: &ticked,
            ..LayoutSpec::default()
        },
    )
    .unwrap();
    for component in ticked {
        assert!(plain.tick_of(component).is_some(), "{component:?}");
    }
    assert_eq!(plain.tick_of(id(3)), None);
    // A changed and an added tick for each, after the header.
    assert!(plain.entities_offset() >= HEADER_BYTES + 16 * 3);

    let tracked = ChunkLayout::build(
        CHUNK,
        &LayoutSpec {
            columns: &columns,
            ticked: &ticked,
            tracked: &[id(0)],
            ..LayoutSpec::default()
        },
    )
    .unwrap();
    assert!(tracked.tracked_of(id(0)).is_some());
    assert_eq!(tracked.tracked_of(id(2)), None);
    // Each row pays 16 more bytes, so fewer fit.
    let row = 8 + 8 + 4;
    assert!(tracked.capacity() < plain.capacity());
    assert!(tracked.capacity() * (row + 16) <= CHUNK);
}

#[test]
fn the_plans_example_holds_just_under_its_formula() {
    // The plan's (16,384 - 64) / 28 = 582 leaves out column ticks and alignment padding, so the
    // real capacity is a few rows lower and never above it.
    let capacity = plans_example().capacity();
    assert!(capacity <= 582, "{capacity}");
    assert!(capacity >= 570, "{capacity}");
}

#[test]
fn every_part_fits_inside_the_block_without_overlapping() {
    let layout = plans_example();
    let n = layout.capacity();
    let mut end = layout.entities_offset() + 8 * n;
    for i in 0..layout.column_count() {
        let column = layout.column(i);
        assert!(
            column.offset() >= end,
            "column {i} overlaps what's before it"
        );
        end = column.offset() + column.size() * n;
    }
    assert!(end <= CHUNK, "{end}");
}

#[test]
fn capacity_is_the_largest_that_fits() {
    let layout = plans_example();
    let mut end = layout.entities_offset() + 8 * (layout.capacity() + 1);
    for i in 0..layout.column_count() {
        let column = layout.column(i);
        end = end.next_multiple_of(64) + column.size() * (layout.capacity() + 1);
    }
    assert!(end > CHUNK, "one more row would fit: {end}");
}

#[test]
fn columns_start_on_64_byte_boundaries() {
    let layout = plans_example();
    for i in 0..layout.column_count() {
        assert_eq!(layout.column(i).offset() % 64, 0);
    }
}

#[test]
fn a_column_needing_more_than_64_byte_alignment_gets_it() {
    let layout = ChunkLayout::new(CHUNK, &[(id(0), CellSpec::of::<Wide>())]).unwrap();
    assert_eq!(layout.column(0).offset() % 128, 0);
    assert_eq!(layout.block_align(), 128);
}

#[test]
fn an_archetype_with_no_columns_still_holds_entities() {
    let layout = ChunkLayout::new(CHUNK, &[]).unwrap();
    assert_eq!(layout.capacity(), (CHUNK - layout.entities_offset()) / 8);
}

#[test]
fn a_row_too_big_for_one_chunk_is_an_error() {
    let error = ChunkLayout::new(CHUNK, &[(id(0), CellSpec::of::<Huge>())]).unwrap_err();
    assert!(
        matches!(error, LayoutError::RowTooLarge { .. }),
        "{error:?}"
    );
}

#[test]
fn too_many_columns_is_an_error() {
    let columns: Vec<_> = (0..=MAX_COLUMNS)
        .map(|i| (id(i), CellSpec::of::<Four>()))
        .collect();
    let error = ChunkLayout::new(1 << 18, &columns).unwrap_err();
    assert!(
        matches!(error, LayoutError::TooManyColumns { .. }),
        "{error:?}"
    );
}

#[test]
fn a_larger_chunk_holds_more_rows() {
    let small = plans_example().capacity();
    let large = ChunkLayout::new(
        CHUNK * 4,
        &[
            (id(0), CellSpec::of::<Eight>()),
            (id(1), CellSpec::of::<Eight>()),
            (id(2), CellSpec::of::<Four>()),
        ],
    )
    .unwrap()
    .capacity();
    assert!(large > small * 3);
}
