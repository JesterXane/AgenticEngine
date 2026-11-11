//! Water (`DECISIONS.md`, "Water reflections and refraction" and "Water: placement, ripples and
//! 8-bit"; `docs/spec/water.md`): a water node's rectangle is the water and its top edge the
//! mirror line. What's already drawn above the line is mirrored down into it (a screen-space
//! mirror, vertical only), faded with depth, tinted and gloss-blurred; ripples, closed-form waves
//! from the scene's time, bend the reflection and what's seen through the water.
//!
//! Everything here is in the water node's space: x across, depth `y` down from the mirror line
//! at `y = 0`. The functions are the CPU reference for what the shaders compute.

use crate::color::Color;
use crate::particles::random;
use crate::transform::Affine;
use engine_core::math;
use std::f64::consts::TAU;

/// The ripple waves, each as (wavelength, amplitude) relative to [`Ripples`]' own. My choice:
/// three waves at unrelated ratios, so their sum doesn't visibly repeat.
pub const RIPPLE_WAVES: [(f64, f64); 3] = [(1.0, 1.0), (0.53, 0.5), (0.29, 0.25)];

/// How fast each wave's phase changes with depth, relative to its change along x: a side view
/// of a surface foreshortens its depth. My choice.
pub const RIPPLE_DEPTH: f64 = 0.35;

/// Ripples fade in over this many amplitudes below the mirror line, so the line doesn't tear.
/// My choice.
pub const RIPPLE_EDGE: f64 = 4.0;

/// Animated waves on the water, in closed form from the scene's time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripples {
    /// The largest wave's height in world units, at least 0 (0 for still water).
    pub amplitude: f64,
    /// The largest wave's length in world units, above 0.
    pub wavelength: f64,
    /// The largest wave's speed in world units a second; shorter waves travel slower, as
    /// deep-water waves do (speed ∝ √wavelength).
    pub speed: f64,
    /// Picks each wave's direction and phase.
    pub seed: u32,
}

impl Ripples {
    /// Still water.
    pub const NONE: Ripples = Ripples {
        amplitude: 0.0,
        wavelength: 1.0,
        speed: 0.0,
        seed: 0,
    };
}

/// A water node's settings. World units throughout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// The water's rectangle from the node's origin; its top edge is the mirror line.
    pub size: (f64, f64),
    /// How much of the reflection shows at the line, 0 to 1.
    pub strength: f64,
    /// The depth over which the reflection falls to 1/e of its strength, above 0
    /// (`f64::INFINITY` for no fade).
    pub fade: f64,
    /// Multiplies the reflection (linear).
    pub tint: Color,
    /// Gloss blur: the reflection's blur radius per unit of distance from what it reflects
    /// (twice the depth), at least 0; 0 is a sharp mirror.
    pub gloss: f64,
    pub ripples: Ripples,
}

impl Water {
    /// A still, sharp, untinted mirror of half strength over a `size` rectangle, unfaded.
    pub fn new(size: (f64, f64)) -> Water {
        Water {
            size,
            strength: 0.5,
            fade: f64::INFINITY,
            tint: Color::WHITE,
            gloss: 0.0,
            ripples: Ripples::NONE,
        }
    }

    /// Size above 0; strength 0 to 1; fade above 0 (infinity allowed); tint finite and at least
    /// 0; gloss at least 0; ripples' amplitude at least 0, wavelength above 0, speed finite.
    pub fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !(positive(self.size.0) && positive(self.size.1)) {
            return Err(format!("water's size must be above 0, not {:?}", self.size));
        }
        if !(0.0..=1.0).contains(&self.strength) {
            return Err(format!(
                "water's strength must be 0 to 1, not {}",
                self.strength
            ));
        }
        if self.fade.is_nan() || self.fade <= 0.0 {
            return Err(format!("water's fade must be above 0, not {}", self.fade));
        }
        let t = self.tint;
        if ![t.r, t.g, t.b, t.a]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err(format!(
                "water's tint must be finite and at least 0, not {t:?}"
            ));
        }
        if !(self.gloss.is_finite() && self.gloss >= 0.0) {
            return Err(format!(
                "water's gloss must be at least 0, not {}",
                self.gloss
            ));
        }
        let r = self.ripples;
        if !(r.amplitude.is_finite() && r.amplitude >= 0.0) {
            return Err(format!(
                "a ripple amplitude must be at least 0, not {}",
                r.amplitude
            ));
        }
        if !positive(r.wavelength) {
            return Err(format!(
                "a ripple wavelength must be above 0, not {}",
                r.wavelength
            ));
        }
        if !r.speed.is_finite() {
            return Err(format!("a ripple speed must be finite, not {}", r.speed));
        }
        Ok(())
    }

    fn inside(&self, (x, y): (f64, f64)) -> bool {
        (0.0..=self.size.0).contains(&x) && (0.0..=self.size.1).contains(&y)
    }
}

