//! Random decimals from PCG32, built the way Rust's `rand` and NumPy build them, so they are
//! exact (no rounding) and identical on every target.

use engine_core::hash::{pack, to_unit_f64};
use engine_core::rng::{Pcg32, unit_to_range};
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TWO_POW_53: f64 = 9_007_199_254_740_992.0;

#[test]
fn next_f64_uses_two_outputs_with_the_first_as_the_low_half() {
    let mut rng = Pcg32::new(1, 2);
    let mut reference = rng.clone();
    for _ in 0..1000 {
        let lo = reference.next_u32();
        let hi = reference.next_u32();
        let expected = ((pack(lo, hi) >> 11) as f64) / TWO_POW_53;
        assert_eq!(rng.next_f64().to_bits(), expected.to_bits());
    }
    assert_eq!(rng, reference, "exactly two steps per value");
}

#[test]
fn next_f64_is_an_exact_multiple_of_2_pow_minus_53_below_1() {
    let mut rng = Pcg32::new(3, 4);
    for _ in 0..100_000 {
        let u = rng.next_f64();
        assert!((0.0..1.0).contains(&u), "{u}");
        let scaled = u * TWO_POW_53;
        assert_eq!(scaled, scaled.trunc(), "{u} is not k * 2^-53");
    }
}

#[test]
fn the_largest_f64_is_just_below_1() {
    assert_eq!(
        to_unit_f64(pack(u32::MAX, u32::MAX)),
        1.0 - 1.0 / TWO_POW_53
    );
}

#[test]
fn next_f32_is_the_top_24_bits_times_2_pow_minus_24() {
    let mut rng = Pcg32::new(5, 6);
    let mut reference = rng.clone();
    for _ in 0..1000 {
        let expected = (reference.next_u32() >> 8) as f32 / 16_777_216.0;
        let got = rng.next_f32();
        assert_eq!(got.to_bits(), expected.to_bits());
        assert!((0.0..1.0).contains(&got));
    }
    assert_eq!(rng, reference, "one step per value");
}

#[test]
fn unit_to_range_scales_into_a_to_b() {
    assert_eq!(unit_to_range(2.0, 6.0, 0.0), 2.0);
    assert_eq!(unit_to_range(2.0, 6.0, 0.5), 4.0);
    assert_eq!(unit_to_range(-1.0, 1.0, 0.25), -0.5);
}

#[test]
fn unit_to_range_never_returns_b_even_when_rounding_reaches_it() {
    let largest = 1.0 - 1.0 / TWO_POW_53;
    let mut rounded_up = 0;
    let mut rng = Pcg32::new(7, 8);
    for _ in 0..100_000 {
        let a = (rng.next_f64() - 0.5) * 1.0e3;
        let b = a + rng.next_f64() * 1.0e3 + 1.0e-9;
        if a + (b - a) * largest == b {
            rounded_up += 1;
            assert_eq!(unit_to_range(a, b, largest), b.next_down(), "a {a}, b {b}");
        }
        let r = unit_to_range(a, b, largest);
        assert!(a <= r && r < b, "a {a}, b {b}, r {r}");
    }
    assert!(rounded_up > 0, "the sweep must hit the rounding case");
}

#[test]
fn range_f64_stays_in_a_to_b() {
    let mut rng = Pcg32::new(9, 10);
    for _ in 0..100_000 {
        let r = rng.range_f64(-3.0, 5.0);
        assert!((-3.0..5.0).contains(&r), "{r}");
    }
}

#[test]
fn range_f64_is_unit_to_range_of_next_f64() {
    let mut rng = Pcg32::new(11, 12);
    let mut reference = rng.clone();
    for _ in 0..1000 {
        let expected = unit_to_range(10.0, 20.0, reference.next_f64());
        assert_eq!(rng.range_f64(10.0, 20.0).to_bits(), expected.to_bits());
    }
}

/// Recorded from the native build on 2026-10-30; the Wasm run checks both builds agree.
#[test]
fn golden_hashes_match_on_every_target() {
    let mut rng = Pcg32::new(42, 54);
    let f64s: Vec<f64> = (0..10_000).map(|_| rng.next_f64()).collect();
    let f32s: Vec<f32> = (0..10_000).map(|_| rng.next_f32()).collect();
    let ranges: Vec<f64> = (0..10_000).map(|_| rng.range_f64(-1.0e3, 1.0e3)).collect();
    let actual = [state_hash(&f64s), state_hash(&f32s), state_hash(&ranges)];
    let golden: [u64; 3] = [0x78b9eb84311f0693, 0x6625bdb26009d85d, 0x59bf054cc0ffd32e];
    assert_eq!(actual, golden, "actual: {actual:#018x?}");
}
