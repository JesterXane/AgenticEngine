//! What the scene's web page calls. Tier 1 is desktop-only, so the market's own systems run here.

use crate::host::{HotGame, STEPS_RUN};
use crate::{HotScene, STAGES};
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn start_hotreload(stop: f64) {
    engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    if let Err(error) = engine_host::run(HotGame::new(HotScene::new(None)).stopping_at(stop)) {
        wasm_bindgen::throw_str(&error);
    }
}

#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}

#[wasm_bindgen]
pub fn run_check() -> String {
    let mut scene = HotScene::new(None);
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
