//! A clock with real and scaled time (`DECISIONS.md`, "Timelines and tweens"), generalizing
//! Meat Grinder's death clock (`death.js` `updateDeath`), whose animation runs slowly for the
//! first moments after a hit.
//!
//! - **Base scale:** scaled time runs at `scale()` times real time: 1 normally, below 1 for
//!   slow motion, 0 to pause.
//! - **Hit-stops:** `hit_stop(duration, scale)` queues a stretch of `duration` real seconds at
//!   `scale`, replacing the base scale while it lasts (my judgment). Queued stops run back to
//!   back.
//! - **Exact splitting:** a step crossing a stop's end is split there, so the result doesn't
//!   depend on the step size beyond rounding.
//! - [`ScaledClock::real_until`] says how many real seconds until scaled time reaches a value,
//!   assuming nothing else is queued or changed, like Meat Grinder's `realAfter`.

use crate::state_hash::{StateHash, StateHasher};
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
struct HitStop {
    /// Real seconds left.
    remaining: f64,
    scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScaledClock {
    real: f64,
    scaled: f64,
    scale: f64,
    stops: VecDeque<HitStop>,
}

impl Default for ScaledClock {
    fn default() -> Self {
        ScaledClock {
            real: 0.0,
            scaled: 0.0,
            scale: 1.0,
            stops: VecDeque::new(),
        }
    }
}

fn check(value: f64, what: &str) {
    assert!(
        value >= 0.0 && value.is_finite(),
        "{what} must be 0 or more and finite, got {value}"
    );
}

impl ScaledClock {
    /// Both times at 0, scale 1.
    pub fn new() -> Self {
        Self::default()
    }

    /// The base time scale (0 or more).
    pub fn set_scale(&mut self, scale: f64) {
        check(scale, "a time scale");
        self.scale = scale;
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Queues `duration` real seconds at `scale`.
    pub fn hit_stop(&mut self, duration: f64, scale: f64) {
        check(duration, "a hit-stop's duration");
        check(scale, "a hit-stop's scale");
        if duration > 0.0 {
            self.stops.push_back(HitStop {
                remaining: duration,
                scale,
            });
        }
    }

    pub fn in_hit_stop(&self) -> bool {
        !self.stops.is_empty()
    }

    /// Moves on by `real_dt` real seconds (0 or more) and returns the scaled seconds that
    /// passed.
    pub fn advance(&mut self, real_dt: f64) -> f64 {
        check(real_dt, "a step");
        let mut left = real_dt;
        let mut scaled_dt = 0.0;
        while left > 0.0 {
            let Some(stop) = self.stops.front_mut() else {
                scaled_dt += left * self.scale;
                break;
            };
            let used = left.min(stop.remaining);
            scaled_dt += used * stop.scale;
            stop.remaining -= used;
            left -= used;
            if stop.remaining <= 0.0 {
                self.stops.pop_front();
            }
        }
        self.real += real_dt;
        self.scaled += scaled_dt;
        scaled_dt
    }

    /// Real seconds since the start.
    pub fn real(&self) -> f64 {
        self.real
    }

    /// Scaled seconds since the start.
    pub fn scaled(&self) -> f64 {
        self.scaled
    }

    /// Real seconds from now until scaled time reaches `target`, if nothing changes: 0 if it
    /// already has, `None` if it never will (paused).
    pub fn real_until(&self, target: f64) -> Option<f64> {
        let mut need = target - self.scaled;
        if need <= 0.0 {
            return Some(0.0);
        }
        let mut real = 0.0;
        for stop in &self.stops {
            let gained = stop.remaining * stop.scale;
            if gained >= need {
                return Some(real + need / stop.scale);
            }
            need -= gained;
            real += stop.remaining;
        }
        if self.scale > 0.0 {
            Some(real + need / self.scale)
        } else {
            None
        }
    }
}

impl StateHash for ScaledClock {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.real.hash_state(hasher);
        self.scaled.hash_state(hasher);
        self.scale.hash_state(hasher);
        (self.stops.len() as u64).hash_state(hasher);
        for stop in &self.stops {
            stop.remaining.hash_state(hasher);
            stop.scale.hash_state(hasher);
        }
    }
}
