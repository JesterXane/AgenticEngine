//! What the scene's web page calls (`examples/ecs-agent/web/index.html`). The web build has no MCP
//! server; the scripted agent drives it.

use crate::host::{AgentGame, STEPS_RUN};
use crate::{AgentScene, STAGES};
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

/// Starts the scene in this page's window. A stop above zero holds it at that tick, still drawing.
#[wasm_bindgen]
pub fn start_agent(stop: f64) {
    engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    if let Err(error) = engine_host::run(AgentGame::new().stopping_at(stop)) {
        wasm_bindgen::throw_str(&error);
    }
}

/// How many ticks the running scene has taken, for a page to wait on.
#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}

/// Runs a fresh scene headless to each stage, returning each one's hash, comma-separated.
#[wasm_bindgen]
pub fn run_check() -> String {
    let mut scene = AgentScene::new();
    STAGES
        .iter()
        .map(|(_, stop)| {
            while scene.tick() < *stop {
                scene.advance();
            }
            format!("{:016x}", scene.hash())
        })
        .collect::<Vec<_>>()
        .join(",")
}
