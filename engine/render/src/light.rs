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
//! - **Six-way painted light maps** (`DECISIONS.md`, "Six-way painted light maps"): sprites
//!   with maps ([`crate::atlas::LightMaps`]) are shaded by a pseudo-normal built from them
//!   ([`pseudo_normal`]) against each pixel's light, gathered as a color, an intensity and six
//!   half-axis weights ([`LightSample`], [`six_way_light`]). These functions are the CPU
//!   reference for what the shaders compute.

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
    /// World units toward the viewer (negative is behind the art, for rim light), for
    /// painted light maps. The falloff is measured in the plane.
    pub height: f64,
}

impl PointLight {
    /// A point light lighting every way.
    pub fn new(color: Color, radius: f64, core: f64) -> Self {
        PointLight {
            color,
            radius,
            core,
            cone: None,
            height: 0.0,
        }
    }

    /// The radius and core must be positive and finite, the color finite and at least 0, the
    /// height finite, and a cone's half-angles 0 ≤ inner ≤ outer ≤ π.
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
        if !self.height.is_finite() {
            return Err(format!(
                "a light's height must be finite, not {}",
                self.height
            ));
        }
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
    /// A light ray's dust in a GI group, natively (M9; `DECISIONS.md`, "3b-GI M9, participating
    /// media", rays): GI's extinction per world unit where the shaft is whole, following its
    /// shape, fade and dust, so it dims light crossing it and shows what it catches in its color's
    /// hue. 0, the default, is no medium. Either way a light ray in a GI group draws lit by GI
    /// rather than emitting into it.
    pub density: f64,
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
            density: 0.0,
        }
    }

    /// The wider end's width.
    pub fn max_width(&self) -> f64 {
        self.widths.0.max(self.widths.1)
    }

    /// The length and dust scale must be positive, the widths at least 0 with one above it,
    /// the softness and dust 0 to 1, the speed finite, the density finite and at least 0, and
    /// the color finite and at least 0.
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
        if !(self.density.is_finite() && self.density >= 0.0) {
            return Err(format!(
                "a ray's density must be finite and at least 0, not {}",
                self.density
            ));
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

/// What the light buffers hold at a pixel: undirected light (shape lights and rays), the point
/// lights' summed color and intensity, and their intensity along each half-axis (x right, y up,
/// z toward the viewer): `plus` along +x, +y, +z, `minus` along -x, -y, -z.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightSample {
    pub undirected: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub plus: [f32; 3],
    pub minus: [f32; 3],
}

