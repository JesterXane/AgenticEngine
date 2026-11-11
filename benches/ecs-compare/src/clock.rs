//! A clock for timing that works natively and in a browser, where `std::time::Instant::now` panics on
//! `wasm32-unknown-unknown`. On the web it reads `performance.now()`, which browsers may coarsen
//! (Chrome to 5 us on a cross-origin isolated page and 100 us otherwise, per its "Aligning timers"
//! notes: not confirmed for the pinned Chrome); samples are long enough that this is small.

use std::time::Duration;

/// A moment, in nanoseconds since a fixed origin.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Instant(f64);

impl Instant {
    pub fn now() -> Instant {
        Instant(now_ns())
    }

    /// The time since this moment.
    pub fn elapsed(&self) -> Duration {
        Duration::from_nanos((now_ns() - self.0).max(0.0) as u64)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ns() -> f64 {
    use std::sync::OnceLock;
    static ORIGIN: OnceLock<std::time::Instant> = OnceLock::new();
    ORIGIN
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as f64
}

#[cfg(target_arch = "wasm32")]
fn now_ns() -> f64 {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = "export function bench_now_ms() { return performance.now(); }")]
    extern "C" {
        fn bench_now_ms() -> f64;
    }
    bench_now_ms() * 1e6
}

#[cfg(test)]
mod tests {
    use super::Instant;

    #[test]
    fn time_moves_forward() {
        let begun = Instant::now();
        let mut spin = 0u64;
        for i in 0..100_000u64 {
            spin = std::hint::black_box(spin.wrapping_add(i));
        }
        let later = Instant::now();
        assert!(later >= begun);
        assert!(begun.elapsed() >= std::time::Duration::ZERO);
    }
}
