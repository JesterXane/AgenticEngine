//! Closed-form arcs (track G, M9 step 1; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7,
//! M9 and M13": closed-form arcs, linear drag with mu = 0 by default).
//!
//! A [`Trajectory`] is the state at launch. Its position and velocity at any later time come
//! straight from the closed form, so nothing accumulates from step to step and any time can be
//! asked for, in any order.
//!
//! With linear (Stokes) drag toward the air's velocity, `dv/dt = a - mu (v - air)`, the solution
//! is written with two functions of `x = mu t`,
//! `phi1(x) = (1 - e^(-x)) / x` and `phi2(x) = (x - 1 + e^(-x)) / x^2`:
//!
//! - `v(t) = v0 e^(-x) + (a + mu air) t phi1(x)`
//! - `p(t) = p0 + v0 t phi1(x) + (a + mu air) t^2 phi2(x)`
//!
//! which is Wikipedia's Stokes-drag trajectory (https://en.wikipedia.org/wiki/Projectile_motion,
//! read Nov 11, 2026) rearranged so that no term grows as `mu` shrinks: `phi1` tends to 1 and
//! `phi2` to 1/2, the drag-free parabola. The rearrangement is mine.

use engine_core::math;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec3;

/// Below this `mu t`, `phi2` comes from its power series: the direct form subtracts two numbers
/// that agree to about `x / 2`, which costs digits as `x` shrinks.
const PHI2_SERIES_BELOW: f64 = 0.0625;

/// A flight from launch: where it started, how fast, and what acts on it. Lengths are in the
/// game's units and times in seconds; the axes are whatever the game's are (engine-physics
/// uses x and y for M8's plane and z for height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trajectory {
    /// The position at time 0.
    pub origin: Vec3,
    /// The velocity at time 0.
    pub velocity: Vec3,
    /// A constant acceleration: gravity, as the game gives it.
    pub accel: Vec3,
    /// Linear drag `mu`, per second: how fast the velocity relative to the air dies away. Zero
    /// means no drag, and then `air` does nothing.
    pub drag: f64,
    /// The air's velocity: the wind.
    pub air: Vec3,
}

impl Trajectory {
    /// A drag-free flight: the parabola `origin + velocity t + accel t^2 / 2`.
    pub fn new(origin: Vec3, velocity: Vec3, accel: Vec3) -> Self {
        Trajectory {
            origin,
            velocity,
            accel,
            drag: 0.0,
            air: Vec3::ZERO,
        }
    }

    /// A flight with linear drag `drag` toward the velocity `air`. With `drag` 0 it is exactly
    /// [`Trajectory::new`]'s parabola. Panics if `drag` is negative or not finite.
    pub fn with_drag(origin: Vec3, velocity: Vec3, accel: Vec3, drag: f64, air: Vec3) -> Self {
        assert!(
            drag >= 0.0 && drag.is_finite(),
            "drag must be zero or more, and finite: {drag}"
        );
        Trajectory {
            origin,
            velocity,
            accel,
            drag,
            air,
        }
    }

    /// The position at `t` seconds after launch.
    pub fn position(&self, t: f64) -> Vec3 {
        if self.drag == 0.0 {
            return self.origin + self.velocity * t + self.accel * (0.5 * t * t);
        }
        let (phi1, phi2) = phi(self.drag * t);
        self.origin + self.velocity * (t * phi1) + self.pull() * (t * t * phi2)
    }

    /// The velocity at `t` seconds after launch.
    pub fn velocity_at(&self, t: f64) -> Vec3 {
        if self.drag == 0.0 {
            return self.velocity + self.accel * t;
        }
        let x = self.drag * t;
        let (phi1, _) = phi(x);
        self.velocity * math::exp(-x) + self.pull() * (t * phi1)
    }

    /// A new flight that starts where this one is at `t`, in air moving at `air`. With the same
    /// air it follows the same arc (to rounding); with different air it is how a change of wind
    /// is applied, since the closed form holds only while the wind is constant.
    pub fn restarted(&self, t: f64, air: Vec3) -> Trajectory {
        Trajectory {
            origin: self.position(t),
            velocity: self.velocity_at(t),
            accel: self.accel,
            drag: self.drag,
            air,
        }
    }

    /// Everything that accelerates the projectile besides its own velocity's decay: gravity,
    /// plus the wind's push.
    fn pull(&self) -> Vec3 {
        self.accel + self.air * self.drag
    }
}

/// `(phi1(x), phi2(x))`; see the module's notes.
fn phi(x: f64) -> (f64, f64) {
    // `expm1` keeps `1 - e^(-x)` accurate however small `x` is.
    let phi1 = if x == 0.0 { 1.0 } else { -math::expm1(-x) / x };
    let phi2 = if x.abs() < PHI2_SERIES_BELOW {
        // phi2 = (1/2)(1 - (x/3)(1 - (x/4)(1 - ...))), cut after the x^9 term, which is under
        // 1e-18 of the sum here.
        let mut s = 1.0;
        for n in (3..=11).rev() {
            s = 1.0 - x / n as f64 * s;
        }
        0.5 * s
    } else {
        (1.0 - phi1) / x
    };
    (phi1, phi2)
}

impl StateHash for Trajectory {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.origin.hash_state(hasher);
        self.velocity.hash_state(hasher);
        self.accel.hash_state(hasher);
        self.drag.hash_state(hasher);
        self.air.hash_state(hasher);
    }
}
