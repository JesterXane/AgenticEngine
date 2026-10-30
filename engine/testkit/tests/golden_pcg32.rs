//! Golden replay of PCG32: native and WebAssembly builds must reach the same checkpoints.
//!
//! The state is the generator plus a running fold of everything it produced, so the outputs
//! (`next_u32`, `below`) are covered as well as the internal state. Goldens were recorded from
//! the native build on 2026-10-30; the Wasm run of this same test checks that both agree.

use engine_core::rng::Pcg32;
use engine_testkit::replay::{assert_golden, replay};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn draw((rng, fold): &mut (Pcg32, u64), bound: &u32) {
    let value = rng.next_u32() as u64 + rng.below(*bound) as u64;
    *fold = fold.wrapping_mul(0x100_0000_01b3).wrapping_add(value);
}

#[test]
fn pcg32_replay_matches_golden() {
    let bounds: Vec<u32> = (0..10_000u32).map(|i| i % 97 + 1).collect();
    let mut state = (Pcg32::new(42, 54), 0u64);
    let checkpoints = replay(&mut state, &bounds, 2_500, draw);
    assert_golden(
        &checkpoints,
        &[
            (0, 0x3cc09d4609440f94),
            (2500, 0x6056d281de7ea71e),
            (5000, 0x507cdc8fba7904b8),
            (7500, 0x902ffe12a02c53e6),
            (10000, 0x3e3c233946d2aee3),
        ],
    );
}
