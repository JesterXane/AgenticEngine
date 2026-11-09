//! Actors: things that move and never end a move inside a solid (Thorson's actors).

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2};

use crate::aabb::{Aabb, Span};
use crate::solids::{SolidRef, Solids};

/// What stopped a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The solid met; when several are met at the same unit, the smallest (see [`SolidRef`]).
    pub solid: SolidRef,
}

/// A moving box, kept as a field of the game's own entity struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Actor {
    /// The box's smallest corner, in whole units.
    pub pos: IVec2,
    pub size: IVec2,
    /// Movement not yet taken, per axis, kept in `[0, 1)` by each move.
    pub remainder: Vec2,
    /// The layers this actor is on, for actor overlap queries ([`crate::ActorGrid`]).
    pub layer: u32,
    /// The solid layers that block this actor.
    pub mask: u32,
}

impl Actor {
    /// An actor with no remainder. Panics if `size` is negative.
    pub fn new(pos: IVec2, size: IVec2, layer: u32, mask: u32) -> Self {
        let _ = Aabb::new(pos, size);
        Actor {
            pos,
            size,
            remainder: Vec2::ZERO,
            layer,
            mask,
        }
    }

    pub fn aabb(&self) -> Aabb {
        Aabb {
            pos: self.pos,
            size: self.size,
        }
    }

    /// Moves `amount` units along x (see [`Actor::move_y`]).
    pub fn move_x(&mut self, amount: f64, solids: &Solids) -> Option<Hit> {
        self.move_axis(0, amount, solids)
    }

    /// Moves `amount` units along y. The amount is added to the remainder, whose whole part
    /// (by `floor`) is moved, so the remainder stays in `[0, 1)`. The move stops before the
    /// first unit that would overlap a solid on a layer in `mask`, and returns what it met.
    /// The remainder is left as it is on a hit, as in Thorson's article; the game may zero it.
    /// A move that would push the box past the i32 range stops at its end.
    pub fn move_y(&mut self, amount: f64, solids: &Solids) -> Option<Hit> {
        self.move_axis(1, amount, solids)
    }

    fn move_axis(&mut self, axis: usize, amount: f64, solids: &Solids) -> Option<Hit> {
        debug_assert!(amount.is_finite(), "a move must be finite: {amount}");
        let remainder = if axis == 0 {
            &mut self.remainder.x
        } else {
            &mut self.remainder.y
        };
        *remainder += amount;
        let units = remainder.floor();
        *remainder -= units;
        let (pos, size) = if axis == 0 {
            (self.pos.x as i64, self.size.x as i64)
        } else {
            (self.pos.y as i64, self.size.y as i64)
        };
        // `as` saturates, and NaN gives 0.
        let n = (units as i64).clamp(i32::MIN as i64 - pos, i32::MAX as i64 - size - pos);
        if n == 0 {
            return None;
        }
        let sign = n.signum();
        let span = Span::of(&self.aabb());
        let (moved, hit) = match solids.first_block(&span, axis, sign, n.abs(), self.mask) {
            Some((k, solid)) => ((k - 1) * sign, Some(Hit { solid })),
            None => (n, None),
        };
        let to = (pos + moved) as i32;
        if axis == 0 {
            self.pos.x = to;
        } else {
            self.pos.y = to;
        }
        hit
    }
}

impl StateHash for Actor {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.size.hash_state(hasher);
        self.remainder.hash_state(hasher);
        self.layer.hash_state(hasher);
        self.mask.hash_state(hasher);
    }
}
