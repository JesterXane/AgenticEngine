//! A target's state in combat (track H step 2; `DECISIONS.md`, 2026-11-18, "Track H step 2, the
//! combat core" and "Track H step 2: knock-back, hit-stop and the file keys"): its health in
//! quarter lanterns, its safe time after damage, its stun and the push it's driven by.
//!
//! The builder's own, within the owner's choices: the safe time starts only when a hit does damage,
//! and while it runs every hit is ignored; damage takes no more than the health left, and a death
//! is reported once (the dead take no more hits); "away" is +x when the target is at or right of
//! the hitter, as lanternfold's stun has it; the push runs while the target is stunned, a step at
//! a time exactly as lanternfold's `Stun::step` (its speed × the step, then slowed by
//! e^(−drag × step)), and stops with the stun.

use crate::shapes::{HitEffect, TargetSpec};

/// What a hit that landed did: the damage taken, the impulse to set on the target's velocity
/// (away and up, y down), the world's hit-stop to queue, and whether the target died of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub damage: u32,
    pub impulse: (f64, f64),
    pub hitstop: (f64, f64),
    pub died: bool,
}

/// A target's health, safe time, stun and push.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    spec: TargetSpec,
    health: u32,
    safe_left: f64,
    stun_left: f64,
    push: f64,
    drag: f64,
}

impl Vitals {
    /// Whole, not safe, not stunned.
    pub fn new(spec: TargetSpec) -> Vitals {
        Vitals {
            spec,
            health: spec.health,
            safe_left: 0.0,
            stun_left: 0.0,
            push: 0.0,
            drag: 0.0,
        }
    }

    /// Quarter lanterns left.
    pub fn health(&self) -> u32 {
        self.health
    }

    pub fn dead(&self) -> bool {
        self.health == 0
    }

    /// In its safe time after damage, ignoring hits.
    pub fn safe(&self) -> bool {
        self.safe_left > 0.0
    }

    pub fn stunned(&self) -> bool {
        self.stun_left > 0.0
    }

    /// A hit with `effect` from a hitter at x `from` on this target at x `at`: what it did, or none
    /// if it was ignored (dead, or in the safe time).
    pub fn take(&mut self, effect: &HitEffect, from: f64, at: f64) -> Option<Outcome> {
        if self.dead() || self.safe() {
            return None;
        }
        let away = if at >= from { 1.0 } else { -1.0 };
        let damage = effect.damage.min(self.health);
        self.health -= damage;
        if damage > 0 {
            self.safe_left = self.spec.safe;
        }
        if effect.stun > 0.0 {
            self.stun_left = effect.stun;
            self.push = away * effect.push.0;
            self.drag = effect.push.1;
        }
        Some(Outcome {
            damage,
            impulse: (away * effect.impulse.0, -effect.impulse.1),
            hitstop: effect.hitstop,
            died: damage > 0 && self.health == 0,
        })
    }

    /// One step of `dt` seconds: the safe time and the stun count down; how far the push drives
    /// the target along x this step.
    pub fn step(&mut self, dt: f64) -> f64 {
        self.safe_left = (self.safe_left - dt).max(0.0);
        if !self.stunned() {
            self.push = 0.0;
            return 0.0;
        }
        self.stun_left = (self.stun_left - dt).max(0.0);
        let moved = self.push * dt;
        self.push *= engine_core::math::exp(-self.drag * dt);
        moved
    }
}
