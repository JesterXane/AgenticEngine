//! What the benchmark's web page calls. The web build times the CPU backend only.

use wasm_bindgen::prelude::*;

/// Runs the benchmarks with `rounds` rounds of each batch size, or the default when `rounds` is
/// zero, and returns the report. Its `LINE name nanoseconds` lines carry the baseline's values.
#[wasm_bindgen]
pub fn run_minds_bench(rounds: f64) -> String {
    // The ECS profiler has no clock on the web until a host gives it one.
    engine_ecs::profile::set_clock(crate::clock::now_ms);
    let mut options = crate::Options {
        gpu: false,
        ..crate::Options::default()
    };
    if rounds > 0.0 {
        options.rounds = rounds as u32;
    }
    crate::run(&options).text
}
