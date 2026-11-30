//! Moving solids (track B3a; `DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"):
//! Thorson's model, as the rest of the physics follows it. A box moves by whole units, along x
//! and then along y. While it moves it blocks nothing, and for each actor, in order:
//!
//! - one its new place overlaps is pushed clear, through its own collision; if a solid stops the
//!   push, the actor is [`Squish`]ed and left where it was stopped, overlapping, for the game to
//!   decide (the owner's answer: a callback, the game decides);
//! - one standing on it (its feet on the box's top, across it, on a layer the actor collides with)
//!   is a rider, carried by the same amount through its own collision (position delta, the owner's
//!   answer); a rider stopped by a wall stays against it.
//!
//! A one-way box (B2a) carries its riders and lifts what is above it, but pushes nothing sideways
//! or down. The order (x then y; actors in the order given) and the one-way rule are mine.

use engine_core::vec::IVec2;

use crate::actor::{Actor, Touch};
use crate::solids::{SolidHandle, Solids};

/// An actor a moving solid couldn't push clear: its index among the actors given, and the solid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Squish {
    pub actor: usize,
    pub solid: SolidHandle,
}

impl Solids {
    /// Moves box `handle` by `by` units, pushing and carrying `actors` (see the module). A disabled
    /// box moves alone; a stale handle is an error (a panic in debug builds) and moves nothing.
    pub fn move_solid(
        &mut self,
        handle: SolidHandle,
        by: IVec2,
        actors: &mut [&mut Actor],
    ) -> Vec<Squish> {
        let mut squished = Vec::new();
        let Some(start) = self.box_of(handle).map(|b| b.aabb) else {
            debug_assert!(false, "a stale solid handle: {handle:?}");
            return squished;
        };
        if !self.is_enabled(handle) {
            self.move_box(handle, start.shifted(by));
            return squished;
        }
        for (axis, amount) in [(0, by.x), (1, by.y)] {
            self.move_solid_axis(handle, axis, amount, actors, &mut squished);
        }
        squished
    }

    fn move_solid_axis(
        &mut self,
        handle: SolidHandle,
        axis: usize,
        amount: i32,
        actors: &mut [&mut Actor],
        squished: &mut Vec<Squish>,
    ) {
        if amount == 0 {
            return;
        }
        let Some(solid) = self.box_of(handle).copied() else {
            return;
        };
        let one_way = self.is_one_way(handle);
        let old = solid.aabb;
        let step = if axis == 0 {
            IVec2::new(amount, 0)
        } else {
            IVec2::new(0, amount)
        };
        let new = old.shifted(step);
        let (o0, o1) = (old.pos, old.pos + old.size);
        let (n0, n1) = (new.pos, new.pos + new.size);
        // Riders, found before anything moves.
        let riding: Vec<bool> = actors
            .iter()
            .map(|a| {
                let (a0, a1) = (a.pos, a.pos + a.size);
                a.mask & solid.layer != 0 && a1.y == o0.y && a0.x < o1.x && o0.x < a1.x
            })
            .collect();
        self.set_enabled(handle, false);
        self.move_box(handle, new);
        for (i, a) in actors.iter_mut().enumerate() {
            let (a0, a1) = (a.pos, a.pos + a.size);
            let overlaps = a.mask & solid.layer != 0
                && a0.x < n1.x
                && n0.x < a1.x
                && a0.y < n1.y
                && n0.y < a1.y;
            // A one-way box lifts only what was above its top.
            let pushes = overlaps && (!one_way || (axis == 1 && amount < 0 && a1.y <= o0.y));
            if pushes {
                let push = match (axis, amount > 0) {
                    (0, true) => n1.x - a0.x,
                    (0, false) => n0.x - a1.x,
                    (_, true) => n1.y - a0.y,
                    (_, false) => n0.y - a1.y,
                };
                let hit = if axis == 0 {
                    a.move_x_with(f64::from(push), self, Touch::Ignored)
                } else {
                    a.move_y_with(f64::from(push), self, Touch::Ignored)
                };
                if hit.is_some() {
                    squished.push(Squish {
                        actor: i,
                        solid: handle,
                    });
                }
            } else if riding[i] {
                let by = f64::from(amount);
                if axis == 0 {
                    a.move_x_with(by, self, Touch::Ignored);
                } else {
                    a.move_y_with(by, self, Touch::Ignored);
                }
            }
        }
        self.set_enabled(handle, true);
    }
}
