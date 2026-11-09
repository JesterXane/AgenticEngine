//! Raw chunk memory: the only module in the crate allowed to hold `unsafe` (`DECISIONS.md`, "ECS
//! crate and `unsafe`"). Everything it exports is safe to call, and checks what it must to stay
//! sound, so the rest of the crate can't misuse it. Miri runs over the crate's tests.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod cell;
mod chunk;
mod fetch;
mod lists;
mod pairs;

pub use cell::SyncCell;
pub use chunk::{
    CellSpec, Chunk, ChunkLayout, Column, Doomed, HEADER_BYTES, LayoutError, LayoutSpec,
    MAX_COLUMNS, RowWriter, Ticks,
};
pub(crate) use chunk::{tag_value, take_tag};
pub use fetch::{
    Added, CellFetch, CellFetchMut, Changed, ChunkMut, ChunkRef, ChunkRows, Disabled, FetchContext,
    Has, PresenceFetch, QueryData, QueryFilter, ReadOnlyQueryData, RunTicks, Slot, Stores, Terms,
    TickFetch, With, Without,
};
pub(crate) use fetch::{chunk_may_pass, one_row, rows_for_query};
pub use lists::Lists;

/// The structural marks' counter, shared by every chunk, sparse set and relation store, so a mark
/// never repeats (`DECISIONS.md`, "ECS snapshots, step 7").
static VERSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A fresh structural mark: higher than every one handed out before.
#[inline]
pub(crate) fn next_version() -> u64 {
    VERSIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// The highest structural mark handed out so far: anything marked later is above it.
pub(crate) fn current_version() -> u64 {
    VERSIONS.load(std::sync::atomic::Ordering::Relaxed)
}
