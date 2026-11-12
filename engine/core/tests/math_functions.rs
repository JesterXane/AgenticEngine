//! Deterministic math functions: the libm-backed functions must be libm's results exactly,
//! the fast Box2D approximations must stay within their measured error, and golden hashes over
//! fixed sweeps must match on native and WebAssembly builds.

use engine_core::math;
use engine_core::state_hash::state_hash;
use std::f64::consts::{FRAC_PI_2, PI};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// `n` evenly spaced inputs from `lo` to `hi`, built from exact operations.
fn sweep(lo: f64, hi: f64, n: u32) -> Vec<f64> {
    (0..n)
        .map(|i| lo + (hi - lo) * (i as f64 / (n - 1) as f64))
        .collect()
}

#[test]
fn known_values() {
    assert_eq!(math::sin(0.0), 0.0);
    assert_eq!(math::cos(0.0), 1.0);
    assert_eq!(math::tan(0.0), 0.0);
    assert_eq!(math::exp(0.0), 1.0);
    assert_eq!(math::exp2(10.0), 1024.0);
    assert_eq!(math::ln(1.0), 0.0);
    assert_eq!(math::log2(1024.0), 10.0);
    assert_eq!(math::log10(1000.0), 3.0);
    assert_eq!(math::pow(2.0, 10.0), 1024.0);
    assert_eq!(math::atan2(0.0, -1.0), PI);
    assert_eq!(math::atan2(1.0, 0.0), FRAC_PI_2);
    assert_eq!(math::asin(1.0), FRAC_PI_2);
    assert_eq!(math::acos(1.0), 0.0);
    assert_eq!(math::atan(0.0), 0.0);
}

#[test]
fn sqrt_is_the_correctly_rounded_square_root() {
    for x in sweep(0.0, 1.0e6, 10_001) {
        assert_eq!(math::sqrt(x).to_bits(), x.sqrt().to_bits(), "x = {x}");
    }
    assert_eq!(math::sqrt(2.0), std::f64::consts::SQRT_2);
}

#[test]
fn every_function_is_libm_exactly() {
    let wide = sweep(-1.0e4, 1.0e4, 20_001);
    let unit = sweep(-1.0, 1.0, 2_001);
    let positive = sweep(1.0e-6, 1.0e6, 20_001);
    let same = |a: f64, b: f64, what: &str| {
        assert_eq!(a.to_bits(), b.to_bits(), "{what}");
    };
    for &x in &wide {
        same(math::sin(x), libm::sin(x), "sin");
        same(math::cos(x), libm::cos(x), "cos");
        same(math::tan(x), libm::tan(x), "tan");
        same(math::atan(x), libm::atan(x), "atan");
        same(math::atan2(x, 3.0), libm::atan2(x, 3.0), "atan2");
        same(math::exp(x / 1.0e2), libm::exp(x / 1.0e2), "exp");
        same(math::exp2(x / 1.0e2), libm::exp2(x / 1.0e2), "exp2");
        same(math::pow(1.5, x / 1.0e3), libm::pow(1.5, x / 1.0e3), "pow");
    }
    for &x in &unit {
        same(math::asin(x), libm::asin(x), "asin");
        same(math::acos(x), libm::acos(x), "acos");
    }
    for &x in &positive {
        same(math::ln(x), libm::log(x), "ln");
        same(math::log2(x), libm::log2(x), "log2");
        same(math::log10(x), libm::log10(x), "log10");
    }
}

#[test]
fn fast_cos_sin_stays_within_box2ds_measured_error() {
    // 1.62e-3 is the largest error measured for Box2D v3's b2ComputeCosSin (research notes,
    // research_notes/Deterministic math/transcendentals.md), over its supported |angle| < 1e4.
    let mut worst: f64 = 0.0;
    for x in sweep(-1.0e4, 1.0e4, 200_001) {
        let (c, s) = math::fast_cos_sin(x);
        let error = (c - libm::cos(x)).abs().max((s - libm::sin(x)).abs());
        // f64::max ignores NaN, so check finiteness explicitly.
        assert!(c.is_finite() && s.is_finite(), "x = {x}");
        worst = worst.max(error);
    }
    assert!(worst <= 1.62e-3, "worst error {worst:e}");
}

