//! ECS Phase 5's showcase, Change the game while it runs (`docs/design/ecs.md`, "Build order";
//! `DECISIONS.md`, "ECS Phase 5 showcase, Change the game while it runs"): Phase 3's market with its
//! systems from a library, swapped from v1 to v2 while the walkers walk (tier 1), a warm restart that
//! keeps the scene (tier 3), and a field added to a component as a save loads (tier 2). [`sim`] is the
//! scene, [`draw`] its picture and [`host`] the window, where a rebuild of the systems crate reloads and
//! R relaunches the game.

pub mod draw;
pub mod host;
pub mod sim;
#[cfg(target_arch = "wasm32")]
mod web;

pub use sim::{END_TICK, HotScene, STAGES};
