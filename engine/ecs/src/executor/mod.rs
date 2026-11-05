//! The work-stealing thread pool, on std threads (`DECISIONS.md`, "ECS thread pool" and "ECS executor").
//! One of two modules allowed to hold `unsafe`, with [`crate::storage`] (`tests/unsafe_policy.rs`).
//! Miri runs over its tests at each phase's end, and loom over `tests/loom_executor.rs`.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod deque;
mod pool;
mod sync;

pub use pool::{Pool, TaskCell};
