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

/// Whether a move of no whole unit toward a solid the box already touches counts as a hit
/// ([`Actor::move_x_with`], [`Actor::move_y_with`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touch {
    /// No: Thorson's move, which tests only the whole units it moves. A box pressing into a
    /// wall by part of a unit a step meets it only on the steps its remainder rolls over a whole
    /// unit, which, the remainder being kept in `[0, 1)`, is now and then for a right or far
    /// wall and every step for a left or near one.
    Ignored,
    /// Yes, the default and [`Actor::move_x`] and [`Actor::move_y`]'s (the owner's answer,
    /// `DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"): the solid met one unit that
    /// way is the hit, and the box stays where it is, its remainder left to the game as on any
    /// hit. Touching and pressing in is then a hit on every side, every step.
    #[default]
    Hits,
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
        self.move_axis(0, amount, solids, Touch::Hits)
    }

    /// Moves `amount` units along y. The amount is added to the remainder, whose whole part
    /// (by `floor`) is moved, so the remainder stays in `[0, 1)`. The move stops before the
    /// first unit that would overlap a solid on a layer in `mask`, and returns what it met.
    /// The remainder is left as it is on a hit, as in Thorson's article; the game may zero it.
    /// A move of no whole unit toward a solid the box already touches is a hit on it too
    /// ([`Touch::Hits`]; [`Actor::move_y_with`] with [`Touch::Ignored`] is Thorson's move).
    /// A move that would push the box past the i32 range stops at its end.
    pub fn move_y(&mut self, amount: f64, solids: &Solids) -> Option<Hit> {
        self.move_axis(1, amount, solids, Touch::Hits)
    }

    /// [`Actor::move_x`], with `touch` saying whether a move of no whole unit toward a solid the
    /// box touches is a hit (see [`Touch`]).
    pub fn move_x_with(&mut self, amount: f64, solids: &Solids, touch: Touch) -> Option<Hit> {
        self.move_axis(0, amount, solids, touch)
    }

    /// [`Actor::move_y`], with `touch` saying whether a move of no whole unit toward a solid the
    /// box touches is a hit (see [`Touch`]).
    pub fn move_y_with(&mut self, amount: f64, solids: &Solids, touch: Touch) -> Option<Hit> {
        self.move_axis(1, amount, solids, touch)
    }

    fn move_axis(
        &mut self,
        axis: usize,
        amount: f64,
        solids: &Solids,
        touch: Touch,
    ) -> Option<Hit> {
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
        let span = Span::of(&self.aabb());
        if touch == Touch::Hits && units == 0.0 && amount != 0.0 {
            let sign = if amount > 0.0 { 1 } else { -1 };
            return solids
                .first_block(&span, axis, sign, 1, self.mask)
                .map(|(_, solid)| Hit { solid });
        }
        if n == 0 {
            return None;
        }
        let sign = n.signum();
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
