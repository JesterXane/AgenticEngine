//! Cubic-bezier timing curves. Expected values come from Chromium's tests for its own
//! implementation (ui/gfx/geometry/cubic_bezier_unittest.cc, Copyright 2014 The Chromium
//! Authors, BSD-style license), an independent check on this port of WebKit's solver.

use engine_core::bezier::CubicBezier;
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn solves_chromiums_basic_curve_to_its_tolerance() {
    let curve = CubicBezier::new(0.25, 0.0, 0.75, 1.0);
    let expected = [
        (0.0, 0.0),
        (0.05, 0.01136),
        (0.1, 0.03978),
        (0.15, 0.079780),
        (0.2, 0.12803),
        (0.25, 0.18235),
        (0.3, 0.24115),
        (0.35, 0.30323),
        (0.4, 0.36761),
        (0.45, 0.43345),
        (0.5, 0.5),
        (0.6, 0.63238),
        (0.65, 0.69676),
        (0.7, 0.75884),
        (0.75, 0.81764),
        (0.8, 0.87196),
        (0.85, 0.92021),
        (0.9, 0.96021),
        (0.95, 0.98863),
        (1.0, 1.0),
    ];
    for (x, y) in expected {
        let got = curve.solve(x);
        assert!((got - y).abs() <= 0.00015, "x {x}: {got} vs {y}");
    }
}

#[test]
fn exact_values_for_symmetric_curves() {
    assert_eq!(CubicBezier::new(0.5, 1.0, 0.5, 1.0).solve(0.5), 0.875);
    assert_eq!(CubicBezier::new(0.5, 2.0, 0.5, 2.0).solve(0.5), 1.625);
    assert_eq!(CubicBezier::new(0.5, -1.0, 0.5, -1.0).solve(0.5), -0.625);
}

#[test]
fn outside_0_to_1_follows_the_end_gradients() {
    let cases = [
        ((0.5, 1.0, 0.5, 1.0), -2.0, 1.0),
        ((0.0, 0.0, 1.0, 1.0), -1.0, 2.0),
        ((0.0, 1.0, 1.0, 0.0), 0.0, 1.0),
        ((0.5, 0.0, 1.0, 0.5), 0.0, 1.0),
        ((0.1, 0.2, 0.8, 0.8), -2.0, 2.0),
        ((0.0, 0.0, 0.5, 1.0), -2.0, 1.0),
        ((1.0, 0.5, 1.0, 1.0), -0.5, 1.0),
        ((0.0, 0.0, 0.0, 0.0), -1.0, 2.0),
        ((1.0, 1.0, 1.0, 1.0), -1.0, 2.0),
    ];
    for ((x1, y1, x2, y2), at_minus_1, at_2) in cases {
        let curve = CubicBezier::new(x1, y1, x2, y2);
        assert_eq!(
            curve.solve(-1.0),
            at_minus_1,
            "({x1}, {y1}, {x2}, {y2}) at -1"
        );
        assert_eq!(curve.solve(2.0), at_2, "({x1}, {y1}, {x2}, {y2}) at 2");
    }
}

#[test]
fn endpoints_are_exact() {
    let curve = CubicBezier::new(0.5, 1.0, 0.5, 1.0);
    assert_eq!(curve.solve(0.0), 0.0);
    assert_eq!(curve.solve(1.0), 1.0);
}

#[test]
fn a_large_epsilon_still_extrapolates_exactly() {
    let curve = CubicBezier::new(0.5, 1.0, 0.5, 1.0);
    assert_eq!(curve.solve_with_epsilon(-1.0, 1.0), -2.0);
    assert_eq!(curve.solve_with_epsilon(2.0, 1.0), 1.0);
}

#[test]
fn the_linear_curve_is_close_to_identity() {
    let curve = CubicBezier::new(0.0, 0.0, 1.0, 1.0);
    for i in 0..=100 {
        let x = i as f64 / 100.0;
        assert!((curve.solve(x) - x).abs() < 1e-6, "x {x}");
    }
}

/// CSS's named timing functions (CSS Easing Functions Level 1) stay in [0, 1] and increase.
#[test]
fn css_named_curves_are_monotonic() {
    let named = [
        (0.25, 0.1, 0.25, 1.0),
        (0.42, 0.0, 1.0, 1.0),
        (0.0, 0.0, 0.58, 1.0),
        (0.42, 0.0, 0.58, 1.0),
    ];
    for (x1, y1, x2, y2) in named {
        let curve = CubicBezier::new(x1, y1, x2, y2);
        let mut previous = curve.solve(0.0);
        for i in 1..=1000 {
            let y = curve.solve(i as f64 / 1000.0);
            assert!(y >= previous - 1e-9 && (0.0..=1.0 + 1e-9).contains(&y));
            previous = y;
        }
    }
}

/// Recorded from the native build on 2026-10-30; the Wasm run checks both builds agree.
#[test]
fn golden_hash_matches_on_every_target() {
    let curves = [
        CubicBezier::new(0.25, 0.1, 0.25, 1.0),
        CubicBezier::new(0.68, -0.6, 0.32, 1.6),
        CubicBezier::new(0.1, 0.2, 0.8, 0.8),
    ];
    let mut outputs = Vec::new();
    for curve in &curves {
        outputs.extend((0..=10_000).map(|i| curve.solve(i as f64 / 10_000.0 * 1.2 - 0.1)));
    }
    let actual = state_hash(&outputs);
    assert_eq!(actual, 0xcc49cb7f0dc65980, "actual: {actual:#018x}");
}