/// Wave `i`'s direction along x: +1 or −1, from the seed.
pub fn wave_direction(r: &Ripples, i: usize) -> f64 {
    if random(r.seed, i as u32, 0, 0) < 0.5 {
        1.0
    } else {
        -1.0
    }
}

/// Wave `i`'s speed: the ripples' speed × √(its relative wavelength).
pub fn wave_speed(r: &Ripples, i: usize) -> f64 {
    r.speed * math::sqrt(RIPPLE_WAVES[i].0)
}

/// Wave `i`'s phase at `x` and `depth` at `time`: k·(x − direction·speed·time) +
/// [`RIPPLE_DEPTH`]·k·depth + a phase from the seed, k = 2π / its wavelength.
pub fn wave_phase(r: &Ripples, i: usize, x: f64, depth: f64, time: f64) -> f64 {
    let k = TAU / (r.wavelength * RIPPLE_WAVES[i].0);
    let travelled = wave_direction(r, i) * wave_speed(r, i) * time;
    k * (x - travelled) + RIPPLE_DEPTH * k * depth + TAU * random(r.seed, i as u32, 0, 1)
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ripples' offset at `x` and `depth` at `time`, in world units: for each wave, its
/// amplitude × sin(phase) down and half that × cos(phase) across, summed, times a smoothstep
/// fade-in over the first [`RIPPLE_EDGE`] amplitudes below the line.
pub fn ripple_offset(r: &Ripples, x: f64, depth: f64, time: f64) -> (f64, f64) {
    if r.amplitude == 0.0 {
        return (0.0, 0.0);
    }
    let edge = smoothstep(depth / (RIPPLE_EDGE * r.amplitude));
    if edge == 0.0 {
        return (0.0, 0.0);
    }
    let (mut dx, mut dy) = (0.0, 0.0);
    for (i, wave) in RIPPLE_WAVES.iter().enumerate() {
        let theta = wave_phase(r, i, x, depth, time);
        let a = r.amplitude * wave.1;
        dx += 0.5 * a * math::cos(theta);
        dy += a * math::sin(theta);
    }
    (dx * edge, dy * edge)
}

/// How much of the reflection shows at `depth`: strength × e^(−depth / fade), and 0 outside the
/// water's depth.
pub fn reflectance(w: &Water, depth: f64) -> f64 {
    if !(0.0..=w.size.1).contains(&depth) {
        return 0.0;
    }
    if w.fade == f64::INFINITY {
        return w.strength;
    }
    w.strength * math::exp(-depth / w.fade)
}

/// The reflection's blur radius at `depth`: gloss × the distance to what it reflects (2 × depth).
pub fn gloss_radius(w: &Water, depth: f64) -> f64 {
    w.gloss * 2.0 * depth
}

/// Where a point of the water reflects from, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    /// The point mirrored above the line, bent by the ripples; never below the line.
    pub source: (f64, f64),
    /// [`reflectance`] there.
    pub weight: f64,
    /// [`gloss_radius`] there.
    pub blur: f64,
}

/// The mirror at `p` in the water's space at `time`, or `None` outside the water. Things above
/// the screen don't reflect: the shader gives a source off the top of the viewport no weight.
pub fn mirror_at(w: &Water, p: (f64, f64), time: f64) -> Option<Mirror> {
    if !w.inside(p) {
        return None;
    }
    let depth = p.1;
    let (dx, dy) = ripple_offset(&w.ripples, p.0, depth, time);
    Some(Mirror {
        source: (p.0 + dx, (-depth + dy).min(0.0)),
        weight: reflectance(w, depth),
        blur: gloss_radius(w, depth),
    })
}

/// How far what's behind the water at `p` is seen shifted by refraction (the ripples' offset), or
/// `None` outside the water.
pub fn refraction_at(w: &Water, p: (f64, f64), time: f64) -> Option<(f64, f64)> {
    w.inside(p)
        .then(|| ripple_offset(&w.ripples, p.0, p.1, time))
}

