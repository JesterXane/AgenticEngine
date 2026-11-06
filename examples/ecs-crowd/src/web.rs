//! What the crowd's web page calls (`examples/ecs-crowd/web/index.html`).

use crate::host::{CrowdGame, STEPS_RUN};
use crate::{Crowd, CrowdConfig};
use engine_ecs::world::Threads;
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use wasm_bindgen::prelude::*;

thread_local! {
    /// The check's crowd, kept between `prepare_check` and `run_check` so its workers can start.
    static CHECK: RefCell<Option<Crowd>> = const { RefCell::new(None) };
}

/// Starts the crowd in this page's window. A stop above zero holds it at that step, still drawing.
#[wasm_bindgen]
pub fn start_crowd(stop: f64) {
    engine_host::web_threads::install();
    let stop = (stop > 0.0).then_some(stop as u64);
    let game = CrowdGame::new(CrowdConfig::default()).stopping_at(stop);
    if let Err(error) = engine_host::run(game) {
        wasm_bindgen::throw_str(&error);
    }
}

/// How many steps the running crowd has taken, for a page to wait on.
#[wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}

/// Makes a smaller crowd for the check and starts its threads, returning how many it has.
#[wasm_bindgen]
pub fn prepare_check() -> u32 {
    engine_host::web_threads::install();
    let crowd = Crowd::new(CrowdConfig {
        rows: 20_000,
        threads: Threads::PerCore,
        ..CrowdConfig::default()
    });
    let threads = crowd.world().start_threads();
    CHECK.with(|check| *check.borrow_mut() = Some(crowd));
    threads
}

/// How many of the check's threads have begun, counting this one.
#[wasm_bindgen]
pub fn check_threads_started() -> u32 {
    CHECK.with(|check| {
        check
            .borrow()
            .as_ref()
            .map_or(0, |crowd| crowd.world().threads_started())
    })
}

/// Runs the check, returning the world's hash.
#[wasm_bindgen]
pub fn run_check() -> String {
    CHECK.with(|check| {
        let mut check = check.borrow_mut();
        let crowd = check.as_mut().expect("`prepare_check` comes first");
        for _ in 0..120 {
            crowd.step();
        }
        crowd.hash().to_string()
    })
}
