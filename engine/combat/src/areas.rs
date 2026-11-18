//! Area effects (track H step 3; `DECISIONS.md`, 2026-11-18, "Track H step 3, area effects"): a
//! ring from a point, growing from 0 to its reach over its time as a shock wave, carrying a hit's
//! mask and effect. A hurt shape on a layer in its mask is reached once the ring's edge gets to its
//! nearest point: the disc so far shares area with it. Filled: nothing inside is skipped.
//!
//! The builder's own (not asked): the ring grows linearly; a time of 0 is full at once; the disc
//! tested is the current radius rounded to whole world units, against the shape by
//! `TriggerShape::intersects`; the area holds its reach once there; who it has already hit is the
//! caller's to keep (the glue keeps entities).

use engine_core::vec::IVec2;
use engine_physics::{Circle, TriggerShape};

use crate::shapes::{HitEffect, Posed, Role};

/// An expanding ring.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    name: String,
    centre: (f64, f64),
    reach: f64,
    time: f64,
    mask: u32,
    effect: HitEffect,
    elapsed: f64,
}

impl Area {
    /// A ring `name` from `centre`, growing to `reach` world units over `time` seconds (0: at
    /// once), hitting layers in `mask` with `effect`.
    pub fn new(
        name: &str,
        centre: (f64, f64),
        reach: f64,
        time: f64,
        mask: u32,
        effect: HitEffect,
    ) -> Area {
        Area {
            name: name.to_string(),
            centre,
            reach: reach.max(0.0),
            time: time.max(0.0),
            mask,
            effect,
            elapsed: 0.0,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn centre(&self) -> (f64, f64) {
        self.centre
    }

    pub fn effect(&self) -> HitEffect {
        self.effect
    }

    /// How far out the ring is now.
    pub fn radius(&self) -> f64 {
        if self.time <= 0.0 {
            return self.reach;
        }
        self.reach * (self.elapsed / self.time).min(1.0)
    }

    /// Whether it has reached its reach.
    pub fn done(&self) -> bool {
        self.elapsed >= self.time
    }

    /// One step of `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        self.elapsed += dt.max(0.0);
    }

    /// Whether the ring has reached `shape`: a hurt shape on a layer in its mask that the disc so
    /// far shares area with.
    pub fn reaches(&self, shape: &Posed) -> bool {
        let Role::Hurt { layer } = shape.role else {
            return false;
        };
        if self.mask & layer == 0 {
            return false;
        }
        let centre = IVec2::new(self.centre.0.round() as i32, self.centre.1.round() as i32);
        let disc =
            Circle::new(centre, self.radius().round() as i32).expect("a radius of 0 or more");
        TriggerShape::Circle(disc).intersects(&shape.shape)
    }
}
