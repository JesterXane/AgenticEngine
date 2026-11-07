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
