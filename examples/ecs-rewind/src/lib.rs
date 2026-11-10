//! ECS Phase 3's showcase, Rewind (`docs/design/ecs.md`, "Build order"; `DECISIONS.md`, "ECS Phase 3
//! showcase, Rewind, step 13"): a market of 2,000 walkers from trait templates over 10,000 still goods,
//! scrubbed back 3 seconds through the rewind ring and forward again, two snapshots diffed, play
//! resumed from an earlier one into a different future, and the world saved and loaded, a version-1
//! save migrated, and the lint run. [`sim`] is the market, headless; [`draw`] turns it into a picture
//! and [`host`] puts it in a window.

pub mod draw;
pub mod host;
pub mod sim;
#[cfg(all(target_arch = "wasm32", feature = "page"))]
mod web;

pub use sim::{END_TICK, Market, STAGES};
