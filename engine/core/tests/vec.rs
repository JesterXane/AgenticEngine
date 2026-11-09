//! `Vec2` and `IVec2`: arithmetic, conversions and their `StateHash` bytes.

use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn bytes_of<T: StateHash>(value: &T) -> u64 {
    state_hash(value)
}

#[test]
fn vec2_arithmetic_is_componentwise() {
    let a = Vec2::new(1.5, -2.0);
    let b = Vec2::new(0.25, 4.0);
    assert_eq!(a + b, Vec2::new(1.75, 2.0));
    assert_eq!(a - b, Vec2::new(1.25, -6.0));
    assert_eq!(-a, Vec2::new(-1.5, 2.0));
    assert_eq!(a * 2.0, Vec2::new(3.0, -4.0));
    assert_eq!(a / 2.0, Vec2::new(0.75, -1.0));
    let mut c = a;
    c += b;
    assert_eq!(c, a + b);
    c -= b;
    assert_eq!(c, a);
}

#[test]
fn vec2_dot_and_length_are_exact_for_a_3_4_5_triangle() {
    let v = Vec2::new(3.0, 4.0);
    assert_eq!(v.dot(Vec2::new(2.0, -1.0)), 2.0);
    assert_eq!(v.length_squared(), 25.0);
    assert_eq!(v.length(), 5.0);
    assert_eq!(v.normalized_or_zero(), Vec2::new(0.6, 0.8));
}

#[test]
fn normalizing_zero_or_infinite_gives_zero() {
    assert_eq!(Vec2::ZERO.normalized_or_zero(), Vec2::ZERO);
    assert_eq!(
        Vec2::new(f64::INFINITY, 1.0).normalized_or_zero(),
        Vec2::ZERO
    );
    assert_eq!(Vec2::new(f64::NAN, 1.0).normalized_or_zero(), Vec2::ZERO);
}

#[test]
fn ivec2_arithmetic_is_componentwise() {
    let a = IVec2::new(7, -3);
    let b = IVec2::new(-2, 5);
    assert_eq!(a + b, IVec2::new(5, 2));
    assert_eq!(a - b, IVec2::new(9, -8));
    assert_eq!(-a, IVec2::new(-7, 3));
    assert_eq!(a * 3, IVec2::new(21, -9));
    let mut c = a;
    c += b;
    c -= b;
    assert_eq!(c, a);
    assert_eq!(a.as_vec2(), Vec2::new(7.0, -3.0));
}

#[test]
fn ivec2_converts_to_f64_exactly_at_the_extremes() {
    let v = IVec2::new(i32::MIN, i32::MAX);
    assert_eq!(v.as_vec2(), Vec2::new(-2147483648.0, 2147483647.0));
}

#[test]
fn ivec2_orders_by_x_then_y() {
    let mut v = vec![IVec2::new(1, 0), IVec2::new(0, 5), IVec2::new(0, -1)];
    v.sort();
    assert_eq!(v, [IVec2::new(0, -1), IVec2::new(0, 5), IVec2::new(1, 0)]);
}

#[test]
fn conversions_round_trip() {
    assert_eq!(Vec2::from((1.0, 2.0)), Vec2::new(1.0, 2.0));
    assert_eq!(<(f64, f64)>::from(Vec2::new(1.0, 2.0)), (1.0, 2.0));
    assert_eq!(IVec2::from([3, 4]), IVec2::new(3, 4));
    assert_eq!(<[i32; 2]>::from(IVec2::new(3, 4)), [3, 4]);
}

#[test]
fn vec2_hashes_as_x_then_y_f64_bit_patterns() {
    let mut expected = StateHasher::new();
    expected.write_bytes(&1.5f64.to_bits().to_le_bytes());
    expected.write_bytes(&(-0.0f64).to_bits().to_le_bytes());
    assert_eq!(bytes_of(&Vec2::new(1.5, -0.0)), expected.finish());
    assert_ne!(
        bytes_of(&Vec2::new(1.5, -0.0)),
        bytes_of(&Vec2::new(1.5, 0.0))
    );
}

#[test]
fn ivec2_hashes_as_x_then_y_little_endian_i32() {
    let mut expected = StateHasher::new();
    expected.write_bytes(&[0xff, 0xff, 0xff, 0xff, 0x02, 0x00, 0x00, 0x00]);
    assert_eq!(bytes_of(&IVec2::new(-1, 2)), expected.finish());
    assert_eq!(bytes_of(&IVec2::new(-1, 2)), state_hash(&(-1i32, 2i32)));
}
