//! 2D vectors for gameplay (`DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12
//! pathfinding", Nov 9): [`Vec2`] in f64 and [`IVec2`] in i32, shared by collision, behavior,
//! pathfinding and perception.
//!
//! Only exactly rounded operations are used (`+`, `-`, `*`, `/` and std's `sqrt`), so results
//! are the same on every target (`SPEC.md`, principle 5). Integer arithmetic is Rust's own:
//! it panics on overflow in debug builds and wraps in release builds.

use core::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

use crate::state_hash::{StateHash, StateHasher};

/// A 2D vector of f64.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

/// A 2D vector of i32, for positions and sizes in whole units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IVec2 {
    pub x: i32,
    pub y: i32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Vec2 { x, y }
    }

    pub fn dot(self, other: Vec2) -> f64 {
        self.x * other.x + self.y * other.y
    }

    pub fn length_squared(self) -> f64 {
        self.dot(self)
    }

    /// The length, through std's `sqrt` (correctly rounded).
    pub fn length(self) -> f64 {
        self.length_squared().sqrt()
    }

    /// This vector scaled to length 1, or zero when its length is zero (or not finite).
    pub fn normalized_or_zero(self) -> Vec2 {
        let length = self.length();
        if length > 0.0 && length.is_finite() {
            self / length
        } else {
            Vec2::ZERO
        }
    }
}

impl IVec2 {
    pub const ZERO: IVec2 = IVec2 { x: 0, y: 0 };

    pub const fn new(x: i32, y: i32) -> Self {
        IVec2 { x, y }
    }

    /// The same vector in f64, which holds every i32 exactly.
    pub fn as_vec2(self) -> Vec2 {
        Vec2::new(self.x as f64, self.y as f64)
    }
}

impl From<(f64, f64)> for Vec2 {
    fn from((x, y): (f64, f64)) -> Self {
        Vec2 { x, y }
    }
}

impl From<Vec2> for (f64, f64) {
    fn from(v: Vec2) -> Self {
        (v.x, v.y)
    }
}

impl From<[i32; 2]> for IVec2 {
    fn from([x, y]: [i32; 2]) -> Self {
        IVec2 { x, y }
    }
}

impl From<IVec2> for [i32; 2] {
    fn from(v: IVec2) -> Self {
        [v.x, v.y]
    }
}

macro_rules! vector_ops {
    ($v:ident, $s:ty) => {
        impl Add for $v {
            type Output = $v;
            fn add(self, o: $v) -> $v {
                $v {
                    x: self.x + o.x,
                    y: self.y + o.y,
                }
            }
        }

        impl Sub for $v {
            type Output = $v;
            fn sub(self, o: $v) -> $v {
                $v {
                    x: self.x - o.x,
                    y: self.y - o.y,
                }
            }
        }

        impl Neg for $v {
            type Output = $v;
            fn neg(self) -> $v {
                $v {
                    x: -self.x,
                    y: -self.y,
                }
            }
        }

        impl Mul<$s> for $v {
            type Output = $v;
            fn mul(self, s: $s) -> $v {
                $v {
                    x: self.x * s,
                    y: self.y * s,
                }
            }
        }

        impl AddAssign for $v {
            fn add_assign(&mut self, o: $v) {
                *self = *self + o;
            }
        }

        impl SubAssign for $v {
            fn sub_assign(&mut self, o: $v) {
                *self = *self - o;
            }
        }

        impl StateHash for $v {
            fn hash_state(&self, hasher: &mut StateHasher) {
                self.x.hash_state(hasher);
                self.y.hash_state(hasher);
            }
        }
    };
}

vector_ops!(Vec2, f64);
vector_ops!(IVec2, i32);

impl Div<f64> for Vec2 {
    type Output = Vec2;
    fn div(self, s: f64) -> Vec2 {
        Vec2 {
            x: self.x / s,
            y: self.y / s,
        }
    }
}
