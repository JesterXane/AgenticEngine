//! Hot reload in three tiers (`docs/design/ecs.md`, "Hot reload"; `DECISIONS.md`, "ECS Phase 5,
//! hot reload" and "ECS Phase 5 plan"): [`warm`] restarts the process and restores the world (tier 3,
//! which always works); layout changes migrate as that save loads (tier 2); and the game's systems
//! reload from a dylib while the host keeps the world (tier 1). Desktop development only.

#[cfg(not(target_arch = "wasm32"))]
pub mod warm;
