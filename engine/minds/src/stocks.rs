//! A stock that regrows (`DECISIONS.md`, Nov 30, the wolf as a mind: "A stock that regrows").
//!
//! A world kind may hold a stock: `"stock": { "most": 6, "regrows_seconds": 7200 }`. Each thing of
//! that kind gets a [`Stock`], full at the start. An affordance that `"takes": 1` is possible only
//! while its target holds that much, and takes it when done. The stock regrows a unit every
//! `regrows_seconds`, continuously, up to its most (mine: worked out when read, never stepped).
//!
//! Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;

/// What a thing holds of its stock. A component.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stock {
    most: u32,
    regrows_seconds: f64,
    /// What it held at `at`.
    held: f64,
    at: f64,
}

impl Component for Stock {}

impl Stock {
    /// A stock full at game time `now`.
    pub fn full(most: u32, regrows_seconds: f64, now: f64) -> Stock {
        Stock {
            most,
            regrows_seconds,
            held: f64::from(most),
            at: now,
        }
    }

    /// What it holds at game time `now`.
    pub fn left(&self, now: f64) -> f32 {
        let grown = if self.regrows_seconds > 0.0 {
            (now - self.at).max(0.0) / self.regrows_seconds
        } else {
            0.0
        };
        (self.held + grown).min(f64::from(self.most)) as f32
    }

    /// Takes `units` at game time `now`, if it holds that many. Returns whether it did.
    pub fn take(&mut self, units: u32, now: f64) -> bool {
        let left = f64::from(self.left(now));
        if left + 1.0e-9 < f64::from(units) {
            return false;
        }
        self.held = left - f64::from(units);
        self.at = now;
        true
    }
}

/// An act that takes from a stock was done: [`act`](crate::decisions::act) sends this, and
/// [`take_stocks`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Took {
    /// What it was taken from.
    pub target: engine_ecs::entity::Entity,
    /// How much.
    pub units: u32,
}

/// Takes from each stock what the acts done this step took.
///
/// A game adds it to a step phase, in the decisions set, after `act`, **without tick rates**.
/// It needs the [`GameTime`](crate::feelings::GameTime) resource.
pub fn take_stocks(
    time: engine_ecs::schedule::Res<crate::feelings::GameTime>,
    mut took: engine_ecs::message::MessageReader<Took>,
    mut stocks: engine_ecs::query::Query<&mut Stock>,
) {
    let now = time.seconds;
    let taken: Vec<Took> = took.read().copied().collect();
    for done in taken {
        if let Some(stock) = stocks.get_mut(done.target) {
            stock.take(done.units, now);
        }
    }
}
