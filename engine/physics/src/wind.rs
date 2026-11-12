//! Wind: one wind for the whole field, as a function of the step number.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Track G, M13 wind and scent, and M13 as built"): an engine
//! helper computes the wind from settings (a prevailing direction, a speed range, how it
//! shifts), a seed and the step number, with no stored state. It holds a direction for a while
//! with a small drift, then swings to a new one over a few seconds. Every number is a setting,
//! and there are no gusts: the speed changes only with a swing. Consumers still get a vector
//! (Nov 9, "wind is a vector the game passes"): projectiles take it as the air's velocity, and
//! M13's scent is carried along it.
//!
//! [`WindSettings::at`] costs a few hashes and one cosine and sine whatever the step, so a HUD
//! can read the wind for any step, past or to come.
//!
//! The randomness is `engine_core::hash::hash3`, as [`crate::Spread`]'s is, and the angle goes
//! through `engine_core::math`, so the same settings, seed and step give the same wind on a
//! build every time.

use engine_core::hash::{hash3, to_unit_f64};
use engine_core::math;
use engine_core::vec::Vec2;

/// How a place's wind behaves. The game owns it and passes it in.
///
/// Time is in simulation steps. A wind keeps to a cycle of one swing and one hold; the hold's
/// length varies between `min_hold` and `max_hold` because each swing starts at a hashed moment
/// within its cycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindSettings {
    /// The prevailing direction the wind blows toward, as an angle in radians from +x toward
    /// +y on the plane.
    pub prevailing: f64,
    /// How far either side of the prevailing direction a hold may sit, in radians. 0 keeps the
    /// wind on the prevailing direction; `PI` lets it sit anywhere.
    pub spread: f64,
    /// The slowest a hold may blow, in world units per second. 0 allows still air.
    pub min_speed: f64,
    /// The fastest a hold may blow. Not below `min_speed`.
    pub max_speed: f64,
    /// The shortest a direction is held, in steps.
    pub min_hold: u32,
    /// The longest a direction is held, in steps. Not below `min_hold`.
    pub max_hold: u32,
    /// How many steps a swing from one hold to the next takes. 0 changes the wind at once.
    pub swing: u32,
    /// The most the small drift turns the wind either side of where it would point, in
    /// radians. 0 is no drift.
    pub drift: f64,
    /// How many steps the drift takes from one of its points to the next. 0 is no drift.
    pub drift_period: u32,
}

/// The wind at one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    /// The air's velocity on the plane, in world units per second: `direction * speed`. This
    /// is the vector projectiles and scent take.
    pub velocity: Vec2,
    /// The unit direction it blows toward. Still air keeps a direction.
    pub direction: Vec2,
    /// World units per second.
    pub speed: f64,
    /// `direction` as an angle in radians from +x toward +y. It is not wrapped: it stays
    /// within `spread + drift` of the settings' `prevailing`.
    pub angle: f64,
    /// Whether the wind is swinging from one hold to the next on this step.
    pub swinging: bool,
}

/// What each hash is for (its second input).
const DIRECTION: u32 = 0;
const SPEED: u32 = 1;
const WAIT: u32 = 2;
const DRIFT: u32 = 3;

/// Smoothstep: 0 at 0, 1 at 1, level at both ends, and never steeper than 1.5.
fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

impl WindSettings {
    /// One hold's direction, as an angle off the prevailing one, and its speed.
    fn hold(&self, index: u32, seed: u64) -> (f64, f64) {
        let side = 2.0 * to_unit_f64(hash3(index, DIRECTION, 0, seed)) - 1.0;
        let share = to_unit_f64(hash3(index, SPEED, 0, seed));
        (
            self.spread * side,
            self.min_speed + (self.max_speed - self.min_speed) * share,
        )
    }

    /// The drift at `step`, from -1 to 1: hashed points every `drift_period` steps, eased
    /// between.
    fn drift_at(&self, step: u32, seed: u64) -> f64 {
        let point = step / self.drift_period;
        let between = (step % self.drift_period) as f64 / self.drift_period as f64;
        let value = |k: u32| 2.0 * to_unit_f64(hash3(k, DRIFT, 0, seed)) - 1.0;
        let (from, to) = (value(point), value(point.wrapping_add(1)));
        from + (to - from) * ease(between)
    }

    /// The wind at `step` under `seed`.
    ///
    /// Time runs in cycles of `swing + (min_hold + max_hold) / 2` steps. In each cycle the
    /// wind waits a hashed number of steps, from 0 to `(max_hold - min_hold) / 2`, then swings
    /// over `swing` steps to that cycle's hold, eased at both ends. So a hold lasts from
    /// `min_hold` to `max_hold` steps, and the cycle a step falls in is found by one division.
    pub fn at(&self, step: u32, seed: u64) -> Wind {
        debug_assert!(
            self.min_speed <= self.max_speed && self.min_hold <= self.max_hold,
            "a wind's ranges must run from least to most: {self:?}"
        );
        let swing = self.swing as u64;
        let middle = (self.min_hold as u64 + self.max_hold as u64) / 2;
        let slack = (self.max_hold.saturating_sub(self.min_hold) / 2) as u64;
        let period = (swing + middle).max(1);
        let cycle = (step as u64 / period) as u32;
        let into = step as u64 % period;
        let wait = hash3(cycle, WAIT, 0, seed) % (slack + 1);

        let before = self.hold(cycle.wrapping_sub(1), seed);
        let after = self.hold(cycle, seed);
        let (offset, speed, swinging) = if into < wait {
            (before.0, before.1, false)
        } else if into < wait + swing {
            let t = ease((into - wait) as f64 / swing as f64);
            (
                before.0 + (after.0 - before.0) * t,
                before.1 + (after.1 - before.1) * t,
                true,
            )
        } else {
            (after.0, after.1, false)
        };

        let mut angle = self.prevailing + offset;
        if self.drift != 0.0 && self.drift_period > 0 {
            angle += self.drift * self.drift_at(step, seed);
        }
        let direction = Vec2::new(math::cos(angle), math::sin(angle));
        Wind {
            velocity: direction * speed,
            direction,
            speed,
            angle,
            swinging,
        }
    }

    /// The wind's vector at `step`: [`Wind::velocity`], for callers that want nothing else.
    pub fn vector(&self, step: u32, seed: u64) -> Vec2 {
        self.at(step, seed).velocity
    }
}
