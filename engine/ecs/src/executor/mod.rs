//! The work-stealing thread pool, on std threads (`DECISIONS.md`, "ECS thread pool" and "ECS executor").
//! One of two modules allowed to hold `unsafe`, with [`crate::storage`] (`tests/unsafe_policy.rs`).
//! Miri runs over its tests at each phase's end, and loom over `tests/loom_executor.rs`.

#![allow(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod deque;
mod pool;
mod sync;

#[cfg(not(loom))]
pub use pool::set_thread_starter;
#[cfg(not(loom))]
pub(crate) use pool::thread_starter_count;
pub use pool::{Pool, TaskCell, ThreadStarter, ThreadTask, current_worker, mark_worker_failed};