impl LightSample {
    /// Both samples' light together, as the light pass adds them.
    pub fn add(&self, other: &LightSample) -> LightSample {
        let sum = |a: [f32; 3], b: [f32; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        LightSample {
            undirected: sum(self.undirected, other.undirected),
            color: sum(self.color, other.color),
            intensity: self.intensity + other.intensity,
            plus: sum(self.plus, other.plus),
            minus: sum(self.minus, other.minus),
        }
    }
}

/// What a point light at `at` (facing `facing` radians, for a spot) adds at `pixel`, in world
/// units with y down: its falloff and cone in the plane times its color, and that intensity
/// along the half-axes of the direction to it (its height toward the viewer included).
pub fn point_light_sample(
    light: &PointLight,
    at: (f64, f64),
    facing: f64,
    pixel: (f64, f64),
) -> LightSample {
    let (dx, dy) = (pixel.0 - at.0, pixel.1 - at.1);
    let d = (dx * dx + dy * dy).sqrt();
    let angle = if d > 0.0 {
        let (fx, fy) = (
            engine_core::math::cos(facing),
            engine_core::math::sin(facing),
        );
        let c = ((dx * fx + dy * fy) / d).clamp(-1.0, 1.0);
        engine_core::math::acos(c)
    } else {
        0.0
    };
    let f = (falloff(d, light.radius, light.core) * cone_factor(light.cone, angle)) as f32;
    // Toward the light: x right, y up (screen y is down), z toward the viewer.
    let to = [-dx, dy, light.height];
    let length = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
    let l = if length > 0.0 {
        to.map(|v| (v / length) as f32)
    } else {
        [0.0, 0.0, 1.0]
    };
    let c = light.color;
    LightSample {
        undirected: [0.0; 3],
        color: [c.r * f, c.g * f, c.b * f],
        intensity: f,
        plus: l.map(|v| v.max(0.0) * f),
        minus: l.map(|v| (-v).max(0.0) * f),
    }
}

/// A texel's pseudo-normal from its maps (A: right, top, back, has-maps; B: left, bottom,
/// front, emissive): (right - left, top - bottom, front - back), normalized; facing the viewer
/// where the maps are equal.
pub fn pseudo_normal(a: [f32; 4], b: [f32; 4]) -> [f32; 3] {
    let n = [a[0] - b[0], a[1] - b[1], b[2] - a[2]];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length < 1e-4 {
        [0.0, 0.0, 1.0]
    } else {
        n.map(|v| v / length)
    }
}

/// The light a texel with maps `a` and `b` takes from `sample` and the layer's `ambient`. With
/// maps (A's alpha 1): `(ambient + undirected) * front + color * (max(n, 0) . plus +
/// max(-n, 0) . minus) / intensity`; without (alpha 0): `ambient + undirected + color`; mixed
/// by A's alpha between.
pub fn six_way_light(
    ambient: [f32; 3],
    sample: &LightSample,
    a: [f32; 4],
    b: [f32; 4],
) -> [f32; 3] {
    let n = pseudo_normal(a, b);
    let shade: f32 = (0..3)
        .map(|i| n[i].max(0.0) * sample.plus[i] + (-n[i]).max(0.0) * sample.minus[i])
        .sum();
    let directional = |i: usize| {
        if sample.intensity > 0.0 {
            sample.color[i] * shade / sample.intensity
        } else {
            0.0
        }
    };
    let mut out = [0.0; 3];
    for (i, v) in out.iter_mut().enumerate() {
        let flat = ambient[i] + sample.undirected[i] + sample.color[i];
        let mapped = (ambient[i] + sample.undirected[i]) * b[2] + directional(i);
        *v = flat + (mapped - flat) * a[3];
    }
    out
}

/// [`six_way_light`] for normal art, whose A blue holds a height ([`crate::atlas::LightMaps::pack_normal`]):
/// the same, as a texel of six-way art with no back light.
pub fn normal_art_light(
    ambient: [f32; 3],
    sample: &LightSample,
    a: [f32; 4],
    b: [f32; 4],
) -> [f32; 3] {
    six_way_light(ambient, sample, [a[0], a[1], 0.0, a[3]], b)
}

/// A texel's lit amount: the node's, times 1 minus its emissive mask (B's alpha) where it has
/// maps.
pub fn texel_lit(lit: f32, a: [f32; 4], b: [f32; 4]) -> f32 {
    lit * (1.0 - b[3] * a[3])
}

/// A node's gloss (`DECISIONS.md`, "Specular glints"): how strongly its normal-mapped texels
/// show a highlight of the light on them, and how sharp the highlight is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gloss {
    /// The highlight's brightness × the light's colour, at least 0.
    pub strength: f32,
    /// The Blinn-Phong exponent, at least 1: higher is a smaller, sharper highlight.
    pub sharpness: f32,
}

impl Gloss {
    /// Strength finite and at least 0; sharpness finite and at least 1.
    pub fn check(&self) -> Result<(), String> {
        if !(self.strength.is_finite() && self.strength >= 0.0) {
            return Err(format!(
                "a gloss strength must be at least 0, not {}",
                self.strength
            ));
        }
        if !(self.sharpness.is_finite() && self.sharpness >= 1.0) {
            return Err(format!(
                "a gloss sharpness must be at least 1, not {}",
                self.sharpness
            ));
        }
        Ok(())
    }
}

