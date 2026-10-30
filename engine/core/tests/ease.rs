//! Easing functions: Robert Penner's equations normalized to t in [0, 1], plus smoothstep and
//! smootherstep. The `penner` module below transcribes his original ActionScript 1 code
//! (Easing Equations v1.5, https://robertpenner.com/easing/penner_easing_as1.txt; Copyright
//! 2001 Robert Penner, MIT and BSD-3 licenses) in its `(t, b, c, d)` form, as the oracle.

use engine_core::ease;
use engine_core::math::{cos, exp2, sin, sqrt};
use engine_core::state_hash::state_hash;
use std::f64::consts::PI;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

type F = fn(f64) -> f64;

/// Penner's functions as written, with b = start, c = change, d = duration. Elastic and Back use
/// their default amplitude, period and overshoot (amplitude = c, so s = p / 4).
#[allow(clippy::eq_op)]
mod penner {
    use super::*;

    pub fn in_quad(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        c * t * t + b
    }
    pub fn out_quad(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        -c * t * (t - 2.0) + b
    }
    pub fn in_out_quad(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * t * t + b;
        }
        t -= 1.0;
        -c / 2.0 * (t * (t - 2.0) - 1.0) + b
    }
    pub fn in_cubic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        c * t * t * t + b
    }
    pub fn out_cubic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t = t / d - 1.0;
        c * (t * t * t + 1.0) + b
    }
    pub fn in_out_cubic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * t * t * t + b;
        }
        t -= 2.0;
        c / 2.0 * (t * t * t + 2.0) + b
    }
    pub fn in_quart(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        c * t * t * t * t + b
    }
    pub fn out_quart(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t = t / d - 1.0;
        -c * (t * t * t * t - 1.0) + b
    }
    pub fn in_out_quart(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * t * t * t * t + b;
        }
        t -= 2.0;
        -c / 2.0 * (t * t * t * t - 2.0) + b
    }
    pub fn in_quint(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        c * t * t * t * t * t + b
    }
    pub fn out_quint(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t = t / d - 1.0;
        c * (t * t * t * t * t + 1.0) + b
    }
    pub fn in_out_quint(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * t * t * t * t * t + b;
        }
        t -= 2.0;
        c / 2.0 * (t * t * t * t * t + 2.0) + b
    }
    pub fn in_sine(t: f64, b: f64, c: f64, d: f64) -> f64 {
        -c * cos(t / d * (PI / 2.0)) + c + b
    }
    pub fn out_sine(t: f64, b: f64, c: f64, d: f64) -> f64 {
        c * sin(t / d * (PI / 2.0)) + b
    }
    pub fn in_out_sine(t: f64, b: f64, c: f64, d: f64) -> f64 {
        -c / 2.0 * (cos(PI * t / d) - 1.0) + b
    }
    pub fn in_expo(t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == 0.0 {
            b
        } else {
            c * exp2(10.0 * (t / d - 1.0)) + b
        }
    }
    pub fn out_expo(t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == d {
            b + c
        } else {
            c * (-exp2(-10.0 * t / d) + 1.0) + b
        }
    }
    pub fn in_out_expo(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == 0.0 {
            return b;
        }
        if t == d {
            return b + c;
        }
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * exp2(10.0 * (t - 1.0)) + b;
        }
        t -= 1.0;
        c / 2.0 * (-exp2(-10.0 * t) + 2.0) + b
    }
    pub fn in_circ(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        -c * (sqrt(1.0 - t * t) - 1.0) + b
    }
    pub fn out_circ(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t = t / d - 1.0;
        c * sqrt(1.0 - t * t) + b
    }
    pub fn in_out_circ(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d / 2.0;
        if t < 1.0 {
            return -c / 2.0 * (sqrt(1.0 - t * t) - 1.0) + b;
        }
        t -= 2.0;
        c / 2.0 * (sqrt(1.0 - t * t) + 1.0) + b
    }
    pub fn in_elastic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == 0.0 {
            return b;
        }
        t /= d;
        if t == 1.0 {
            return b + c;
        }
        let p = d * 0.3;
        let a = c;
        let s = p / 4.0;
        t -= 1.0;
        -(a * exp2(10.0 * t) * sin((t * d - s) * (2.0 * PI) / p)) + b
    }
    pub fn out_elastic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == 0.0 {
            return b;
        }
        t /= d;
        if t == 1.0 {
            return b + c;
        }
        let p = d * 0.3;
        let a = c;
        let s = p / 4.0;
        a * exp2(-10.0 * t) * sin((t * d - s) * (2.0 * PI) / p) + c + b
    }
    pub fn in_out_elastic(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t == 0.0 {
            return b;
        }
        t /= d / 2.0;
        if t == 2.0 {
            return b + c;
        }
        let p = d * (0.3 * 1.5);
        let a = c;
        let s = p / 4.0;
        if t < 1.0 {
            t -= 1.0;
            return -0.5 * (a * exp2(10.0 * t) * sin((t * d - s) * (2.0 * PI) / p)) + b;
        }
        t -= 1.0;
        a * exp2(-10.0 * t) * sin((t * d - s) * (2.0 * PI) / p) * 0.5 + c + b
    }
    const OVERSHOOT: f64 = 1.70158;
    pub fn in_back(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        let s = OVERSHOOT;
        t /= d;
        c * t * t * ((s + 1.0) * t - s) + b
    }
    pub fn out_back(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        let s = OVERSHOOT;
        t = t / d - 1.0;
        c * (t * t * ((s + 1.0) * t + s) + 1.0) + b
    }
    pub fn in_out_back(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        let s = OVERSHOOT * 1.525;
        t /= d / 2.0;
        if t < 1.0 {
            return c / 2.0 * (t * t * ((s + 1.0) * t - s)) + b;
        }
        t -= 2.0;
        c / 2.0 * (t * t * ((s + 1.0) * t + s) + 2.0) + b
    }
    pub fn in_bounce(t: f64, b: f64, c: f64, d: f64) -> f64 {
        c - out_bounce(d - t, 0.0, c, d) + b
    }
    pub fn out_bounce(mut t: f64, b: f64, c: f64, d: f64) -> f64 {
        t /= d;
        if t < 1.0 / 2.75 {
            c * (7.5625 * t * t) + b
        } else if t < 2.0 / 2.75 {
            t -= 1.5 / 2.75;
            c * (7.5625 * t * t + 0.75) + b
        } else if t < 2.5 / 2.75 {
            t -= 2.25 / 2.75;
            c * (7.5625 * t * t + 0.9375) + b
        } else {
            t -= 2.625 / 2.75;
            c * (7.5625 * t * t + 0.984375) + b
        }
    }
    pub fn in_out_bounce(t: f64, b: f64, c: f64, d: f64) -> f64 {
        if t < d / 2.0 {
            in_bounce(t * 2.0, 0.0, c, d) * 0.5 + b
        } else {
            out_bounce(t * 2.0 - d, 0.0, c, d) * 0.5 + c * 0.5 + b
        }
    }
}

