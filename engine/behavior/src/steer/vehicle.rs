//! The vehicle (M13-Q9 A) and the priority budget (M13-Q7 C).
//!
//! The vehicle is Reynolds' "simple vehicle model" (\[P2\] in the design document: Craig
//! Reynolds, "Steering Behaviors For Autonomous Characters", GDC 1999,
//! <https://www.red3d.com/cwr/steer/gdc99/>): a point mass with a velocity, a `max_force` and a
//! `max_speed`, stepped by forward Euler as
//! `steering_force = truncate(steering_direction, max_force)`,
//! `acceleration = steering_force / mass`,
//! `velocity = truncate(velocity + acceleration, max_speed)`.
//! The paper counts in frames. Here time is in seconds and the mass is 1, so a step of `dt`
//! may change the velocity by at most `max_force × dt`.

use core::f64::consts::PI;

use engine_core::math::{cos, sin};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

/// `v`, shortened to length `max` if it is longer.
pub fn truncate(v: Vec2, max: f64) -> Vec2 {
    let length = v.length();
    if length <= max {
        v
    } else if max > 0.0 {
        v / length * max
    } else {
        Vec2::ZERO
    }
}

/// How a vehicle's heading follows its velocity ([`Vehicle::steer_with`]). Not part of the
/// vehicle, so not in its hash: a game keeps it with its other per-kind settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadingSettings {
    /// The heading follows the velocity only at this speed or faster, in world units per
    /// second; slower, it holds. 0 follows any velocity that isn't zero.
    pub min_speed: f64,
    /// The most the heading turns in a second, in radians. Infinite turns it at once; 0 never.
    pub turn_rate: f64,
}

impl HeadingSettings {
    /// The heading follows any velocity that isn't zero, at once: [`Vehicle::steer`]'s, and
    /// the behaviour before the jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the
    /// animals' jitter").
    pub const FREE: HeadingSettings = HeadingSettings {
        min_speed: 0.0,
        turn_rate: f64::INFINITY,
    };
}

impl Default for HeadingSettings {
    fn default() -> Self {
        Self::FREE
    }
}

/// The unit vector `from`, turned toward the unit vector `to` by at most `most` radians, the
/// short way round, or toward `from`'s quarter turn from x to y when `to` is straight behind.
/// `to` itself when it is within `most`, when `most` is half a turn or more (or not a number),
/// or when `from` is zero. `from` when `most` isn't above 0.
fn turn_toward(from: Vec2, to: Vec2, most: f64) -> Vec2 {
    if from == Vec2::ZERO || most.is_nan() || most >= PI {
        return to;
    }
    if most <= 0.0 {
        return from;
    }
    let (c, s) = (cos(most), sin(most));
    if from.dot(to) >= c {
        return to;
    }
    let s = if from.x * to.y - from.y * to.x < 0.0 {
        -s
    } else {
        s
    };
    Vec2::new(from.x * c - from.y * s, from.x * s + from.y * c).normalized_or_zero()
}

/// A steered point mass, kept in the game's entity. It holds no position: each step it gives a
/// velocity, and the game moves the animal by it (through M8's `move_x` and `move_y`, or
/// otherwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vehicle {
    /// World units per second.
    pub velocity: Vec2,
    /// The unit direction it last moved in, kept while it is stopped. Sight can use it as the
    /// facing.
    pub heading: Vec2,
    /// The most the velocity may change per second (the paper's `max_force`, with a mass of 1).
    pub max_force: f64,
    /// The most the speed may be, in world units per second.
    pub max_speed: f64,
}

impl Vehicle {
    /// A vehicle at rest facing `heading` (of any length; zero means no heading yet).
    pub fn new(heading: Vec2, max_force: f64, max_speed: f64) -> Self {
        Vehicle {
            velocity: Vec2::ZERO,
            heading: heading.normalized_or_zero(),
            max_force,
            max_speed,
        }
    }

    pub fn speed(&self) -> f64 {
        self.velocity.length()
    }

    /// The heading turned a quarter turn from x toward y: the vehicle's left when y points
    /// left of x.
    pub fn side(&self) -> Vec2 {
        Vec2::new(-self.heading.y, self.heading.x)
    }

    /// One step. `steering` is the change of velocity wanted (a steering behaviour's result,
    /// or a [`Budget`]'s total): it is cut to `max_force × dt`, added to the velocity, and the
    /// velocity is cut to `max_speed`. The heading follows the velocity unless that is zero.
    /// Returns the new velocity. The same as [`Vehicle::steer_with`] with
    /// [`HeadingSettings::FREE`].
    pub fn steer(&mut self, steering: Vec2, dt: f64) -> Vec2 {
        self.steer_with(steering, dt, &HeadingSettings::FREE)
    }

    /// [`Vehicle::steer`], with the heading following the new velocity as `heading` says: only
    /// at its `min_speed` or faster, and turning at most `turn_rate × dt` toward it, the short
    /// way round (a velocity straight behind is turned toward [`Vehicle::side`]). The velocity
    /// is the same whatever the settings.
    pub fn steer_with(&mut self, steering: Vec2, dt: f64, heading: &HeadingSettings) -> Vec2 {
        let change = truncate(steering, self.max_force * dt);
        self.velocity = truncate(self.velocity + change, self.max_speed);
        let direction = self.velocity.normalized_or_zero();
        if direction != Vec2::ZERO && self.velocity.length() >= heading.min_speed {
            self.heading = turn_toward(self.heading, direction, heading.turn_rate * dt);
        }
        self.velocity
    }

    /// An empty budget holding what this vehicle can steer in a step of `dt`.
    pub fn budget(&self, dt: f64) -> Budget {
        Budget::new(self.max_force * dt)
    }
}

impl StateHash for Vehicle {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.velocity.hash_state(hasher);
        self.heading.hash_state(hasher);
        self.max_force.hash_state(hasher);
        self.max_speed.hash_state(hasher);
    }
}

/// Steering combined by priority (M13-Q7 C): each behaviour's steering is added in the order
/// the game calls [`Budget::add`], highest priority first, and takes what it asks for from the
/// budget until none is left. So a lower behaviour can never cancel a higher one out, which a
/// weighted sum allows (\[P2\] names "the problem of components canceling each other out"),
/// and a higher behaviour that asks for little leaves the rest to the lower ones, which strict
/// priority doesn't. The decided order is avoid, separate, flee, flock, follow the path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    total: Vec2,
    left: f64,
}

impl Budget {
    /// An empty budget of `max` (usually [`Vehicle::budget`]).
    pub fn new(max: f64) -> Self {
        Budget {
            total: Vec2::ZERO,
            left: if max > 0.0 { max } else { 0.0 },
        }
    }

    /// Adds `steering`, or as much of its length as the budget has left, keeping its
    /// direction. Returns whether any budget remains.
    pub fn add(&mut self, steering: Vec2) -> bool {
        let length = steering.length();
        if length > 0.0 && self.left > 0.0 {
            if length <= self.left {
                self.total += steering;
                self.left -= length;
            } else {
                self.total += steering / length * self.left;
                self.left = 0.0;
            }
        }
        self.left > 0.0
    }

    /// How much is left to give.
    pub fn left(&self) -> f64 {
        self.left
    }

    pub fn is_spent(&self) -> bool {
        self.left <= 0.0
    }

    /// The combined steering, never longer than the budget.
    pub fn total(&self) -> Vec2 {
        self.total
    }
}
