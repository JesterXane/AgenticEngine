//! ECS Phase 4's showcase, Agent at the wheel (`docs/design/ecs.md`, "Build order"; `DECISIONS.md`,
//! "ECS Phase 4 gate, task suite and showcase, steps 10 and 11"): Phase 3's market plays while an agent,
//! through the agent API, finds entities by query, previews an edit, commits it once the person
//! approves, undoes it, watches the purses, and pauses and steps play. [`sim`] is the scene, headless;
//! [`draw`] turns it into a picture and [`host`] puts it in a window, with an MCP server a real agent
//! can connect to.

pub mod draw;
pub mod host;
pub mod sim;
#[cfg(target_arch = "wasm32")]
mod web;

pub use sim::{AgentScene, END_TICK, STAGES};
