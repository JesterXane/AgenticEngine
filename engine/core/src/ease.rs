//! Easing curves for `t` in `[0, 1]`, deterministic on every target.
//!
//! The `in_*`, `out_*` and `in_out_*` families are Robert Penner's Easing Equations v1.5
//! (https://robertpenner.com/easing/penner_easing_as1.txt), normalized from his
//! `(t, b, c, d)` form to start 0, change 1, duration 1. Elastic uses his default period
//! (0.3, or 0.45 for in-out) and amplitude (so its phase shift is period / 4); Back uses his
//! default overshoot 1.70158 (times 1.525 for in-out). Trig and powers of 2 come from
//! `crate::math`, so results match across targets.
//!
//! Copyright (c) 2001 Robert Penner. Used under the MIT License, one of the two licenses he
//! offers (MIT and 3-Clause BSD, https://robertpenner.com/easing_terms_of_use.html):
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this
//! software and associated documentation files (the "Software"), to deal in the Software
//! without restriction, including without limitation the rights to use, copy, modify, merge,
//! publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//! to whom the Software is furnished to do so, subject to the following conditions: The above
//! copyright notice and this permission notice shall be included in all copies or substantial
//! portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
//! EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
//! FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
//! HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
//! CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE
//! USE OR OTHER DEALINGS IN THE SOFTWARE.
//!
//! `smoothstep` is the cubic Hermite step 3t^2 - 2t^3; `smootherstep` is Ken Perlin's quintic
//! fade 6t^5 - 15t^4 + 10t^3 ("Improving Noise", SIGGRAPH 2002). Inputs outside [0, 1] are
//! not clamped.

use crate::math::{cos, exp2, sin, sqrt};
use std::f64::consts::PI;

const OVERSHOOT: f64 = 1.70158;

/// `t` unchanged.
pub fn linear(t: f64) -> f64 {
    t
}

/// 3t^2 - 2t^3: zero slope at both ends.
pub fn smoothstep(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// 6t^5 - 15t^4 + 10t^3: zero slope and curvature at both ends.
pub fn smootherstep(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

pub fn in_quad(t: f64) -> f64 {
    t * t
}

pub fn out_quad(t: f64) -> f64 {
    -t * (t - 2.0)
}

pub fn in_out_quad(t: f64) -> f64 {
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * t * t;
    }
    let t = t - 1.0;
    -0.5 * (t * (t - 2.0) - 1.0)
}

pub fn in_cubic(t: f64) -> f64 {
    t * t * t
}

pub fn out_cubic(t: f64) -> f64 {
    let t = t - 1.0;
    t * t * t + 1.0
}

pub fn in_out_cubic(t: f64) -> f64 {
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * t * t * t;
    }
    let t = t - 2.0;
    0.5 * (t * t * t + 2.0)
}

pub fn in_quart(t: f64) -> f64 {
    t * t * t * t
}

pub fn out_quart(t: f64) -> f64 {
    let t = t - 1.0;
    -(t * t * t * t - 1.0)
}

pub fn in_out_quart(t: f64) -> f64 {
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * t * t * t * t;
    }
    let t = t - 2.0;
    -0.5 * (t * t * t * t - 2.0)
}

pub fn in_quint(t: f64) -> f64 {
    t * t * t * t * t
}

pub fn out_quint(t: f64) -> f64 {
    let t = t - 1.0;
    t * t * t * t * t + 1.0
}

pub fn in_out_quint(t: f64) -> f64 {
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * t * t * t * t * t;
    }
    let t = t - 2.0;
    0.5 * (t * t * t * t * t + 2.0)
}

pub fn in_sine(t: f64) -> f64 {
    -cos(t * (PI / 2.0)) + 1.0
}

pub fn out_sine(t: f64) -> f64 {
    sin(t * (PI / 2.0))
}

pub fn in_out_sine(t: f64) -> f64 {
    -0.5 * (cos(PI * t) - 1.0)
}

pub fn in_expo(t: f64) -> f64 {
    if t == 0.0 {
        0.0
    } else {
        exp2(10.0 * (t - 1.0))
    }
}