/// A water pixel: what's behind it (refracted) mixed toward the tinted reflection by `weight`,
/// as the mirror pass's premultiplied "over" blend does: colour behind + (reflected × tint −
/// behind) × weight; alpha behind + (1 − behind) × weight. The tint's alpha is unused.
pub fn shade(behind: Color, reflected: Color, weight: f64, tint: Color) -> Color {
    let wt = weight as f32;
    let mix = |b: f32, r: f32, t: f32| b + (r * t - b) * wt;
    Color {
        r: mix(behind.r, reflected.r, tint.r),
        g: mix(behind.g, reflected.g, tint.g),
        b: mix(behind.b, reflected.b, tint.b),
        a: behind.a + (1.0 - behind.a) * wt,
    }
}

/// The size of one water instance in the vertex buffer.
pub const WATER_INSTANCE_BYTES: u64 = 136;

/// One water node as the GPU draws it: its ripple pass into the ripple buffer and its mirror
/// over the scene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterInstance {
    /// Maps the unit quad to logical viewport pixels (the node's affine × the water's size).
    pub affine: [f32; 6],
    /// Each ripple wave: k (2π / wavelength), its phase shift at this time (k × direction ×
    /// speed × time − the seeded phase, taken modulo 2π on the CPU so f32 keeps it exact), its
    /// amplitude, and 0. Phase = k·x − shift + [`RIPPLE_DEPTH`]·k·depth.
    pub waves: [[f32; 4]; 3],
    /// The node's linear part, carrying a ripple offset in its units to viewport pixels.
    pub node: [f32; 4],
    /// Strength, 1 / fade (0 for none), gloss × 2 × the node's drawn scale (blur pixels per unit
    /// of depth), and the ripples' fade-in depth ([`RIPPLE_EDGE`] × amplitude; 0 for still water).
    pub look: [f32; 4],
    /// The tint's colour, and 0.
    pub tint: [f32; 4],
    /// The water's size in its node's units, and 0, 0.
    pub size: [f32; 4],
}

impl WaterInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(WATER_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let rest = [&self.node, &self.look, &self.tint, &self.size];
        let values = self
            .affine
            .iter()
            .chain(self.waves.iter().flatten())
            .chain(rest.into_iter().flatten());
        for v in values {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// Wave `i`'s phase shift at `time`, as [`WaterInstance::waves`] carries it: [`wave_phase`] at
/// x = 0 and depth 0, negated, modulo 2π.
pub fn wave_shift(r: &Ripples, i: usize, time: f64) -> f64 {
    (-wave_phase(r, i, 0.0, 0.0, time)).rem_euclid(TAU)
}

/// A water node's instance: `node` maps its space to logical viewport pixels. Its gloss reaches
/// the GPU in pixels through the node's drawn scale.
pub fn water_instance(w: &Water, node: Affine, time: f64) -> WaterInstance {
    let quad = Affine {
        m: [w.size.0, 0.0, 0.0, w.size.1, 0.0, 0.0],
    };
    let r = &w.ripples;
    let mut waves = [[0.0; 4]; 3];
    if r.amplitude > 0.0 {
        for (i, wave) in RIPPLE_WAVES.iter().enumerate() {
            let k = TAU / (r.wavelength * wave.0);
            waves[i] = [
                k as f32,
                wave_shift(r, i, time) as f32,
                (r.amplitude * wave.1) as f32,
                0.0,
            ];
        }
    }
    let m = node.m;
    let drawn = crate::batch::scale(&m);
    let inverse_fade = if w.fade == f64::INFINITY {
        0.0
    } else {
        1.0 / w.fade
    };
    WaterInstance {
        affine: node.then_local(quad).m.map(|v| v as f32),
        waves,
        node: [m[0] as f32, m[1] as f32, m[2] as f32, m[3] as f32],
        look: [
            w.strength as f32,
            inverse_fade as f32,
            (w.gloss * 2.0 * drawn) as f32,
            (RIPPLE_EDGE * r.amplitude) as f32,
        ],
        tint: [w.tint.r, w.tint.g, w.tint.b, 0.0],
        size: [w.size.0 as f32, w.size.1 as f32, 0.0, 0.0],
    }
}
