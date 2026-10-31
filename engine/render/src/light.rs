//! Lighting I (`DECISIONS.md`, "Lighting I"): lights are world nodes (`Visual::Light`) drawn
//! into their layer group's light buffer, which lit art multiplies by in the sprite, mesh and
//! text shaders: `rgb *= mix(1, ambient + light, lit)`.
//!
//! - **Point and spot lights** ([`PointLight`]) are evaluated per pixel with Karis's windowed
//!   inverse-square falloff ("Real Shading in Unreal Engine 4", SIGGRAPH 2013 course notes,
//!   p. 12, eq. 9), distance taken over the light's core ([`falloff`]). A spot points along its
//!   node's rotation, its edge smooth between its half-angles ([`cone_factor`]).
//! - **Shape lights** are sprites, meshes and rays drawn additively into the light buffer.
//! - **Rays** ([`Ray`]) are shafts drawn additively in the world, with dust scrolled by the
//!   scene's time; as lights they light what they fall on.
//! - **Ambient** is ramped across layer ranges ([`LightRange`]); layers outside every range,
//!   and the screen pass, are unlit.

use crate::color::Color;
use crate::ramp::{self, LayerRamp, RampValue};
use crate::scene::{MeshId, Sprite};
use std::f64::consts::PI;

/// A spot's half-angles in radians: full light within `inner` of its direction, none past
/// `outer`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    pub inner: f64,
    pub outer: f64,
}

/// A point light, or with a cone a spot light, at its node's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    /// Linear; its brightness too (above 1 is fine). Alpha is ignored.
    pub color: Color,
    /// World units to where the light ends.
    pub radius: f64,
    /// World units over which distance is measured: the light is half as bright this far out
    /// (before the window), so a light reads the same at any world scale.
    pub core: f64,
    /// A spot's cone, pointing along the node's x axis; none lights every way.
    pub cone: Option<Cone>,
}

impl PointLight {
    /// A point light lighting every way.
    pub fn new(color: Color, radius: f64, core: f64) -> Self {
        PointLight {
            color,
            radius,
            core,
            cone: None,
        }
    }

    /// The radius and core must be positive and finite, the color finite and at least 0, and
    /// a cone's half-angles 0 ≤ inner ≤ outer ≤ π.
    pub fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(self.radius) {
            return Err(format!(
                "a light's radius must be above 0, not {}",
                self.radius
            ));
        }
        if !positive(self.core) {
            return Err(format!("a light's core must be above 0, not {}", self.core));
        }
        check_color(self.color, "a light's color")?;
        if let Some(c) = self.cone
            && !(0.0 <= c.inner && c.inner <= c.outer && c.outer <= PI)
        {
            return Err(format!(
                "a light's cone must have 0 <= inner <= outer <= pi, not {c:?}"
            ));
        }
        Ok(())
    }
}

fn check_color(c: Color, what: &str) -> Result<(), String> {
    if [c.r, c.g, c.b].iter().all(|v| v.is_finite() && *v >= 0.0) {
        Ok(())
    } else {
        Err(format!("{what} must be finite and at least 0, not {c:?}"))
    }
}

/// How bright a light is `distance` from its center: `saturate(1 - (d/r)^4)^2 / ((d/core)^2 +
/// 1)` (Karis 2013, eq. 9, with the 1 as the core). 1 at the center, 0 from the radius out.
pub fn falloff(distance: f64, radius: f64, core: f64) -> f64 {
    let (q, e) = (distance / radius, distance / core);
    let window = (1.0 - q * q * q * q).clamp(0.0, 1.0);
    window * window / (e * e + 1.0)
}

/// How much of a spot's light reaches `angle` radians off its direction: 1 within the inner
/// half-angle, 0 past the outer, a smoothstep of the angle's cosine between. Without a cone, 1.
pub fn cone_factor(cone: Option<Cone>, angle: f64) -> f64 {
    let Some(cone) = cone else {
        return 1.0;
    };
    let (c, lo, hi) = (
        engine_core::math::cos(angle),
        engine_core::math::cos(cone.outer),
        engine_core::math::cos(cone.inner),
    );
    if c >= hi {
        return 1.0;
    }
    if c <= lo {
        return 0.0;
    }
    let t = (c - lo) / (hi - lo);
    t * t * (3.0 - 2.0 * t)
}

/// A shaft of light along its node's x axis, from the node's origin: `length` long, `widths`
/// wide at its start and end, fading out along its length and softly at its sides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub length: f64,
    pub widths: (f64, f64),
    /// The share of each half-width that fades to the edge: 0 hard, 1 soft from the middle.
    pub softness: f64,
    /// Linear; its brightness too. Alpha is ignored: a ray only adds light.
    pub color: Color,
    /// How much the dust breaks the light up, 0 (none) to 1.
    pub dust: f64,
    /// World units per dust cell.
    pub dust_scale: f64,
    /// World units per second the dust drifts along the ray (by the scene's time).
    pub speed: f64,
}

impl Ray {
    /// An even shaft `width` wide, half soft, without dust.
    pub fn new(length: f64, width: f64, color: Color) -> Self {
        Ray {
            length,
            widths: (width, width),
            softness: 0.5,
            color,
            dust: 0.0,
            dust_scale: 1.0,
            speed: 0.0,
        }
    }

    /// The wider end's width.
    pub fn max_width(&self) -> f64 {
        self.widths.0.max(self.widths.1)
    }

    /// The length and dust scale must be positive, the widths at least 0 with one above it,
    /// the softness and dust 0 to 1, the speed finite and the color finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        if !positive(self.length) {
            return Err(format!(
                "a ray's length must be above 0, not {}",
                self.length
            ));
        }
        let (a, b) = self.widths;
        if !(a.is_finite() && b.is_finite() && a >= 0.0 && b >= 0.0 && a.max(b) > 0.0) {
            return Err(format!(
                "a ray's widths must be at least 0, one above, not {:?}",
                self.widths
            ));
        }
        if !unit(self.softness) {
            return Err(format!(
                "a ray's softness must be 0 to 1, not {}",
                self.softness
            ));
        }
        if !unit(self.dust) || !positive(self.dust_scale) {
            return Err(format!(
                "a ray's dust must be 0 to 1 with a scale above 0, not {} and {}",
                self.dust, self.dust_scale
            ));
        }
        if !self.speed.is_finite() {
            return Err(format!("a ray's speed must be finite, not {}", self.speed));
        }
        check_color(self.color, "a ray's color")
    }
}

/// What a light node adds to its layer group's light buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    Point(PointLight),
    /// A sprite (a painted light cookie) added with its tint.
    Sprite(Sprite),
    /// A mesh (a radial-gradient blob) added with its tint.
    Mesh {
        mesh: MeshId,
        tint: Color,
    },
    Ray(Ray),
}

impl RampValue for Color {
    const NAME: &'static str = "ambient";

    fn check(&self) -> Result<(), String> {
        check_color(*self, "an ambient color")
    }
}

/// Ambient light over a span of world layers: `far` at its first (backmost) layer, `near` at
/// its last, evenly between ([`crate::ramp`]). Alpha is ignored.
pub type LightRange = LayerRamp<Color>;

/// Checks `ranges` and returns them sorted back to front: not empty, not overlapping, colors
/// finite and at least 0.
pub fn validate(ranges: &[LightRange]) -> Result<Vec<LightRange>, String> {
    ramp::validate(ranges)
}

/// The ambient light on `layer`, if a range covers it (and so it is lit).
pub fn ambient_at(ranges: &[LightRange], layer: i32) -> Option<Color> {
    ramp::value_at(ranges, layer)
}
