//! Vertex sway (`DECISIONS.md`, "Distortion and sway"): a sprite node with a [`Sway`] draws as a
//! strip of segments bending from its anchored end. The CPU works out each instance's free-end
//! shift ([`shift`]) from the scene time, the node's world x and the scene's [`Wind`]; the
//! shader moves each row by the shift times [`bend`] of its distance from the anchor.

use engine_core::timeline::Lerp;
use std::f64::consts::TAU;

/// Which end of the sprite moves; the other stays put.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreeEnd {
    /// Grass and flames: anchored at the bottom.
    Top,
    /// Hanging moss and banners: anchored at the top.
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sway {
    /// The free end's largest shift, in the sprite's own units (along its width).
    pub amplitude: f64,
    /// Swings a second.
    pub frequency: f64,
    /// World units between swings in step, so a field ripples.
    pub wavelength: f64,
    /// How the bend grows toward the free end: 1 straight, higher stiffer near the anchor.
    pub stiffness: f64,
    /// Rows of the strip, 2 to 16.
    pub segments: u32,
    pub free: FreeEnd,
}

impl Sway {
    /// Stiffness 2, 8 segments, free at the top.
    pub fn new(amplitude: f64, frequency: f64, wavelength: f64) -> Sway {
        Sway {
            amplitude,
            frequency,
            wavelength,
            stiffness: 2.0,
            segments: 8,
            free: FreeEnd::Top,
        }
    }

    /// Amplitude finite; frequency finite and at least 0; wavelength above 0; stiffness at
    /// least 1; 2 to 16 segments.
    pub fn check(&self) -> Result<(), String> {
        if !self.amplitude.is_finite() {
            return Err(format!(
                "a sway's amplitude must be finite, not {}",
                self.amplitude
            ));
        }
        if !(self.frequency.is_finite() && self.frequency >= 0.0) {
            return Err(format!(
                "a sway's frequency must be at least 0, not {}",
                self.frequency
            ));
        }
        if !(self.wavelength.is_finite() && self.wavelength > 0.0) {
            return Err(format!(
                "a sway's wavelength must be above 0, not {}",
                self.wavelength
            ));
        }
        if !(self.stiffness.is_finite() && self.stiffness >= 1.0) {
            return Err(format!(
                "a sway's stiffness must be at least 1, not {}",
                self.stiffness
            ));
        }
        if !(2..=16).contains(&self.segments) {
            return Err(format!(
                "a sway's segments must be 2 to 16, not {}",
                self.segments
            ));
        }
        Ok(())
    }
}

/// The scene's wind: how strongly every sway swings, and how far it leans (in amplitudes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub strength: f64,
    pub lean: f64,
}

impl Wind {
    /// Swaying as set, without leaning.
    pub const DEFAULT: Wind = Wind {
        strength: 1.0,
        lean: 0.0,
    };

    /// Strength finite and at least 0, lean finite.
    pub fn check(&self) -> Result<(), String> {
        if !(self.strength.is_finite() && self.strength >= 0.0) {
            return Err(format!(
                "wind strength must be at least 0, not {}",
                self.strength
            ));
        }
        if !self.lean.is_finite() {
            return Err(format!("wind lean must be finite, not {}", self.lean));
        }
        Ok(())
    }
}

impl Lerp for Wind {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Wind {
            strength: f64::lerp(&a.strength, &b.strength, t),
            lean: f64::lerp(&a.lean, &b.lean, t),
        }
    }
}

/// The free end's shift at scene time `time` for a node at world `x`:
/// `amplitude × (wind.strength × sin(2π (frequency × time − x / wavelength)) + wind.lean)`.
pub fn shift(sway: &Sway, wind: &Wind, time: f64, x: f64) -> f64 {
    let phase = TAU * (sway.frequency * time - x / sway.wavelength);
    sway.amplitude * (wind.strength * engine_core::math::sin(phase) + wind.lean)
}

/// The share of the free end's shift at `t` (0 at the anchor, 1 at the free end).
pub fn bend(t: f64, stiffness: f64) -> f64 {
    engine_core::math::pow(t, stiffness)
}
