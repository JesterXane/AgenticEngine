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
//!
//! Depth fog (`DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth": fog per instance by Z): a fog
//! also runs between two depths, and an instance's amount is the larger of its height's and its
//! depth's (its layer group's depth plus its Z). Batching folds the depth's amount into the
//! instance's height ramp ([`Fog::at_depth`]), so the shaders and instances are unchanged.

use crate::color::Color;
use crate::ramp::{self, LayerRamp, RampValue};
use engine_core::timeline::Lerp;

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
    /// GI's extinction per world unit (M9; `DECISIONS.md`, "3b-GI M9, participating media", fog
    /// as a medium): `densities.0` at `heights.0` and `densities.1` at `heights.1`, as `amounts`.
    /// In a GI group, the fog of the layers its domain occludes on dims light crossing it, tinted
    /// by `color`, and shows the light it catches, and fog drawn on art takes GI's light. 0, the
    /// default, leaves GI and the look as they were; the look is `amounts`, set apart.
    pub densities: (f64, f64),
    /// Depths, in world units behind the playfield plane: `depth_amounts.0` applies at `depths.0`
    /// and `depth_amounts.1` at `depths.1`, linearly between and clamped outside (equal depths:
    /// `depth_amounts.0` everywhere).
    pub depths: (f64, f64),
    /// From 0 (clear, the default: no depth fog) to 1.
    pub depth_amounts: (f64, f64),
}

impl Fog {
    /// No fog.
    pub const NONE: Fog = Fog {
        color: Color::TRANSPARENT,
        heights: (0.0, 0.0),
        amounts: (0.0, 0.0),
        desaturate: 0.0,
        densities: (0.0, 0.0),
        depths: (0.0, 0.0),
        depth_amounts: (0.0, 0.0),
    };

    /// `amount` of `color` at every height, without desaturating.
    pub fn flat(color: Color, amount: f64) -> Fog {
        Fog {
            color,
            heights: (0.0, 0.0),
            amounts: (amount, amount),
            desaturate: 0.0,
            densities: (0.0, 0.0),
            depths: (0.0, 0.0),
            depth_amounts: (0.0, 0.0),
        }
    }

    /// The depth fog's amount at `depth`.
    pub fn amount_at_depth(&self, depth: f64) -> f64 {
        let span = self.depths.1 - self.depths.0;
        let t = if span == 0.0 {
            0.0
        } else {
            ((depth - self.depths.0) / span).clamp(0.0, 1.0)
        };
        f64::lerp(&self.depth_amounts.0, &self.depth_amounts.1, t)
    }

    /// This fog for an instance at `depth`: the height ramp raised to at least the depth's amount,
    /// still one clamped ramp, so [`Fog::amount_at`] gives the larger of the two at every height.
    /// The look only: GI's densities keep the fog's own heights. Unchanged where the depth's
    /// amount is no more than the ramp's lower end.
    pub fn at_depth(&self, depth: f64) -> Fog {
        let floor = self.amount_at_depth(depth);
        let (a0, a1) = self.amounts;
        if floor <= a0.min(a1) {
            return *self;
        }
        let mut fog = *self;
        if floor >= a0.max(a1) || self.heights.0 == self.heights.1 {
            // Flat: the larger amount everywhere.
            let amount = floor.max(a0);
            fog.heights = (self.heights.0, self.heights.0);
            fog.amounts = (amount, amount);
            return fog;
        }
        // The ramp crosses the floor at t: below the floor on one side of it, which then holds
        // the floor (the clamp does that past the ramp's new end).
        let t = (floor - a0) / (a1 - a0);
        let at = self.heights.0 + t * (self.heights.1 - self.heights.0);
        if a0 < a1 {
            fog.heights = (at, self.heights.1);
            fog.amounts = (floor, a1);
        } else {
            fog.heights = (self.heights.0, at);
            fog.amounts = (a0, floor);
        }
        fog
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

    /// GI's density at world height `y`, as the march takes it.
    pub fn density_at(&self, y: f64) -> f64 {
        let span = self.heights.1 - self.heights.0;
        let t = if span == 0.0 {
            0.0
        } else {
            ((y - self.heights.0) / span).clamp(0.0, 1.0)
        };
        f64::lerp(&self.densities.0, &self.densities.1, t)
    }

    /// Whether GI takes this fog as a medium.
    pub fn is_medium(&self) -> bool {
        self.densities.0 > 0.0 || self.densities.1 > 0.0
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
        let density = |v: f64| v.is_finite() && v >= 0.0;
        if !(density(self.densities.0) && density(self.densities.1)) {
            return Err(format!(
                "fog densities must be finite and at least 0, not {:?}",
                self.densities
            ));
        }
        if !(self.depths.0.is_finite() && self.depths.1.is_finite()) {
            return Err(format!("fog depths must be finite, not {:?}", self.depths));
        }
        if !(unit(self.depth_amounts.0) && unit(self.depth_amounts.1)) {
            return Err(format!(
                "fog depth amounts must be 0 to 1, not {:?}",
                self.depth_amounts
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
        Fog {
            color: Color::lerp(&a.color, &b.color, t),
            heights: <(f64, f64)>::lerp(&a.heights, &b.heights, t),
            amounts: <(f64, f64)>::lerp(&a.amounts, &b.amounts, t),
            desaturate: f64::lerp(&a.desaturate, &b.desaturate, t),
            densities: <(f64, f64)>::lerp(&a.densities, &b.densities, t),
            depths: <(f64, f64)>::lerp(&a.depths, &b.depths, t),
            depth_amounts: <(f64, f64)>::lerp(&a.depth_amounts, &b.depth_amounts, t),
        }
    }
}

impl RampValue for Fog {
    const NAME: &'static str = "fog";

    fn check(&self) -> Result<(), String> {
        Fog::check(self)
    }
}

/// Fog over a span of world layers: `far` at its first (backmost) layer, `near` at its last,
/// evenly between ([`crate::ramp`]).
pub type FogRange = LayerRamp<Fog>;

/// Checks `ranges` and returns them sorted back to front. Ranges must not be empty or overlap;
/// each fog's color must be finite and at least 0, its heights and depths finite, its amounts,
/// depth amounts and desaturation 0 to 1, and its densities finite and at least 0.
pub fn validate(ranges: &[FogRange]) -> Result<Vec<FogRange>, String> {
    ramp::validate(ranges)
}

/// The fog on `layer` from `ranges` (checked by [`validate`]), if a range covers it.
pub fn fog_at(ranges: &[FogRange], layer: i32) -> Option<Fog> {
    ramp::value_at(ranges, layer)
}

/// `previous` blended `t` of the way to `current` when both cover the same layers, range by
/// range; otherwise `current`.
pub fn blend(previous: &[FogRange], current: &[FogRange], t: f64) -> Vec<FogRange> {
    ramp::blend(previous, current, t)
}