pub fn out_expo(t: f64) -> f64 {
    if t == 1.0 {
        1.0
    } else {
        -exp2(-10.0 * t) + 1.0
    }
}

pub fn in_out_expo(t: f64) -> f64 {
    if t == 0.0 {
        return 0.0;
    }
    if t == 1.0 {
        return 1.0;
    }
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * exp2(10.0 * (t - 1.0));
    }
    let t = t - 1.0;
    0.5 * (-exp2(-10.0 * t) + 2.0)
}

pub fn in_circ(t: f64) -> f64 {
    -(sqrt(1.0 - t * t) - 1.0)
}

pub fn out_circ(t: f64) -> f64 {
    let t = t - 1.0;
    sqrt(1.0 - t * t)
}

pub fn in_out_circ(t: f64) -> f64 {
    let t = t * 2.0;
    if t < 1.0 {
        return -0.5 * (sqrt(1.0 - t * t) - 1.0);
    }
    let t = t - 2.0;
    0.5 * (sqrt(1.0 - t * t) + 1.0)
}

pub fn in_elastic(t: f64) -> f64 {
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let p = 0.3;
    let s = p / 4.0;
    let t = t - 1.0;
    -(exp2(10.0 * t) * sin((t - s) * (2.0 * PI) / p))
}

pub fn out_elastic(t: f64) -> f64 {
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let p = 0.3;
    let s = p / 4.0;
    exp2(-10.0 * t) * sin((t - s) * (2.0 * PI) / p) + 1.0
}

pub fn in_out_elastic(t: f64) -> f64 {
    if t == 0.0 || t == 1.0 {
        return t;
    }
    let p = 0.3 * 1.5;
    let s = p / 4.0;
    let t = t * 2.0;
    if t < 1.0 {
        let t = t - 1.0;
        return -0.5 * (exp2(10.0 * t) * sin((t - s) * (2.0 * PI) / p));
    }
    let t = t - 1.0;
    exp2(-10.0 * t) * sin((t - s) * (2.0 * PI) / p) * 0.5 + 1.0
}

pub fn in_back(t: f64) -> f64 {
    let s = OVERSHOOT;
    t * t * ((s + 1.0) * t - s)
}

pub fn out_back(t: f64) -> f64 {
    let s = OVERSHOOT;
    let t = t - 1.0;
    t * t * ((s + 1.0) * t + s) + 1.0
}

pub fn in_out_back(t: f64) -> f64 {
    let s = OVERSHOOT * 1.525;
    let t = t * 2.0;
    if t < 1.0 {
        return 0.5 * (t * t * ((s + 1.0) * t - s));
    }
    let t = t - 2.0;
    0.5 * (t * t * ((s + 1.0) * t + s) + 2.0)
}

pub fn in_bounce(t: f64) -> f64 {
    1.0 - out_bounce(1.0 - t)
}

pub fn out_bounce(t: f64) -> f64 {
    if t < 1.0 / 2.75 {
        7.5625 * t * t
    } else if t < 2.0 / 2.75 {
        let t = t - 1.5 / 2.75;
        7.5625 * t * t + 0.75
    } else if t < 2.5 / 2.75 {
        let t = t - 2.25 / 2.75;
        7.5625 * t * t + 0.9375
    } else {
        let t = t - 2.625 / 2.75;
        7.5625 * t * t + 0.984375
    }
}

pub fn in_out_bounce(t: f64) -> f64 {
    if t < 0.5 {
        in_bounce(t * 2.0) * 0.5
    } else {
        out_bounce(t * 2.0 - 1.0) * 0.5 + 0.5
    }
}

