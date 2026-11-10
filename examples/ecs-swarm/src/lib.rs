//! ECS Phase 0's showcase (`docs/design/ecs.md`, "Build order"): a swarm that spawns, moves and
//! despawns on screen, using each of the ECS's storage classes for what it's for. The simulation is
//! here, headless; [`draw`] turns it into a picture and [`host`] puts it in a window.

pub mod draw;
pub mod host;
pub(crate) mod sim;
pub mod thread_check;
#[cfg(target_arch = "wasm32")]
mod web;

pub use sim::{
    Burst, BurstView, Dot, Flock, HALF_FIELD, Report, STEP, Stage, Stats, Swarm, SwarmConfig,
};
