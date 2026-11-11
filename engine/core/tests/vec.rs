//! `Vec2`, `IVec2` and `Vec3`: arithmetic, conversions and their `StateHash` bytes.

use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2, Vec3};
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

// `Vec3` (track G, M9 step 0; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and
// M13", M9-Q2 A). Written before the type; not run yet.

#[test]
fn vec3_arithmetic_is_componentwise() {
    let a = Vec3::new(1.5, -2.0, 4.0);
    let b = Vec3::new(0.25, 4.0, -1.0);
    assert_eq!(a + b, Vec3::new(1.75, 2.0, 3.0));
    assert_eq!(a - b, Vec3::new(1.25, -6.0, 5.0));
    assert_eq!(-a, Vec3::new(-1.5, 2.0, -4.0));
    assert_eq!(a * 2.0, Vec3::new(3.0, -4.0, 8.0));
    assert_eq!(a / 2.0, Vec3::new(0.75, -1.0, 2.0));
    let mut c = a;
    c += b;
    assert_eq!(c, a + b);
    c -= b;
    assert_eq!(c, a);
    assert_eq!(Vec3::ZERO, Vec3::new(0.0, 0.0, 0.0));
    assert_eq!(Vec3::default(), Vec3::ZERO);
}

#[test]
fn vec3_dot_and_length_are_exact_for_a_2_3_6_7_box() {
    let v = Vec3::new(2.0, 3.0, 6.0);
    assert_eq!(v.dot(Vec3::new(1.0, -2.0, 0.5)), -1.0);
    assert_eq!(v.length_squared(), 49.0);
    assert_eq!(v.length(), 7.0);
    let unit = Vec3::new(0.0, 3.0, 4.0).normalized_or_zero();
    assert_eq!(unit, Vec3::new(0.0, 0.6, 0.8));
}

#[test]
fn vec3_cross_is_right_handed() {
    let x = Vec3::new(1.0, 0.0, 0.0);
    let y = Vec3::new(0.0, 1.0, 0.0);
    let z = Vec3::new(0.0, 0.0, 1.0);
    assert_eq!(x.cross(y), z);
    assert_eq!(y.cross(z), x);
    assert_eq!(z.cross(x), y);
    assert_eq!(y.cross(x), -z);
    let a = Vec3::new(2.0, -3.0, 4.0);
    let b = Vec3::new(-1.0, 5.0, 0.5);
    assert_eq!(a.cross(b), Vec3::new(-21.5, -5.0, 7.0));
    assert_eq!(a.cross(a), Vec3::ZERO);
    assert_eq!(a.cross(b).dot(a), 0.0);
    assert_eq!(a.cross(b).dot(b), 0.0);
}

#[test]
fn normalizing_a_zero_or_infinite_vec3_gives_zero() {
    assert_eq!(Vec3::ZERO.normalized_or_zero(), Vec3::ZERO);
    assert_eq!(
        Vec3::new(1.0, f64::INFINITY, 1.0).normalized_or_zero(),
        Vec3::ZERO
    );
    assert_eq!(
        Vec3::new(1.0, 1.0, f64::NAN).normalized_or_zero(),
        Vec3::ZERO
    );
}

#[test]
fn vec3_is_a_plane_point_plus_a_third_axis() {
    let v = Vec3::from_plane(Vec2::new(1.5, -2.0), 7.0);
    assert_eq!(v, Vec3::new(1.5, -2.0, 7.0));
    assert_eq!(v.xy(), Vec2::new(1.5, -2.0));
    // Whole units convert exactly, at the ends of i32 too.
    let far = Vec3::from_plane(IVec2::new(i32::MIN, i32::MAX).as_vec2(), -2147483648.0);
    assert_eq!(far, Vec3::new(-2147483648.0, 2147483647.0, -2147483648.0));
}

#[test]
fn vec3_conversions_round_trip() {
    assert_eq!(Vec3::from((1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        <(f64, f64, f64)>::from(Vec3::new(1.0, 2.0, 3.0)),
        (1.0, 2.0, 3.0)
    );
}

#[test]
fn vec3_hashes_as_x_then_y_then_z_f64_bit_patterns() {
    let mut expected = StateHasher::new();
    expected.write_bytes(&1.5f64.to_bits().to_le_bytes());
    expected.write_bytes(&(-0.0f64).to_bits().to_le_bytes());
    expected.write_bytes(&(-7.25f64).to_bits().to_le_bytes());
    assert_eq!(bytes_of(&Vec3::new(1.5, -0.0, -7.25)), expected.finish());
    assert_ne!(
        bytes_of(&Vec3::new(1.5, -0.0, -7.25)),
        bytes_of(&Vec3::new(1.5, 0.0, -7.25))
    );
    assert_eq!(
        bytes_of(&Vec3::new(1.5, 2.0, 3.0)),
        state_hash(&(1.5f64, 2.0f64, 3.0f64))
    );
}
