//! What the benchmark's web page calls (`DECISIONS.md`, "ECS Phase 7 step 4"): one mode at one size a
//! page load, so a size that doesn't fit in the browser's memory loses only itself. The page reads the
//! report text back; `LINE name value` lines carry the main comparison's medians for the baseline.

use wasm_bindgen::prelude::*;

/// Gives the engine the browser's workers (threaded build) and clock; returns whether it's threaded.
#[wasm_bindgen]
pub fn prepare() -> bool {
    engine_host::web_threads::install()
}

/// Runs `mode` (`main`, `snapshots`, `budgets` or `scheduling`) at `size` entities, with that size's
/// rounds unless `rounds` is above zero, and returns the report.
#[wasm_bindgen]
pub fn run_suite(mode: &str, size: f64, rounds: f64) -> String {
    let size = size as u64;
    let rounds = if rounds > 0.0 {
        rounds as u32
    } else {
        crate::rounds_for(size)
    };
    let _ = crate::out::take();
    let met = match mode {
        "main" => {
            let scenarios =
                crate::compare::run_size(size, size == crate::SIZES[0], Some(rounds));
            let (met, lines) = crate::compare::table(&scenarios);
            for (name, ns) in lines {
                say!("LINE {name} {ns:.3}");
            }
            met
        }
        "snapshots" => crate::snapshots::run_at(rounds, size as usize),
        "budgets" => crate::budgets::run_size(size, rounds),
        "scheduling" => {
            let mut met = true;
            if size == crate::SIZES[0] {
                met &= crate::scheduling::run_small_systems(rounds);
            }
            met & crate::scheduling::run_size(size, rounds)
        }
        other => {
            say!("unknown mode {other}");
            false
        }
    };
    say!("MET {met}");
    crate::out::take()
}
