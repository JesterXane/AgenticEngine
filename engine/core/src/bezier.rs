//! CSS-style cubic-bezier timing curves: the curve from (0, 0) to (1, 1) with control points
//! (x1, y1) and (x2, y2), solved for y at a given x. Deterministic on every target: only
//! additions, multiplications, divisions and comparisons.
//!
//! Ported from WebKit's `UnitBezier` (Source/WebCore/platform/graphics/UnitBezier.h): a
//! spline-sampled first guess, up to 4 Newton iterations, then bisection. Its midpoint step
//! `std::midpoint` is written as `(t0 + t1) * 0.5`.
//!
//! Copyright (C) 2008 Apple Inc. All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without modification, are
//! permitted provided that the following conditions are met:
//! 1. Redistributions of source code must retain the above copyright notice, this list of
//!    conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright notice, this list of
//!    conditions and the following disclaimer in the documentation and/or other materials
//!    provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY APPLE INC. ``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES,
//! INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A
//! PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL APPLE INC. OR CONTRIBUTORS BE LIABLE
//! FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
//! (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
//! DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//! WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING
//! IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH
//! DAMAGE.

const SPLINE_SAMPLES: usize = 11;
const BEZIER_EPSILON: f64 = 1e-7;
const BISECTION_EPSILON: f64 = 1e-10;
const MAX_NEWTON_ITERATIONS: usize = 4;

/// A cubic-bezier timing curve, like CSS `cubic-bezier(x1, y1, x2, y2)`.
#[derive(Clone, Debug, PartialEq)]
pub struct CubicBezier {
    ax: f64,
    bx: f64,
    cx: f64,
    ay: f64,
    by: f64,
    cy: f64,
    start_gradient: f64,
    end_gradient: f64,
    spline_samples: [f64; SPLINE_SAMPLES],
}

impl CubicBezier {
    /// The curve with control points `(x1, y1)` and `(x2, y2)`; `x1` and `x2` should be in
    /// [0, 1] so that x increases along the curve, as CSS requires.
    pub fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        // Polynomial coefficients; the implicit end points are (0, 0) and (1, 1).
        let cx = 3.0 * x1;
        let bx = 3.0 * (x2 - x1) - cx;
        let ax = 1.0 - cx - bx;
        let cy = 3.0 * y1;
        let by = 3.0 * (y2 - y1) - cy;
        let ay = 1.0 - cy - by;

        // End gradients extend the curve outside [0, 1]. When the nearest control point
        // coincides horizontally with the end point but not vertically, the true gradient is
        // infinite; WebKit uses 0 then.
        let start_gradient = if x1 > 0.0 {
            y1 / x1
        } else if y1 == 0.0 && x2 > 0.0 {
            y2 / x2
        } else if y1 == 0.0 && y2 == 0.0 {
            1.0
        } else {
            0.0
        };
        let end_gradient = if x2 < 1.0 {
            (y2 - 1.0) / (x2 - 1.0)
        } else if y2 == 1.0 && x1 < 1.0 {
            (y1 - 1.0) / (x1 - 1.0)
        } else if y2 == 1.0 && y1 == 1.0 {
            1.0
        } else {
            0.0
        };

        let mut curve = CubicBezier {
            ax,
            bx,
            cx,
            ay,
            by,
            cy,
            start_gradient,
            end_gradient,
            spline_samples: [0.0; SPLINE_SAMPLES],
        };
        let delta_t = 1.0 / (SPLINE_SAMPLES - 1) as f64;
        for i in 0..SPLINE_SAMPLES {
            curve.spline_samples[i] = curve.sample_x(i as f64 * delta_t);
        }
        curve
    }

    /// y at `x`, solved to WebKit's default tolerance (1e-7).
    pub fn solve(&self, x: f64) -> f64 {
        self.solve_with_epsilon(x, BEZIER_EPSILON)
    }

    /// y at `x`, with the curve parameter solved to within `epsilon` in x. Outside [0, 1] the
    /// curve continues along its end gradients.
    pub fn solve_with_epsilon(&self, x: f64, epsilon: f64) -> f64 {
        if x < 0.0 {
            return 0.0 + self.start_gradient * x;
        }
        if x > 1.0 {
            return 1.0 + self.end_gradient * (x - 1.0);
        }
        self.sample_y(self.solve_t(x, epsilon))
    }

    fn sample_x(&self, t: f64) -> f64 {
        ((self.ax * t + self.bx) * t + self.cx) * t
    }

    fn sample_y(&self, t: f64) -> f64 {
        ((self.ay * t + self.by) * t + self.cy) * t
    }

    fn sample_derivative_x(&self, t: f64) -> f64 {
        (3.0 * self.ax * t + 2.0 * self.bx) * t + self.cx
    }

    /// The curve parameter t whose x is `x`.
    fn solve_t(&self, x: f64, epsilon: f64) -> f64 {
        let mut t0 = 0.0;
        let mut t1 = 0.0;
        let mut t2 = x;
        let mut x2 = 0.0;

        // Linear interpolation of the sampled spline for the first guess.
        let delta_t = 1.0 / (SPLINE_SAMPLES - 1) as f64;
        for i in 1..SPLINE_SAMPLES {
            if x <= self.spline_samples[i] {
                t1 = delta_t * i as f64;
                t0 = t1 - delta_t;
                t2 = t0
                    + (t1 - t0) * (x - self.spline_samples[i - 1])
                        / (self.spline_samples[i] - self.spline_samples[i - 1]);
                break;
            }
        }

        // A few Newton iterations, normally enough.
        let newton_epsilon = BEZIER_EPSILON.min(epsilon);
        for _ in 0..MAX_NEWTON_ITERATIONS {
            x2 = self.sample_x(t2) - x;
            if x2.abs() < newton_epsilon {
                return t2;
            }
            let d2 = self.sample_derivative_x(t2);
            if d2.abs() < BEZIER_EPSILON {
                break;
            }
            t2 -= x2 / d2;
        }
        if x2.abs() < epsilon {
            return t2;
        }

        // Bisection for reliability.
        let bisection_epsilon = BISECTION_EPSILON.max(epsilon);
        while t0 < t1 {
            x2 = self.sample_x(t2);
            if (x2 - x).abs() < bisection_epsilon {
                return t2;
            }
            if x > x2 {
                t0 = t2;
            } else {
                t1 = t2;
            }
            t2 = (t0 + t1) * 0.5;
        }
        t2
    }
}
