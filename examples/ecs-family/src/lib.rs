//! ECS Phase 2's showcase, Family tree (`docs/design/ecs.md`, "Build order"; `DECISIONS.md`, "ECS Phase 2
//! showcase, Family tree"): four lineages and a social web in a village, each cleanup policy shown as
//! people are despawned, a reactive query ringing arrivals at the square, a dawn bell waking each
//! family in turn, and prefabs, hooks, messages, removals, change filters, `Up`, cascade and a query
//! variable, each counted where it shows. [`sim`] is the village, headless; [`draw`] turns it into a
//! picture and [`host`] puts it in a window.

pub mod draw;
pub mod host;
pub mod sim;
#[cfg(target_arch = "wasm32")]
mod web;

pub use sim::{
    BELL_FAMILIES, BELL_SECONDS, DESPAWN_STEP, DUSK_STEP, END_STEP, FAMILIES, REFUSE_STEP, STAGES,
    SURNAMES, Tally, Village, Villager, bell_step,
};
