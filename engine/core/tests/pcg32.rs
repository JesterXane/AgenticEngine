//! PCG32 must reproduce the reference implementation exactly.
//!
//! `fixtures/check-pcg32.out` is pcg-c's expected output for its `check-pcg32` program
//! (https://github.com/imneme/pcg-c/blob/master/test-high/expected/check-pcg32.out).
//! `reference_check` reruns that program's main loop (`test-high/check-base.c`) with seed 42,
//! stream 54, and must print the same five rounds character for character.

use engine_core::rng::Pcg32;
use std::fmt::Write;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FIXTURE: &str = include_str!("fixtures/check-pcg32.out");

fn reference_check(rounds: u32) -> String {
    let mut rng = Pcg32::new(42, 54);
    let mut out = String::new();
    for round in 1..=rounds {
        writeln!(out, "Round {round}:").unwrap();

        out.push_str("  32bit:");
        for _ in 0..6 {
            write!(out, " 0x{:08x}", rng.next_u32()).unwrap();
        }
        out.push('\n');

        out.push_str("  Again:");
        rng.advance(6u64.wrapping_neg());
        for _ in 0..6 {
            write!(out, " 0x{:08x}", rng.next_u32()).unwrap();
        }
        out.push('\n');

        out.push_str("  Coins: ");
        for _ in 0..65 {
            out.push(if rng.below(2) != 0 { 'H' } else { 'T' });
        }
        out.push('\n');

        out.push_str("  Rolls:");
        for _ in 0..33 {
            write!(out, " {}", rng.below(6) + 1).unwrap();
        }
        out.push('\n');

        let mut cards: Vec<u32> = (0..52).collect();
        for i in (2..=52u32).rev() {
            let chosen = rng.below(i) as usize;
            cards.swap(chosen, i as usize - 1);
        }
        out.push_str("  Cards:");
        let number = b"A23456789TJQK";
        let suit = b"hcds";
        for (i, &card) in cards.iter().enumerate() {
            let (n, s) = (number[card as usize / 4], suit[card as usize % 4]);
            write!(out, " {}{}", n as char, s as char).unwrap();
            if (i + 1) % 22 == 0 {
                out.push_str("\n\t");
            }
        }
        out.push_str("\n\n");
    }
    out
}

/// The fixture from "Round 1:" on (its header describes the C struct), with line endings normalized.
fn expected_rounds() -> String {
    let text = FIXTURE.replace("\r\n", "\n");
    let start = text.find("Round 1:").expect("fixture has rounds");
    text[start..].to_string()
}

#[test]
fn matches_the_reference_output_for_five_rounds() {
    assert_eq!(reference_check(5), expected_rounds());
}

#[test]
fn first_outputs_for_seed_42_stream_54() {
    let mut rng = Pcg32::new(42, 54);
    let first: Vec<u32> = (0..6).map(|_| rng.next_u32()).collect();
    assert_eq!(
        first,
        [
            0xa15c02b7, 0x7b47f409, 0xba1d3330, 0x83d2f293, 0xbfa4784b, 0xcbed606e
        ]
    );
}

#[test]
fn same_seed_and_stream_give_the_same_sequence() {
    let (mut a, mut b) = (Pcg32::new(7, 3), Pcg32::new(7, 3));
    for _ in 0..1000 {
        assert_eq!(a.next_u32(), b.next_u32());
    }
}

#[test]
fn different_streams_give_different_sequences() {
    let (mut a, mut b) = (Pcg32::new(7, 3), Pcg32::new(7, 4));
    let a: Vec<u32> = (0..16).map(|_| a.next_u32()).collect();
    let b: Vec<u32> = (0..16).map(|_| b.next_u32()).collect();
    assert_ne!(a, b);
}

#[test]
fn advance_forward_matches_stepping() {
    let mut stepped = Pcg32::new(1, 2);
    for _ in 0..12345 {
        stepped.next_u32();
    }
    let mut jumped = Pcg32::new(1, 2);
    jumped.advance(12345);
    assert_eq!(jumped, stepped);
}

#[test]
fn advance_zero_changes_nothing() {
    let mut rng = Pcg32::new(9, 9);
    let before = rng.clone();
    rng.advance(0);
    assert_eq!(rng, before);
}

#[test]
fn below_stays_under_the_bound() {
    let mut rng = Pcg32::new(5, 5);
    for bound in [1, 2, 3, 6, 7, 100, 1 << 31, u32::MAX] {
        for _ in 0..200 {
            assert!(rng.below(bound) < bound);
        }
    }
}

#[test]
fn state_round_trips_for_saves_and_snapshots() {
    let mut rng = Pcg32::new(11, 22);
    rng.next_u32();
    let (state, inc) = rng.to_parts();
    let mut restored = Pcg32::from_parts(state, inc);
    assert_eq!(restored.next_u32(), rng.next_u32());
}

#[test]
fn from_parts_keeps_the_increment_odd() {
    let (_, inc) = Pcg32::from_parts(5, 8).to_parts();
    assert_eq!(inc, 9);
}