/// A light-reactive material (track O step 5; `DECISIONS.md`, 2026-11-18, "Track O step 5,
/// light-reactive materials"), set on a node with `Scene::set_light_response`: where light falls
/// on its art, the art's colour shifts toward `color` by `strength` × the light's brightness
/// there, as paper warms where the lantern lights it. A colour shift only: the art keeps its
/// brightness, so nothing new feeds bloom or lights other things. Sprites react; other visuals
/// draw as before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightResponse {
    /// The colour lit art turns toward (linear; only its hue and saturation count).
    pub color: Color,
    /// How fast it turns: the mix is strength × the light's luminance, clamped to 1.
    pub strength: f32,
}

impl LightResponse {
    /// Strength finite and at least 0; the colour finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.strength.is_finite() && self.strength >= 0.0) {
            return Err(format!(
                "a light response's strength must be at least 0, not {}",
                self.strength
            ));
        }
        let c = self.color;
        if ![c.r, c.g, c.b].iter().all(|v| v.is_finite() && *v >= 0.0) {
            return Err(format!(
                "a light response's colour must be finite and at least 0, not {c:?}"
            ));
        }
        Ok(())
    }
}

/// The CPU reference the sprite shader follows: the art's colour `c` (linear, premultiplied as
/// drawn) under `light` (the light on the pixel, ambient left out), shifted by `response`. It
/// mixes toward the response's colour scaled to `c`'s luminance (Rec. 709) by strength × the
/// light's luminance, clamped to 1. No light, no strength or a black colour leaves `c`.
pub fn respond(c: [f32; 3], light: [f32; 3], response: &LightResponse) -> [f32; 3] {
    let luma = |v: [f32; 3]| 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
    let r = [response.color.r, response.color.g, response.color.b];
    let t = (response.strength * luma(light)).clamp(0.0, 1.0);
    let lr = luma(r);
    if t <= 0.0 || lr <= 0.0 {
        return c;
    }
    let k = luma(c) / lr;
    [0, 1, 2].map(|i| c[i] + (r[i] * k - c[i]) * t)
}

/// The highlight a texel facing `n` shows of light from `l`, seen straight on (side view):
/// max(n · h, 0)^sharpness, h the half-vector between `l` and the view (0, 0, 1). Both unit
/// vectors, x right, y up, z toward the viewer. Light from straight behind gives none.
pub fn highlight(n: [f32; 3], l: [f32; 3], sharpness: f32) -> f32 {
    let h = [l[0], l[1], l[2] + 1.0];
    let length = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
    if length < 1e-6 {
        return 0.0;
    }
    let d = (n[0] * h[0] + n[1] * h[1] + n[2] * h[2]) / length;
    if d <= 0.0 {
        return 0.0;
    }
    engine_core::math::pow(d as f64, sharpness as f64) as f32
}

/// The point lights' mean direction at a texel, from their half-axis intensities:
/// normalize(plus − minus), exact for one light; straight toward the viewer where there's no
/// point light or they cancel.
pub fn mean_direction(sample: &LightSample) -> [f32; 3] {
    let d = [0, 1, 2].map(|i| sample.plus[i] - sample.minus[i]);
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        d.map(|v| v / length)
    }
}

/// The highlight a texel with maps `a` and `b` takes from the point lights in `sample`: their
/// colour × the gloss's strength × [`highlight`] along their [`mean_direction`], where the texel
/// has maps (A's alpha) and isn't emissive (B's alpha). Added over the lit colour, scaled by the
/// texel's coverage, by the shaders.
pub fn point_specular(sample: &LightSample, a: [f32; 4], b: [f32; 4], gloss: Gloss) -> [f32; 3] {
    let n = pseudo_normal(a, b);
    let amount = gloss.strength
        * highlight(n, mean_direction(sample), gloss.sharpness)
        * texel_lit(1.0, a, b)
        * a[3];
    sample.color.map(|c| c * amount)
}
