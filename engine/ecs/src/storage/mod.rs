//! Raw chunk memory: the only module in the crate allowed to hold `unsafe` (`DECISIONS.md`, "ECS
//! crate and `unsafe`"). Everything it exports is safe to call, and checks what it must to stay
//! sound, so the rest of the crate can't misuse it. Miri runs over the crate's tests.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod chunk;
mod fetch;

pub use chunk::{
    CellSpec, Chunk, ChunkLayout, Column, HEADER_BYTES, LayoutError, MAX_COLUMNS, RowWriter,
    tag_value,
};
pub use fetch::{ChunkFetch, ChunkParam};
