//! ECS Phase 1's showcase, "Same frame twice" (`docs/design/ecs.md`, "Build order"): a crowd whose LOD
//! bands follow a moving camera, with each band ticking at its declared rate, its schedule drawn in
//! parallel lanes, and the same frame reached on one thread and on all of them. [`sim`] is the crowd,
//! headless; [`draw`] turns it into a picture and [`host`] puts it in a window.

pub mod draw;
pub mod host;
pub mod sim;
#[cfg(target_arch = "wasm32")]
mod web;

pub use sim::{
    BAND_NAMES, Crowd, CrowdConfig, DECLARED_HZ, Dot, HALF_FIELD, LOD_HZ, LOD_MARGIN,
    seeded_conflict,
};
