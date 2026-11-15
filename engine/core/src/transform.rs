//! 2D transforms. Coordinates are top-left origin with y down, so a positive rotation turns x
//! toward y: clockwise on screen.

use crate::math::{cos, sin};
use crate::timeline::Lerp;
use std::f64::consts::{PI, TAU};

/// A 2D affine map `[a, b, c, d, e, f]`: `x' = a·x + c·y + e`, `y' = b·x + d·y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub m: [f64; 6],
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    /// This map applied after `local`: a parent's map composed with a child's local map.
    pub fn then_local(self, local: Affine) -> Affine {
        let [a, b, c, d, e, f] = self.m;
        let [la, lb, lc, ld, le, lf] = local.m;
        Affine {
            m: [
                a * la + c * lb,
                b * la + d * lb,
                a * lc + c * ld,
                b * lc + d * ld,
                a * le + c * lf + e,
                b * le + d * lf + f,
            ],
        }
    }

    pub fn apply(self, (x, y): (f64, f64)) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.m;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

/// Translation, rotation (radians) and scale, applied as scale, then rotate, then translate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub translation: (f64, f64),
    pub rotation: f64,
    pub scale: (f64, f64),
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        translation: (0.0, 0.0),
        rotation: 0.0,
        scale: (1.0, 1.0),
    };

    /// A translation to (x, y).
    pub fn at(x: f64, y: f64) -> Self {
        Transform {
            translation: (x, y),
            ..Self::IDENTITY
        }
    }

    pub fn matrix(&self) -> Affine {
        let (cos, sin) = if self.rotation == 0.0 {
            (1.0, 0.0)
        } else {
            (cos(self.rotation), sin(self.rotation))
        };
        let (sx, sy) = self.scale;
        Affine {
            m: [
                sx * cos,
                sx * sin,
                -sy * sin,
                sy * cos,
                self.translation.0,
                self.translation.1,
            ],
        }
    }

    /// Blends translation and scale linearly and rotation the short way round; `t` of 0 and 1
    /// give `a` and `b` exactly. A scale whose sign changes between `a` and `b` (on either axis,
    /// on its own) is a flip and takes `b`'s at once, for any `t` above 0; a scale of 0 at
    /// either end still blends.
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        if t <= 0.0 {
            return *a;
        }
        if t >= 1.0 {
            return *b;
        }
        let mut turn = (b.rotation - a.rotation).rem_euclid(TAU);
        if turn > PI {
            turn -= TAU;
        }
        // A scale whose sign changes is a flip, which turns over at once: blended, it would
        // pass through 0 and draw the node edge on part way (`DECISIONS.md`, 2026-11-15,
        // "Track G, the animals' jitter").
        let scale = |a: f64, b: f64| {
            if a * b < 0.0 { b } else { f64::lerp(&a, &b, t) }
        };
        Transform {
            translation: <(f64, f64)>::lerp(&a.translation, &b.translation, t),
            rotation: a.rotation + turn * t,
            scale: (scale(a.scale.0, b.scale.0), scale(a.scale.1, b.scale.1)),
        }
    }
}

impl crate::state_hash::StateHash for Affine {
    fn hash_state(&self, hasher: &mut crate::state_hash::StateHasher) {
        self.m.hash_state(hasher);
    }
}

impl crate::state_hash::StateHash for Transform {
    fn hash_state(&self, hasher: &mut crate::state_hash::StateHasher) {
        self.translation.0.hash_state(hasher);
        self.translation.1.hash_state(hasher);
        self.rotation.hash_state(hasher);
        self.scale.0.hash_state(hasher);
        self.scale.1.hash_state(hasher);
    }
}