type Penner = fn(f64, f64, f64, f64) -> f64;

/// (name, engine function, Penner's original) for every Penner function.
fn pairs() -> Vec<(&'static str, F, Penner)> {
    vec![
        ("in_quad", ease::in_quad, penner::in_quad),
        ("out_quad", ease::out_quad, penner::out_quad),
        ("in_out_quad", ease::in_out_quad, penner::in_out_quad),
        ("in_cubic", ease::in_cubic, penner::in_cubic),
        ("out_cubic", ease::out_cubic, penner::out_cubic),
        ("in_out_cubic", ease::in_out_cubic, penner::in_out_cubic),
        ("in_quart", ease::in_quart, penner::in_quart),
        ("out_quart", ease::out_quart, penner::out_quart),
        ("in_out_quart", ease::in_out_quart, penner::in_out_quart),
        ("in_quint", ease::in_quint, penner::in_quint),
        ("out_quint", ease::out_quint, penner::out_quint),
        ("in_out_quint", ease::in_out_quint, penner::in_out_quint),
        ("in_sine", ease::in_sine, penner::in_sine),
        ("out_sine", ease::out_sine, penner::out_sine),
        ("in_out_sine", ease::in_out_sine, penner::in_out_sine),
        ("in_expo", ease::in_expo, penner::in_expo),
        ("out_expo", ease::out_expo, penner::out_expo),
        ("in_out_expo", ease::in_out_expo, penner::in_out_expo),
        ("in_circ", ease::in_circ, penner::in_circ),
        ("out_circ", ease::out_circ, penner::out_circ),
        ("in_out_circ", ease::in_out_circ, penner::in_out_circ),
        ("in_elastic", ease::in_elastic, penner::in_elastic),
        ("out_elastic", ease::out_elastic, penner::out_elastic),
        (
            "in_out_elastic",
            ease::in_out_elastic,
            penner::in_out_elastic,
        ),
        ("in_back", ease::in_back, penner::in_back),
        ("out_back", ease::out_back, penner::out_back),
        ("in_out_back", ease::in_out_back, penner::in_out_back),
        ("in_bounce", ease::in_bounce, penner::in_bounce),
        ("out_bounce", ease::out_bounce, penner::out_bounce),
        ("in_out_bounce", ease::in_out_bounce, penner::in_out_bounce),
    ]
}

