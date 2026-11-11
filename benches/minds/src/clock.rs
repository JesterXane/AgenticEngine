//! A clock for timing that works natively and in a browser, where `std::time::Instant::now`
//! panics on `wasm32-unknown-unknown`. On the web it reads `performance.now()`, as
//! `benches/ecs-compare`'s clock does.

/// Now, in nanoseconds since a fixed moment.
#[cfg(not(target_arch = "wasm32"))]
pub fn now_ns() -> f64 {
    use std::sync::OnceLock;
    static ORIGIN: OnceLock<std::time::Instant> = OnceLock::new();
    ORIGIN
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as f64
}

/// Now, in nanoseconds since the page loaded.
#[cfg(target_arch = "wasm32")]
pub fn now_ns() -> f64 {
    now_ms() * 1.0e6
}

/// `performance.now()`: milliseconds since the page loaded. The ECS profiler takes this as its
/// clock on the web.
#[cfg(target_arch = "wasm32")]
pub fn now_ms() -> f64 {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(
        inline_js = "export function minds_bench_now_ms() { return performance.now(); }"
    )]
    extern "C" {
        fn minds_bench_now_ms() -> f64;
    }
    minds_bench_now_ms()
}

/// How long `work` takes, in nanoseconds.
pub fn time(work: impl FnOnce()) -> f64 {
    let began = now_ns();
    work();
    (now_ns() - began).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn time_moves_forward() {
        let began = now_ns();
        let mut spin = 0u64;
        let took = time(|| {
            for i in 0..100_000u64 {
                spin = std::hint::black_box(spin.wrapping_add(i));
            }
        });
        assert!(took >= 0.0);
        assert!(now_ns() >= began);
    }
}
