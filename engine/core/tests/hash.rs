//! Gameplay hashes: SplitMix64's finalizer, packed inputs, and JCGT 2020's nested combination.

use engine_core::hash::{hash1, hash2, hash3, mix, pack, to_u32, to_unit_f64};
use engine_core::state_hash::state_hash;
use std::collections::HashSet;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GOLDEN_GAMMA: u64 = 0x9e37_79b9_7f4a_7c15;

/// SplitMix64's generator is `mix` applied to a counter stepped by the golden gamma
/// (https://prng.di.unimi.it/splitmix64.c). Expected outputs for seed 0 were computed from that
/// C source by an independent BigInt transcription in Node.
#[test]
fn mix_reproduces_splitmix64_from_seed_0() {
    let outputs: Vec<u64> = (1..=5u64)
        .map(|n| mix(n.wrapping_mul(GOLDEN_GAMMA)))
        .collect();
    assert_eq!(
        outputs,
        [
            0xe220a8397b1dcdaf,
            0x6e789e6aa1b965f4,
            0x06c45d188009454f,
            0xf88bb8a8724c81ec,
            0x1b39896a51a8749b,
        ]
    );
}

#[test]
fn mix_of_zero_is_zero() {
    // A property of the finalizer: every step maps 0 to 0. So all-zero inputs with seed 0
    // hash to 0, which is harmless: mix is a bijection, and 0 is one of its 2^64 outputs.
    assert_eq!(mix(0), 0);
    assert_eq!(hash1(0, 0), 0);
    assert_eq!(hash2(0, 0, 0), 0);
    assert_ne!(hash1(0, 1), 0);
}

#[test]
fn pack_puts_x_low_and_y_high_and_never_collides() {
    assert_eq!(pack(0x1111_2222, 0x3333_4444), 0x3333_4444_1111_2222);
    let mut seen = HashSet::new();
    for x in 0..64u32 {
        for y in 0..64u32 {
            assert!(seen.insert(pack(x, y)));
        }
    }
    assert_eq!(pack(u32::MAX, 0), 0x0000_0000_ffff_ffff);
}

#[test]
fn hashes_nest_inputs_around_the_hashed_seed() {
    let seed = 99;
    assert_eq!(hash1(7, seed), mix(7u64.wrapping_add(mix(seed))));
    assert_eq!(hash2(3, 4, seed), mix(pack(3, 4).wrapping_add(mix(seed))));
    assert_eq!(
        hash3(3, 4, 5, seed),
        mix(5u64.wrapping_add(hash2(3, 4, seed)))
    );
}

#[test]
fn seeds_and_inputs_change_the_hash() {
    assert_ne!(hash1(1, 0), hash1(1, 1));
    assert_ne!(hash1(1, 0), hash1(2, 0));
    assert_ne!(hash2(1, 2, 0), hash2(2, 1, 0));
    assert_ne!(hash3(1, 2, 3, 0), hash3(1, 2, 4, 0));
}

#[test]
fn to_u32_takes_the_high_bits() {
    assert_eq!(to_u32(0xaaaa_bbbb_cccc_dddd), 0xaaaa_bbbb);
}

#[test]
fn to_unit_f64_is_53_bits_in_0_to_1() {
    assert_eq!(to_unit_f64(0), 0.0);
    assert_eq!(to_unit_f64(u64::MAX), 1.0 - f64::EPSILON / 2.0);
    assert!(to_unit_f64(u64::MAX) < 1.0);
    assert_eq!(to_unit_f64(1 << 63), 0.5);
    assert_eq!(to_unit_f64(0x7ff), 0.0, "the low 11 bits are dropped");
}

#[test]
fn unit_values_look_uniform() {
    // Mean of 100,000 hashed values should be near 0.5 (standard error about 0.0009).
    let n = 100_000u64;
    let sum: f64 = (0..n).map(|i| to_unit_f64(hash1(i, 42))).sum();
    let mean = sum / n as f64;
    assert!((mean - 0.5).abs() < 0.005, "mean {mean}");
}

/// Recorded from the native build on 2026-10-30; the Wasm run checks both builds agree.
#[test]
fn golden_hashes_match_on_every_target() {
    let h1: Vec<u64> = (0..10_000u64).map(|i| hash1(i, 0xdead_beef)).collect();
    let h2: Vec<u64> = (0..10_000u32).map(|i| hash2(i % 100, i / 100, 7)).collect();
    let h3: Vec<u64> = (0..10_000u32)
        .map(|i| hash3(i % 20, (i / 20) % 25, i / 500, 3))
        .collect();
    let units: Vec<f64> = h1.iter().map(|&h| to_unit_f64(h)).collect();
    let actual = [
        state_hash(&h1),
        state_hash(&h2),
        state_hash(&h3),
        state_hash(&units),
    ];
    let golden: [u64; 4] = [
        0xd7a9c332e59209e4,
        0x9eeb6530e3027ecf,
        0x99f7b3e937d439fa,
        0x69c528317907d873,
    ];
    assert_eq!(actual, golden, "actual: {actual:#018x?}");
}