/// Every engine easing function, by name.
fn all() -> Vec<(&'static str, F)> {
    let mut list: Vec<(&'static str, F)> = vec![
        ("linear", ease::linear),
        ("smoothstep", ease::smoothstep),
        ("smootherstep", ease::smootherstep),
    ];
    list.extend(pairs().into_iter().map(|(n, f, _)| (n, f)));
    list
}

fn sweep(n: u32) -> Vec<f64> {
    (0..n).map(|i| i as f64 / (n - 1) as f64).collect()
}

#[test]
fn every_penner_function_matches_his_original_with_b_0_c_1_d_1() {
    for (name, f, original) in pairs() {
        for t in sweep(1001) {
            let (got, want) = (f(t), original(t, 0.0, 1.0, 1.0));
            assert!(got.is_finite(), "{name}({t}) = {got}");
            assert!((got - want).abs() <= 1e-15, "{name}({t}): {got} vs {want}");
        }
    }
}

#[test]
fn every_function_starts_at_0_and_ends_at_1() {
    for (name, f) in all() {
        assert!(f(0.0).abs() <= 1e-15, "{name}(0) = {}", f(0.0));
        assert!((f(1.0) - 1.0).abs() <= 1e-15, "{name}(1) = {}", f(1.0));
    }
}

#[test]
fn out_is_in_mirrored() {
    let families = [
        (ease::in_quad as F, ease::out_quad as F),
        (ease::in_cubic, ease::out_cubic),
        (ease::in_quart, ease::out_quart),
        (ease::in_quint, ease::out_quint),
        (ease::in_sine, ease::out_sine),
        (ease::in_expo, ease::out_expo),
        (ease::in_circ, ease::out_circ),
        (ease::in_elastic, ease::out_elastic),
        (ease::in_back, ease::out_back),
        (ease::in_bounce, ease::out_bounce),
    ];
    for (i, (ease_in, ease_out)) in families.iter().enumerate() {
        for t in sweep(501) {
            let mirrored = 1.0 - ease_in(1.0 - t);
            assert!((ease_out(t) - mirrored).abs() <= 1e-12, "family {i}, t {t}");
        }
    }
}

#[test]
fn in_out_is_in_on_the_first_half_where_penner_builds_it_that_way() {
    let families = [
        (ease::in_quad as F, ease::in_out_quad as F),
        (ease::in_cubic, ease::in_out_cubic),
        (ease::in_quart, ease::in_out_quart),
        (ease::in_quint, ease::in_out_quint),
        (ease::in_sine, ease::in_out_sine),
        (ease::in_expo, ease::in_out_expo),
        (ease::in_circ, ease::in_out_circ),
        (ease::in_bounce, ease::in_out_bounce),
    ];
    for (i, (ease_in, in_out)) in families.iter().enumerate() {
        for t in sweep(501).into_iter().filter(|&t| t < 0.5) {
            assert!(
                (in_out(t) - ease_in(2.0 * t) / 2.0).abs() <= 1e-12,
                "family {i}, t {t}"
            );
        }
    }
}

#[test]
fn known_values() {
    assert_eq!(ease::linear(0.25), 0.25);
    assert_eq!(ease::in_quad(0.5), 0.25);
    assert_eq!(ease::out_quad(0.5), 0.75);
    assert_eq!(ease::in_out_quad(0.5), 0.5);
    assert_eq!(ease::in_cubic(0.5), 0.125);
    assert_eq!(ease::out_bounce(1.0), 1.0);
    assert_eq!(ease::smoothstep(0.5), 0.5);
    assert_eq!(ease::smoothstep(0.25), 0.15625);
    assert_eq!(ease::smootherstep(0.5), 0.5);
    assert_eq!(ease::smootherstep(0.25), 0.103515625);
}

#[test]
fn back_overshoots_and_elastic_oscillates() {
    assert!(sweep(1001).iter().any(|&t| ease::in_back(t) < 0.0));
    assert!(sweep(1001).iter().any(|&t| ease::out_back(t) > 1.0));
    assert!(sweep(1001).iter().any(|&t| ease::out_elastic(t) > 1.0));
}

/// Recorded from the native build on 2026-10-30; the Wasm run checks both builds agree.
#[test]
fn golden_hash_matches_on_every_target() {
    let ts = sweep(10_001);
    let mut outputs: Vec<f64> = Vec::new();
    for (_, f) in all() {
        outputs.extend(ts.iter().map(|&t| f(t)));
    }
    let actual = state_hash(&outputs);
    assert_eq!(actual, 0xe6b380a89b0e7f7b, "actual: {actual:#018x}");
}
