//! The engine's archetype ECS (`docs/design/ecs.md`; `docs/spec/ecs.md`).
//!
//! No window or GPU code lives here, so all of it runs headless. `unsafe` is denied across the
//! crate and allowed only in the modules named in `tests/unsafe_policy.rs` (`DECISIONS.md`, "ECS
//! crate and `unsafe`").

#![deny(unsafe_code)]

// The derives name `::engine_ecs`, which this lets the crate use on itself.
extern crate self as engine_ecs;

/// `#[derive(Component, Reflect)]` (`DECISIONS.md`, "ECS derive, step 2").
pub use engine_ecs_derive::{Component, Reflect};

pub mod archetype;
pub mod binary;
pub mod bundle;
pub mod commands;
pub mod component;
pub mod dsl;
pub mod edit;
pub mod entity;
pub mod error;
pub mod executor;
pub mod fast_hash;
pub mod gpu_node;
mod hash;
pub mod hook;
pub mod inspect;
pub mod json;
pub mod lint;
pub mod lod;
pub mod message;
pub mod observer;
pub mod profile;
pub mod query;
pub mod reflect;
pub mod relation;
mod resource;
#[cfg(feature = "rewind")]
pub mod rewind;
pub mod save;
pub mod schedule;
pub mod shared;
pub mod signal;
pub mod snapshot;
mod snapshot_diff;
pub mod sparse;
pub mod storage;
pub mod template;
pub mod world;
