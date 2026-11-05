//! Raw chunk memory: the only module in the crate allowed to hold `unsafe` (`DECISIONS.md`, "ECS
//! crate and `unsafe`"). Everything it exports is safe to call, and checks what it must to stay
//! sound, so the rest of the crate can't misuse it. Miri runs over the crate's tests.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod chunk;
mod fetch;

pub use chunk::{
    CellSpec, Chunk, ChunkLayout, Column, Doomed, HEADER_BYTES, LayoutError, LayoutSpec,
    MAX_COLUMNS, RowWriter,
};
pub(crate) use chunk::{tag_value, take_tag};
pub(crate) use fetch::rows_for_query;
pub use fetch::{
    CellFetch, CellFetchMut, ChunkRows, Disabled, FetchContext, Has, PresenceFetch, QueryData,
    QueryFilter, Slot, Terms, With, Without,
};