#[test]
fn fast_cos_sin_is_a_unit_vector_and_exact_at_zero() {
    for x in sweep(-10.0, 10.0, 2_001) {
        let (c, s) = math::fast_cos_sin(x);
        assert!((c * c + s * s - 1.0).abs() < 1e-12, "x = {x}");
    }
    assert_eq!(math::fast_cos_sin(0.0), (1.0, 0.0));
}

#[test]
fn fast_atan2_stays_within_box2ds_measured_error() {
    // 2.77e-5 rad: the largest error measured for Box2D v3's b2Atan2 (same notes).
    let mut worst: f64 = 0.0;
    for y in sweep(-50.0, 50.0, 401) {
        for x in sweep(-50.0, 50.0, 401) {
            let a = math::fast_atan2(y, x);
            assert!(a.is_finite(), "y = {y}, x = {x}");
            worst = worst.max((a - libm::atan2(y, x)).abs());
        }
    }
    assert!(worst <= 2.77e-5, "worst error {worst:e}");
}

#[test]
fn fast_atan2_of_the_origin_is_zero() {
    assert_eq!(math::fast_atan2(0.0, 0.0), 0.0);
}

/// Hashes of every function over fixed sweeps. Recorded from the native build on 2026-10-30;
/// the WebAssembly run of this test checks both builds agree bit for bit.
#[test]
fn golden_hashes_match_on_every_target() {
    let wide = sweep(-1.0e4, 1.0e4, 50_001);
    let unit = sweep(-1.0, 1.0, 5_001);
    let positive = sweep(1.0e-6, 1.0e6, 50_001);
    let map = |xs: &[f64], f: &dyn Fn(f64) -> f64| -> u64 {
        state_hash(&xs.iter().map(|&x| f(x)).collect::<Vec<f64>>())
    };
    let actual: Vec<(&str, u64)> = vec![
        ("sin", map(&wide, &math::sin)),
        ("cos", map(&wide, &math::cos)),
        ("tan", map(&wide, &math::tan)),
        ("asin", map(&unit, &math::asin)),
        ("acos", map(&unit, &math::acos)),
        ("atan", map(&wide, &math::atan)),
        ("atan2", map(&wide, &|x| math::atan2(x, 7.0))),
        ("exp", map(&wide, &|x| math::exp(x / 1.0e2))),
        ("exp2", map(&wide, &|x| math::exp2(x / 1.0e2))),
        ("ln", map(&positive, &math::ln)),
        ("log2", map(&positive, &math::log2)),
        ("log10", map(&positive, &math::log10)),
        ("pow", map(&wide, &|x| math::pow(1.5, x / 1.0e3))),
        ("sqrt", map(&positive, &math::sqrt)),
        ("fast_cos", map(&wide, &|x| math::fast_cos_sin(x).0)),
        ("fast_sin", map(&wide, &|x| math::fast_cos_sin(x).1)),
        ("fast_atan2", map(&wide, &|x| math::fast_atan2(x, 7.0))),
    ];
    let golden: Vec<(&str, u64)> = vec![
        ("sin", 0x7457b9b61f826dba),
        ("cos", 0xcff24977f7cbcdd6),
        ("tan", 0xead274a393c1b34a),
        ("asin", 0x1f1d0051835605ec),
        ("acos", 0x7f080498c0e3322f),
        ("atan", 0x67bef488a4368c57),
        ("atan2", 0x8d794718a4ac68fc),
        ("exp", 0xc748ebd704044c92),
        ("exp2", 0x2b438d260323674b),
        ("ln", 0xbb5e0583277e0c2a),
        ("log2", 0x7722ec75061ffaa6),
        ("log10", 0x0b493b308256b29b),
        ("pow", 0x3e936ef27d8609cf),
        ("sqrt", 0x035bd210b33f2a14),
        ("fast_cos", 0xe27953de9aac510f),
        ("fast_sin", 0x2ecd29ea195f502d),
        ("fast_atan2", 0xd7db715c8f1e9610),
    ];
    if actual != golden {
        let lines: Vec<String> = actual
            .iter()
            .map(|(n, h)| format!("        (\"{n}\", {h:#018x}),"))
            .collect();
        panic!("golden hashes differ; actual:\n{}", lines.join("\n"));
    }
}

