//! What the village's web page calls (`examples/ecs-family/web/index.html`).

use crate::host::{FamilyGame, STEPS_RUN};
use crate::{STAGES, Village};
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

/// Starts the village in this page's window. A stop above zero holds it at that step, still drawing.
#[wasm_bindgen]
pub fn start_family(stop: f64) {
    engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    if let Err(error) = engine_host::run(FamilyGame::new().stopping_at(stop)) {
        wasm_bindgen::throw_str(&error);
    }
}

/// How many steps the running village has taken, for a page to wait on.
#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}

/// Runs a fresh village headless to each stage, returning each one's hash, comma-separated.
#[wasm_bindgen]
pub fn run_check() -> String {
    let mut village = Village::new();
    STAGES
        .iter()
        .map(|(_, stop)| {
            while village.step_number() < *stop {
                village.step();
            }
            format!("{:016x}", village.hash())
        })
        .collect::<Vec<_>>()
        .join(",")
}
