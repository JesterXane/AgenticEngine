//! Occluded light shafts (`DECISIONS.md`, "Occluded light shafts" and "Light shafts: what
//! occludes"; `docs/spec/shafts.md`): a shaft node is a source on screen whose soft disc, cut by
//! what's drawn on layers in front of the node's own, is blurred radially outward from its
//! position, so what stands in front of it cuts dark gaps into its shafts. Screen space, added
//! after its layer group. The functions here are the CPU reference for what the shaders compute.

use crate::color::Color;

/// Radial blur taps per pixel, natively and on the web tier. My choice.
pub const SHAFT_TAPS: u32 = 64;
pub const SHAFT_TAPS_WEB: u32 = 32;
/// The most shafts a layer group draws; more are skipped and counted. My choice.
pub const MAX_SHAFTS: usize = 8;

/// A shaft source's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shaft {
    /// Its light's colour (linear) × `strength`, at least 0.
    pub color: Color,
    pub strength: f64,
    /// The source disc's radius, in world units, above 0.
    pub radius: f64,
    /// How far each pixel's blur reaches toward the source, as a fraction of the way there,
    /// above 0 and at most 1.
    pub length: f64,
    /// Each tap's weight over the one before, toward the source, above 0 and at most 1.
    pub decay: f64,
}

impl Shaft {
    /// A white source `radius` across at full strength, reaching all the way with a gentle decay.
    pub fn new(radius: f64) -> Shaft {
        Shaft {
            color: Color::WHITE,
            strength: 1.0,
            radius,
            length: 1.0,
            decay: 0.97,
        }
    }

    /// Strength finite and at least 0; radius above 0; length and decay above 0 and at most 1;
    /// colour finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.strength.is_finite() && self.strength >= 0.0) {
            return Err(format!(
                "a shaft's strength must be at least 0, not {}",
                self.strength
            ));
        }
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Err(format!(
                "a shaft's radius must be above 0, not {}",
                self.radius
            ));
        }
        for (name, v) in [("length", self.length), ("decay", self.decay)] {
            if !(v > 0.0 && v <= 1.0) {
                return Err(format!(
                    "a shaft's {name} must be above 0 and at most 1, not {v}"
                ));
            }
        }
        let c = self.color;
        if ![c.r, c.g, c.b, c.a]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err(format!(
                "a shaft's colour must be finite and at least 0, not {c:?}"
            ));
        }
        Ok(())
    }
}

/// The source disc at `d`, its distance from the source over its radius: (1 − d²)², 0 from 1 out.
pub fn shaft_disc(d: f64) -> f64 {
    let d2 = d * d;
    if d2 >= 1.0 {
        0.0
    } else {
        (1.0 - d2) * (1.0 - d2)
    }
}

/// The light at `uv` (0 to 1 over the screen) from a source at `center`: `taps` samples of
/// `source` (the disc cut by occluders) stepping from `uv` toward the center by `length` / taps
/// of the way each, the k-th (from 0) weighted by decay^k, summed and divided by the taps.
pub fn radial_shaft(
    uv: (f64, f64),
    center: (f64, f64),
    length: f64,
    decay: f64,
    taps: u32,
    source: impl Fn((f64, f64)) -> f64,
) -> f64 {
    let n = taps.max(1) as f64;
    let step = (
        (uv.0 - center.0) * length / n,
        (uv.1 - center.1) * length / n,
    );
    let (mut p, mut weight, mut sum) = (uv, 1.0, 0.0);
    for _ in 0..taps.max(1) {
        p = (p.0 - step.0, p.1 - step.1);
        sum += source(p) * weight;
        weight *= decay;
    }
    sum / n
}
