//! Per-layer fog (`DECISIONS.md`, "Per-group blur and per-layer fog"): world layers fade toward
//! a fog color, and lose saturation, by an amount that runs between two world heights. Fog
//! ranges give a fog at each end of a span of layers and ramp evenly between; the scene keeps
//! them beside the view and blends them between steps.
//!
//! The sprite, mesh and text shaders apply it to each pixel's premultiplied color `c`: first
//! `c.rgb = mix(c.rgb, luma(c.rgb), desaturate)` with Rec. 709 luma weights (0.2126, 0.7152,
//! 0.0722 on linear RGB), then `c.rgb = mix(c.rgb, color * c.a, amount)`. Clear pixels stay
//! clear, additive glows (alpha 0) dim without taking the fog's color, and amount and
//! desaturation 0 leave the pixel as it was.

use crate::color::Color;
use engine_core::timeline::Lerp;
use std::ops::RangeInclusive;

/// How one layer is fogged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// What the layer fades toward: linear, at or above 0 (HDR keeps light above 1). Its alpha
    /// is ignored.
    pub color: Color,
    /// World heights, in the layer's own world space: `amounts.0` applies at `heights.0` and
    /// `amounts.1` at `heights.1`, linearly between and clamped outside. With equal heights,
    /// `amounts.0` applies everywhere.
    pub heights: (f64, f64),
    /// From 0 (clear) to 1 (only fog).
    pub amounts: (f64, f64),
    /// From 0 (full color) to 1 (grey).
    pub desaturate: f64,
}

impl Fog {
    /// No fog.
    pub const NONE: Fog = Fog {
        color: Color::TRANSPARENT,
        heights: (0.0, 0.0),
        amounts: (0.0, 0.0),
        desaturate: 0.0,
    };

    /// `amount` of `color` at every height, without desaturating.
    pub fn flat(color: Color, amount: f64) -> Fog {
        Fog {
            color,
            heights: (0.0, 0.0),
            amounts: (amount, amount),
            desaturate: 0.0,
        }
    }

    /// The amount at world height `y`, as the shaders compute it.
    pub fn amount_at(&self, y: f64) -> f64 {
        let span = self.heights.1 - self.heights.0;
        let t = if span == 0.0 {
            0.0
        } else {
            ((y - self.heights.0) / span).clamp(0.0, 1.0)
        };
        f64::lerp(&self.amounts.0, &self.amounts.1, t)
    }

    fn check(&self) -> Result<(), String> {
        let c = self.color;
        if ![c.r, c.g, c.b].iter().all(|v| v.is_finite() && *v >= 0.0) {
            return Err(format!(
                "a fog color must be finite and at least 0, not {c:?}"
            ));
        }
        if !(self.heights.0.is_finite() && self.heights.1.is_finite()) {
            return Err(format!(
                "fog heights must be finite, not {:?}",
                self.heights
            ));
        }
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        if !(unit(self.amounts.0) && unit(self.amounts.1)) {
            return Err(format!(
                "fog amounts must be 0 to 1, not {:?}",
                self.amounts
            ));
        }
        if !unit(self.desaturate) {
            return Err(format!(
                "a fog's desaturate must be 0 to 1, not {}",
                self.desaturate
            ));
        }
        Ok(())
    }
}

impl Lerp for Fog {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let channel = |x: f32, y: f32| f64::lerp(&(x as f64), &(y as f64), t) as f32;
        Fog {
            color: Color {
                r: channel(a.color.r, b.color.r),
                g: channel(a.color.g, b.color.g),
                b: channel(a.color.b, b.color.b),
                a: channel(a.color.a, b.color.a),
            },
            heights: <(f64, f64)>::lerp(&a.heights, &b.heights, t),
            amounts: <(f64, f64)>::lerp(&a.amounts, &b.amounts, t),
            desaturate: f64::lerp(&a.desaturate, &b.desaturate, t),
        }
    }
}

/// Fog over a span of world layers: `far` at its first (backmost) layer, `near` at its last,
/// evenly between.
#[derive(Clone, Debug, PartialEq)]
pub struct FogRange {
    pub layers: RangeInclusive<i32>,
    pub near: Fog,
    pub far: Fog,
}

impl FogRange {
    /// The same `fog` on every layer of `layers`.
    pub fn new(layers: RangeInclusive<i32>, fog: Fog) -> Self {
        FogRange {
            layers,
            near: fog,
            far: fog,
        }
    }

    /// The fog on `layer`, one of the range's.
    pub fn at(&self, layer: i32) -> Fog {
        let (start, end) = (*self.layers.start(), *self.layers.end());
        if end <= start {
            return self.near;
        }
        let t = (end as f64 - layer as f64) / (end as f64 - start as f64);
        Fog::lerp(&self.near, &self.far, t)
    }
}

/// Checks `ranges` and returns them sorted back to front. Ranges must not be empty or overlap;
/// each fog's color must be finite and at least 0, its heights finite, and its amounts and
/// desaturation 0 to 1.
pub fn validate(ranges: &[FogRange]) -> Result<Vec<FogRange>, String> {
    for range in ranges {
        if range.layers.is_empty() {
            return Err(format!(
                "a fog range's layers must not be empty: {:?}",
                range.layers
            ));
        }
        range.near.check()?;
        range.far.check()?;
    }
    let mut checked = ranges.to_vec();
    checked.sort_by_key(|r| *r.layers.start());
    for pair in checked.windows(2) {
        if pair[0].layers.end() >= pair[1].layers.start() {
            return Err(format!(
                "fog ranges {:?} and {:?} overlap",
                pair[0].layers, pair[1].layers
            ));
        }
    }
    Ok(checked)
}

/// The fog on `layer` from `ranges` (checked by [`validate`]), if a range covers it.
pub fn fog_at(ranges: &[FogRange], layer: i32) -> Option<Fog> {
    ranges
        .iter()
        .find(|r| r.layers.contains(&layer))
        .map(|r| r.at(layer))
}

/// `previous` blended `t` of the way to `current` when both cover the same layers, range by
/// range; otherwise `current`.
pub fn blend(previous: &[FogRange], current: &[FogRange], t: f64) -> Vec<FogRange> {
    let same = previous.len() == current.len()
        && previous
            .iter()
            .zip(current)
            .all(|(a, b)| a.layers == b.layers);
    if !same {
        return current.to_vec();
    }
    previous
        .iter()
        .zip(current)
        .map(|(a, b)| FogRange {
            layers: b.layers.clone(),
            near: Fog::lerp(&a.near, &b.near, t),
            far: Fog::lerp(&a.far, &b.far, t),
        })
        .collect()
}