/// The cube root (track G, M15: OKLab needs one, and `f64::cbrt` is banned). It is libm's,
/// bit for bit, and exact on small perfect cubes of either sign.
#[test]
fn cbrt_is_libms_cube_root() {
    for n in -20..=20i32 {
        let n = f64::from(n);
        assert_eq!(math::cbrt(n * n * n), n, "the cube root of {n} cubed");
    }
    assert!(math::cbrt(0.0).is_sign_positive() && math::cbrt(-0.0).is_sign_negative());
    for x in sweep(-1.0e4, 1.0e4, 20_001) {
        assert_eq!(math::cbrt(x).to_bits(), libm::cbrt(x).to_bits(), "x = {x}");
    }
    for x in sweep(0.0, 1.0, 20_001) {
        let root = math::cbrt(x);
        assert!((root * root * root - x).abs() <= 4.0 * f64::EPSILON, "x = {x}");
    }
}

/// A hash of the cube root over fixed sweeps. Recorded from the native build on 2026-11-10. The
/// WebAssembly run of this test checks both builds agree bit for bit; it has not been made yet.
#[test]
fn cbrt_golden_hash_matches_on_every_target() {
    let mut inputs = sweep(-1.0e4, 1.0e4, 50_001);
    inputs.extend(sweep(0.0, 1.0, 50_001));
    let roots: Vec<f64> = inputs.iter().map(|&x| math::cbrt(x)).collect();
    assert_eq!(state_hash(&roots), 0xaa9f712e548c6b24);
}

/// `e^x - 1` (track G, M9 step 0: linear drag needs `(1 - e^(-x)) / x`, and `f64::exp_m1` is
/// banned). It is libm's, bit for bit, and it keeps its digits near zero, where `exp(x) - 1`
/// loses them. Written before the function; not run yet.
#[test]
fn expm1_is_libms_and_stays_accurate_near_zero() {
    assert_eq!(math::expm1(0.0), 0.0);
    assert!(math::expm1(0.0).is_sign_positive() && math::expm1(-0.0).is_sign_negative());
    assert_eq!(math::expm1(f64::NEG_INFINITY), -1.0);
    for x in sweep(-40.0, 40.0, 20_001) {
        assert_eq!(
            math::expm1(x).to_bits(),
            libm::expm1(x).to_bits(),
            "x = {x}"
        );
    }
    for x in sweep(-1.0e-3, 1.0e-3, 20_001) {
        assert_eq!(
            math::expm1(x).to_bits(),
            libm::expm1(x).to_bits(),
            "x = {x}"
        );
    }
    // Near zero the series x + x^2/2 + x^3/6 is exact to well under 1e-15 of the value.
    for x in [1.0e-20, 1.0e-10, -1.0e-10, 1.0e-6, -1.0e-6] {
        let series = x + x * x / 2.0 + x * x * x / 6.0;
        let error = ((math::expm1(x) - series) / series).abs();
        assert!(error < 1.0e-15, "x = {x}: relative error {error}");
    }
    // Away from zero it is exp(x) - 1.
    for x in sweep(1.0, 20.0, 2_001) {
        let plain = math::exp(x) - 1.0;
        let error = ((math::expm1(x) - plain) / plain).abs();
        assert!(
            error <= 8.0 * f64::EPSILON,
            "x = {x}: relative error {error}"
        );
    }
}

/// GOLDEN: record on first run (natively; the WebAssembly run then checks both builds agree bit
/// for bit). A hash of `expm1` over fixed sweeps.
#[test]
fn expm1_golden_hash_matches_on_every_target() {
    let mut inputs = sweep(-40.0, 40.0, 50_001);
    inputs.extend(sweep(-1.0e-3, 1.0e-3, 50_001));
    let values: Vec<f64> = inputs.iter().map(|&x| math::expm1(x)).collect();
    let hash = state_hash(&values);
    assert_eq!(hash, 0x0000000000000000, "actual: {hash:#018x}");
}
