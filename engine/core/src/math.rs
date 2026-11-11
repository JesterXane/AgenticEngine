//! Deterministic math functions for gameplay, in f64.
//!
//! Rust's own transcendental methods (`f64::sin`, `powf`, ...) are documented as varying "by
//! platform, Rust version", and on this engine's targets they differ between native and
//! WebAssembly builds (measured; `research_notes/Deterministic math/transcendentals.md`). These
//! functions call the `libm` crate instead, pinned to an exact version, which gives the same
//! bits on every target. `sqrt` uses std's, which Rust guarantees is correctly rounded.
//!
//! `fast_cos_sin` and `fast_atan2` port Box2D v3's approximations for hot loops
//! (https://github.com/erincatto/box2d, `src/math_functions.c`; Copyright 2023 Erin Catto,
//! MIT License), computed here in f64. They use only exactly specified operations.

use std::f64::consts::{FRAC_PI_2, PI};

/// Sine, in radians.
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// Cosine, in radians.
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// Tangent, in radians.
pub fn tan(x: f64) -> f64 {
    libm::tan(x)
}

/// Arcsine, in radians.
pub fn asin(x: f64) -> f64 {
    libm::asin(x)
}

/// Arccosine, in radians.
pub fn acos(x: f64) -> f64 {
    libm::acos(x)
}

/// Arctangent, in radians.
pub fn atan(x: f64) -> f64 {
    libm::atan(x)
}

/// The angle of the point `(x, y)`, in radians in `[-pi, pi]`.
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// e raised to `x`.
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}

/// 2 raised to `x`.
pub fn exp2(x: f64) -> f64 {
    libm::exp2(x)
}

/// e raised to `x`, minus 1, which keeps its digits near zero where `exp(x) - 1.0` loses them.
pub fn expm1(x: f64) -> f64 {
    libm::expm1(x)
}

/// Natural logarithm.
pub fn ln(x: f64) -> f64 {
    libm::log(x)
}

/// Base-2 logarithm.
pub fn log2(x: f64) -> f64 {
    libm::log2(x)
}

/// Base-10 logarithm.
pub fn log10(x: f64) -> f64 {
    libm::log10(x)
}

/// `x` raised to `y`.
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// Cube root, of a number of either sign.
pub fn cbrt(x: f64) -> f64 {
    libm::cbrt(x)
}

/// Square root, correctly rounded.
pub fn sqrt(x: f64) -> f64 {
    x.sqrt()
}

/// `radians` brought into `[-pi, pi]` (Box2D's `b2UnwindAngle`). Box2D's add-and-subtract of
/// 1.5 * 2^52 is round-to-nearest-even, written here as `round_ties_even`. Accurate for
/// `|radians| < 1e4`; inputs are clamped to `1e6` as in Box2D.
fn unwind_angle(radians: f64) -> f64 {
    let x = radians.clamp(-1.0e6, 1.0e6);
    let two_pi = 2.0 * PI;
    x - (x / two_pi).round_ties_even() * two_pi
}

/// `(cos, sin)` of `radians`, approximated (Box2D's `b2ComputeCosSin`) and normalized to unit
/// length. Error up to about 1.6e-3; keep `|radians| < 1e4`.
pub fn fast_cos_sin(radians: f64) -> (f64, f64) {
    let x = unwind_angle(radians);
    let pi2 = PI * PI;

    // Cosine needs the angle in [-pi/2, pi/2].
    let c = if x < -0.5 * PI {
        let y = x + PI;
        let y2 = y * y;
        -(pi2 - 4.0 * y2) / (pi2 + y2)
    } else if x > 0.5 * PI {
        let y = x - PI;
        let y2 = y * y;
        -(pi2 - 4.0 * y2) / (pi2 + y2)
    } else {
        let y2 = x * x;
        (pi2 - 4.0 * y2) / (pi2 + y2)
    };

    // Sine needs the angle in [0, pi].
    let s = if x < 0.0 {
        let y = x + PI;
        -16.0 * y * (PI - y) / (5.0 * pi2 - 4.0 * y * (PI - y))
    } else {
        16.0 * x * (PI - x) / (5.0 * pi2 - 4.0 * x * (PI - x))
    };

    let mag = sqrt(s * s + c * c);
    let inv_mag = if mag > 0.0 { 1.0 / mag } else { 0.0 };
    (c * inv_mag, s * inv_mag)
}

/// The angle of `(x, y)`, approximated (Box2D's `b2Atan2`, a minimax polynomial for atan on
/// [0, 1]). Error up to about 2.8e-5 rad. Returns 0 at the origin.
pub fn fast_atan2(y: f64, x: f64) -> f64 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let ax = x.abs();
    let ay = y.abs();
    let mx = ay.max(ax);
    let mn = ay.min(ax);
    let a = mn / mx;

    let s = a * a;
    let c = s * a;
    let q = s * s;
    let mut r = 0.024840285 * q + 0.18681418;
    let t = -0.094097948 * q - 0.33213072;
    r = r * s + t;
    r = r * c + a;

    if ay > ax {
        r = FRAC_PI_2 - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    if y < 0.0 {
        r = -r;
    }
    r
}
