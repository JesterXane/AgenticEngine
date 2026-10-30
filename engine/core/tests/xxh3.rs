//! XXH3-64 must reproduce xxHash's official sanity vectors exactly.
//!
//! `fixtures/xxh3-64-sanity.txt` holds all 8,322 XXH3-64 entries of xxHash's
//! `tests/sanity_test_vectors.h`: every length from 0 to 4160 bytes, at seed 0 and at seed
//! 0x9e3779b185ebca8d. The input is xxHash's `fillTestBuffer` (`tests/sanity_test.c`).

use engine_core::xxh3::{xxh3_64, xxh3_64_with_seed};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FIXTURE: &str = include_str!("fixtures/xxh3-64-sanity.txt");
const SEED: u64 = 0x9e37_79b1_85eb_ca8d;

/// xxHash's `fillTestBuffer`: each byte is the top byte of a running 64-bit product.
fn sanity_buffer(len: usize) -> Vec<u8> {
    let mut byte_gen: u64 = 2654435761;
    (0..len)
        .map(|_| {
            let byte = (byte_gen >> 56) as u8;
            byte_gen = byte_gen.wrapping_mul(11400714785074694797);
            byte
        })
        .collect()
}

fn vectors() -> Vec<(usize, u64, u64)> {
    FIXTURE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let mut cols = line.split_whitespace();
            let mut next = || cols.next().expect("three columns");
            let len = next().parse().unwrap();
            let unseeded = u64::from_str_radix(next(), 16).unwrap();
            let seeded = u64::from_str_radix(next(), 16).unwrap();
            (len, unseeded, seeded)
        })
        .collect()
}

#[test]
fn fixture_covers_every_length_from_0_to_4160() {
    let lens: Vec<usize> = vectors().iter().map(|v| v.0).collect();
    assert_eq!(lens, (0..=4160).collect::<Vec<_>>());
}

#[test]
fn matches_all_official_vectors_at_seed_0() {
    let buffer = sanity_buffer(4160);
    for (len, expected, _) in vectors() {
        let got = xxh3_64(&buffer[..len]);
        assert_eq!(got, expected, "length {len}: got {got:#018x}");
    }
}

#[test]
fn matches_all_official_vectors_with_a_seed() {
    let buffer = sanity_buffer(4160);
    for (len, _, expected) in vectors() {
        let got = xxh3_64_with_seed(&buffer[..len], SEED);
        assert_eq!(got, expected, "length {len}: got {got:#018x}");
    }
}

#[test]
fn unseeded_is_seed_zero() {
    let buffer = sanity_buffer(300);
    for len in [0, 3, 8, 16, 128, 240, 241, 300] {
        assert_eq!(
            xxh3_64(&buffer[..len]),
            xxh3_64_with_seed(&buffer[..len], 0)
        );
    }
}
