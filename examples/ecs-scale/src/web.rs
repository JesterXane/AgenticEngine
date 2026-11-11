//! What the showcase's web page calls.

use crate::Scene;
use crate::host::{STEPS_RUN, ScaleGame};
use crate::show::Show;
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

fn scene_of(name: &str) -> Scene {
    match name {
        "churn" => Scene::ParticlesChurn,
        "pooled" => Scene::ParticlesPooled,
        _ => Scene::Village,
    }
}

#[wasm_bindgen]
pub fn start_scale(scene: &str, size: f64, stop: f64) {
    let threaded = engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    let mut show = Show::new(scene_of(scene), size as u64);
    show.build = if threaded {
        "web threaded"
    } else {
        "web single-thread"
    };
    if let Err(error) = engine_host::run(ScaleGame::new(show).stopping_at(stop)) {
        wasm_bindgen::throw_str(&error);
    }
}

#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}
