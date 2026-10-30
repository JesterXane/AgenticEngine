//! `StateHash` must encode values the same way on every platform: fixed-width little-endian
//! integers, floats by bit pattern with one canonical NaN, and a u64 length before slices.
//! Each test compares against XXH3-64 of the bytes the encoding promises.

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::xxh3::xxh3_64;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn integers_are_little_endian_and_fixed_width() {
    assert_eq!(state_hash(&0x0102_0304u32), xxh3_64(&[4, 3, 2, 1]));
    assert_eq!(state_hash(&1u64), xxh3_64(&[1, 0, 0, 0, 0, 0, 0, 0]));
    assert_eq!(state_hash(&0xabu8), xxh3_64(&[0xab]));
    assert_eq!(state_hash(&0x0102u16), xxh3_64(&[2, 1]));
}

#[test]
fn signed_integers_are_twos_complement() {
    assert_eq!(state_hash(&-1i32), xxh3_64(&[0xff; 4]));
    assert_eq!(
        state_hash(&-2i64),
        xxh3_64(&[0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])
    );
    assert_eq!(state_hash(&-1i8), xxh3_64(&[0xff]));
    assert_eq!(state_hash(&-1i16), xxh3_64(&[0xff, 0xff]));
}

#[test]
fn bools_are_one_byte() {
    assert_eq!(state_hash(&true), xxh3_64(&[1]));
    assert_eq!(state_hash(&false), xxh3_64(&[0]));
}

#[test]
fn floats_hash_their_bit_pattern() {
    assert_eq!(
        state_hash(&1.5f32),
        xxh3_64(&1.5f32.to_bits().to_le_bytes())
    );
    assert_eq!(
        state_hash(&-2.25f64),
        xxh3_64(&(-2.25f64).to_bits().to_le_bytes())
    );
}

#[test]
fn positive_and_negative_zero_differ() {
    assert_ne!(state_hash(&0.0f32), state_hash(&-0.0f32));
    assert_ne!(state_hash(&0.0f64), state_hash(&-0.0f64));
}

#[test]
fn every_f32_nan_hashes_as_the_canonical_nan() {
    let canonical = xxh3_64(&0x7fc0_0000u32.to_le_bytes());
    for bits in [
        0x7fc0_0000u32,
        0xffc0_0000,
        0x7f80_0001,
        0x7fff_ffff,
        0xff80_1234,
    ] {
        let nan = f32::from_bits(bits);
        assert!(nan.is_nan());
        assert_eq!(state_hash(&nan), canonical, "bits {bits:#010x}");
    }
}

#[test]
fn every_f64_nan_hashes_as_the_canonical_nan() {
    let canonical = xxh3_64(&0x7ff8_0000_0000_0000u64.to_le_bytes());
    for bits in [
        0x7ff8_0000_0000_0000u64,
        0xfff8_0000_0000_0000,
        0x7ff0_0000_0000_0001,
        0xffff_ffff_ffff_ffff,
    ] {
        let nan = f64::from_bits(bits);
        assert!(nan.is_nan());
        assert_eq!(state_hash(&nan), canonical, "bits {bits:#018x}");
    }
}

#[test]
fn infinities_are_not_nan() {
    assert_ne!(state_hash(&f32::INFINITY), state_hash(&f32::NAN));
    assert_ne!(state_hash(&f64::NEG_INFINITY), state_hash(&f64::NAN));
}

#[test]
fn arrays_have_no_length_prefix() {
    assert_eq!(state_hash(&[1u8, 2, 3]), xxh3_64(&[1, 2, 3]));
    assert_eq!(state_hash(&[1u16, 2]), xxh3_64(&[1, 0, 2, 0]));
}

#[test]
fn slices_and_vecs_start_with_a_u64_length() {
    let expected = xxh3_64(&[2, 0, 0, 0, 0, 0, 0, 0, 7, 9]);
    assert_eq!(state_hash(&[7u8, 9][..]), expected);
    assert_eq!(state_hash(&vec![7u8, 9]), expected);
}

#[test]
fn length_prefixes_keep_split_points_apart() {
    let a = (vec![1u8, 2], vec![3u8]);
    let b = (vec![1u8], vec![2u8, 3]);
    assert_ne!(state_hash(&a), state_hash(&b));
}

#[test]
fn tuples_hash_fields_in_order() {
    assert_eq!(state_hash(&(1u8, 2u16)), xxh3_64(&[1, 2, 0]));
    assert_eq!(state_hash(&(1u8, 2u8, 3u8)), xxh3_64(&[1, 2, 3]));
}

#[test]
fn a_hasher_concatenates_everything_written() {
    let mut hasher = StateHasher::new();
    7u32.hash_state(&mut hasher);
    true.hash_state(&mut hasher);
    hasher.write_bytes(&[5, 6]);
    assert_eq!(hasher.finish(), xxh3_64(&[7, 0, 0, 0, 1, 5, 6]));
}

#[test]
fn an_empty_hasher_is_the_empty_hash() {
    assert_eq!(StateHasher::new().finish(), xxh3_64(&[]));
}

#[test]
fn pcg32_hashes_its_state_then_its_increment() {
    let rng = Pcg32::new(42, 54);
    let (state, inc) = rng.to_parts();
    let mut bytes = state.to_le_bytes().to_vec();
    bytes.extend_from_slice(&inc.to_le_bytes());
    assert_eq!(state_hash(&rng), xxh3_64(&bytes));
}
