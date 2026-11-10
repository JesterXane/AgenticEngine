//! What the market's web page calls (`examples/ecs-rewind/web/index.html`).

use crate::host::{RewindGame, STEPS_RUN};
use crate::{Market, STAGES};
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

/// Starts the market in this page's window. A stop above zero holds it at that tick, still drawing.
#[wasm_bindgen]
pub fn start_rewind(stop: f64) {
    engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    if let Err(error) = engine_host::run(RewindGame::new().stopping_at(stop)) {
        wasm_bindgen::throw_str(&error);
    }
}

/// How many ticks the running market has taken, for a page to wait on.
#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}

/// Runs a fresh market headless to each stage, returning each one's hash, comma-separated.
#[wasm_bindgen]
pub fn run_check() -> String {
    let mut market = Market::new();
    STAGES
        .iter()
        .map(|(_, stop)| {
            while market.tick() < *stop {
                market.advance();
            }
            format!("{:016x}", market.hash())
        })
        .collect::<Vec<_>>()
        .join(",")
}