/// An easing function as plain data, so tweens can be stored, hashed and written in data
/// files. `Bezier` is CSS `cubic-bezier(x1, y1, x2, y2)` through [`CubicBezier`]; its solver is
/// built on each `apply`.
///
/// [`CubicBezier`]: crate::bezier::CubicBezier
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    Smoothstep,
    Smootherstep,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    InSine,
    OutSine,
    InOutSine,
    InExpo,
    OutExpo,
    InOutExpo,
    InCirc,
    OutCirc,
    InOutCirc,
    InElastic,
    OutElastic,
    InOutElastic,
    InBack,
    OutBack,
    InOutBack,
    InBounce,
    OutBounce,
    InOutBounce,
    Bezier { x1: f64, y1: f64, x2: f64, y2: f64 },
}

impl Ease {
    /// Every named function, in declaration order (all variants but `Bezier`).
    pub const FUNCTIONS: [Ease; 33] = [
        Ease::Linear,
        Ease::Smoothstep,
        Ease::Smootherstep,
        Ease::InQuad,
        Ease::OutQuad,
        Ease::InOutQuad,
        Ease::InCubic,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::InQuart,
        Ease::OutQuart,
        Ease::InOutQuart,
        Ease::InQuint,
        Ease::OutQuint,
        Ease::InOutQuint,
        Ease::InSine,
        Ease::OutSine,
        Ease::InOutSine,
        Ease::InExpo,
        Ease::OutExpo,
        Ease::InOutExpo,
        Ease::InCirc,
        Ease::OutCirc,
        Ease::InOutCirc,
        Ease::InElastic,
        Ease::OutElastic,
        Ease::InOutElastic,
        Ease::InBack,
        Ease::OutBack,
        Ease::InOutBack,
        Ease::InBounce,
        Ease::OutBounce,
        Ease::InOutBounce,
    ];

    /// The eased value at `t`.
    pub fn apply(self, t: f64) -> f64 {
        match self {
            Ease::Linear => linear(t),
            Ease::Smoothstep => smoothstep(t),
            Ease::Smootherstep => smootherstep(t),
            Ease::InQuad => in_quad(t),
            Ease::OutQuad => out_quad(t),
            Ease::InOutQuad => in_out_quad(t),
            Ease::InCubic => in_cubic(t),
            Ease::OutCubic => out_cubic(t),
            Ease::InOutCubic => in_out_cubic(t),
            Ease::InQuart => in_quart(t),
            Ease::OutQuart => out_quart(t),
            Ease::InOutQuart => in_out_quart(t),
            Ease::InQuint => in_quint(t),
            Ease::OutQuint => out_quint(t),
            Ease::InOutQuint => in_out_quint(t),
            Ease::InSine => in_sine(t),
            Ease::OutSine => out_sine(t),
            Ease::InOutSine => in_out_sine(t),
            Ease::InExpo => in_expo(t),
            Ease::OutExpo => out_expo(t),
            Ease::InOutExpo => in_out_expo(t),
            Ease::InCirc => in_circ(t),
            Ease::OutCirc => out_circ(t),
            Ease::InOutCirc => in_out_circ(t),
            Ease::InElastic => in_elastic(t),
            Ease::OutElastic => out_elastic(t),
            Ease::InOutElastic => in_out_elastic(t),
            Ease::InBack => in_back(t),
            Ease::OutBack => out_back(t),
            Ease::InOutBack => in_out_back(t),
            Ease::InBounce => in_bounce(t),
            Ease::OutBounce => out_bounce(t),
            Ease::InOutBounce => in_out_bounce(t),
            Ease::Bezier { x1, y1, x2, y2 } => {
                crate::bezier::CubicBezier::new(x1, y1, x2, y2).solve(t)
            }
        }
    }

    /// The variant's position in declaration order, which the state hash uses.
    fn ordinal(self) -> u32 {
        match Ease::FUNCTIONS.iter().position(|&e| e == self) {
            Some(i) => i as u32,
            None => Ease::FUNCTIONS.len() as u32,
        }
    }
}

impl crate::state_hash::StateHash for Ease {
    fn hash_state(&self, hasher: &mut crate::state_hash::StateHasher) {
        self.ordinal().hash_state(hasher);
        if let Ease::Bezier { x1, y1, x2, y2 } = *self {
            [x1, y1, x2, y2].hash_state(hasher);
        }
    }
}
