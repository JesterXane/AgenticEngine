//! Axis-aligned boxes in whole units.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;

/// A box from `pos` (its smallest corner) spanning `size`, in the game's units. Two boxes
/// overlap only when they share area: touching edges don't count (Meat Grinder's `overlaps`).
/// `pos + size` must fit in i32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aabb {
    pub pos: IVec2,
    pub size: IVec2,
}

impl Aabb {
    /// Panics if either side of `size` is negative.
    pub fn new(pos: IVec2, size: IVec2) -> Self {
        assert!(
            size.x >= 0 && size.y >= 0,
            "an Aabb can't have a negative size: {size:?}"
        );
        Aabb { pos, size }
    }

    /// The far corner, `pos + size`.
    pub fn max(&self) -> IVec2 {
        self.pos + self.size
    }

    /// The same box moved by `by`.
    pub fn shifted(&self, by: IVec2) -> Aabb {
        Aabb {
            pos: self.pos + by,
            size: self.size,
        }
    }

    /// The hitbox: this box with each side moved in by `per_side` units for its axis, so it
    /// stays centred (Meat Grinder's `hitbox`, with the shrink in whole units as the game
    /// gives it). Panics if an amount is negative or more than half the size on its axis.
    pub fn shrunk(&self, per_side: IVec2) -> Aabb {
        let fits = |s: i32, size: i32| s >= 0 && s as i64 * 2 <= size as i64;
        assert!(
            fits(per_side.x, self.size.x) && fits(per_side.y, self.size.y),
            "a shrink must be 0 to half the size per axis: {per_side:?} on {:?}",
            self.size
        );
        Aabb {
            pos: self.pos + per_side,
            size: self.size - per_side * 2,
        }
    }

    /// Whether the two boxes share area. A zero-size box overlaps a box it lies strictly
    /// inside.
    pub fn overlaps(&self, other: &Aabb) -> bool {
        Span::of(self).overlaps(&Span::of(other))
    }
}

impl StateHash for Aabb {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.size.hash_state(hasher);
    }
}

/// A box as i64 edges `[x0, x1) x [y0, y1)`, so sums never overflow and the outside of a map
/// can be written as half-planes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

/// Far enough out to stand for infinity, with room to add any i32 without overflow.
pub(crate) const FAR: i64 = 1 << 40;

impl Span {
    pub fn of(a: &Aabb) -> Span {
        let (x0, y0) = (a.pos.x as i64, a.pos.y as i64);
        Span {
            x0,
            y0,
            x1: x0 + a.size.x as i64,
            y1: y0 + a.size.y as i64,
        }
    }

    pub fn overlaps(&self, o: &Span) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }

    /// The smallest span holding both.
    pub fn union(&self, o: &Span) -> Span {
        Span {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    /// Moved by `d` units along `axis` (0 is x, 1 is y).
    pub fn shifted(&self, axis: usize, d: i64) -> Span {
        let mut s = *self;
        if axis == 0 {
            s.x0 += d;
            s.x1 += d;
        } else {
            s.y0 += d;
            s.y1 += d;
        }
        s
    }

    /// The first `k` in `1..=n` at which `self`, moved `k * sign` along `axis`, overlaps
    /// `solid`, if any. Overlap along the axis holds on an open interval of shifts, so this is
    /// the interval's first whole value, clipped to the move.
    pub fn first_overlap(&self, solid: &Span, axis: usize, sign: i64, n: i64) -> Option<i64> {
        let (a0, a1, s0, s1, b0, b1, t0, t1) = if axis == 0 {
            (
                self.x0, self.x1, solid.x0, solid.x1, self.y0, self.y1, solid.y0, solid.y1,
            )
        } else {
            (
                self.y0, self.y1, solid.y0, solid.y1, self.x0, self.x1, solid.x0, solid.x1,
            )
        };
        // The other axis must overlap already, since it doesn't change.
        if !(b0 < t1 && t0 < b1) {
            return None;
        }
        // Mirror a move toward smaller values into one toward larger values.
        let (a0, a1, s0, s1) = if sign > 0 {
            (a0, a1, s0, s1)
        } else {
            (-a1, -a0, -s1, -s0)
        };
        // Moved by k: s0 < a1 + k and a0 + k < s1.
        let lo = (s0 - a1 + 1).max(1);
        let hi = (s1 - a0 - 1).min(n);
        (lo <= hi).then_some(lo)
    }
}
