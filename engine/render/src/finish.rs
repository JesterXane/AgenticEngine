//! The final pass (`DECISIONS.md`, "Final pass"): the scene (with bloom) times 2^exposure,
//! tone mapped ([`tone_map`]), encoded to sRGB and graded by a mix of two 3D LUTs
//! ([`crate::lut`]), vignetted ([`vignette_amount`]) and dithered ([`ign`]). The UI draws after
//! it, untouched. The scene keeps the [`Finish`] settings and blends them between steps.
//!
//! The functions here are the CPU reference for what the shader computes.

use crate::color::Color;
use crate::lut::LutId;
use engine_core::timeline::Lerp;

/// A grade: a mix from one LUT to another (the same LUT twice for one grade).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub from: LutId,
    pub to: LutId,
    /// 0 (all `from`) to 1 (all `to`).
    pub mix: f64,
}

impl Grade {
    /// One LUT on its own.
    pub fn one(lut: LutId) -> Grade {
        Grade {
            from: lut,
            to: lut,
            mix: 0.0,
        }
    }
}

/// A vignette: toward `color` by up to `strength`, from `radius` (0 the middle, 1 the middle of
/// each edge) over `softness`, in an ellipse shaped to the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vignette {
    pub strength: f64,
    pub radius: f64,
    pub softness: f64,
    /// Linear; alpha is ignored.
    pub color: Color,
}

impl Lerp for Vignette {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Vignette {
            strength: f64::lerp(&a.strength, &b.strength, t),
            radius: f64::lerp(&a.radius, &b.radius, t),
            softness: f64::lerp(&a.softness, &b.softness, t),
            color: Color::lerp(&a.color, &b.color, t),
        }
    }
}

/// The final pass's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    /// Stops: the scene is multiplied by 2^exposure before tone mapping.
    pub exposure: f64,
    /// Tone map in HDR (and in 8-bit's final pass). Off clamps at 1.
    pub tone_map: bool,
    /// Dither by ±0.5 of an 8-bit level.
    pub dither: bool,
    pub grade: Option<Grade>,
    pub vignette: Option<Vignette>,
}

impl Finish {
    /// Tone mapped and dithered, nothing else.
    pub const DEFAULT: Finish = Finish {
        exposure: 0.0,
        tone_map: true,
        dither: true,
        grade: None,
        vignette: None,
    };

    /// Whether 8-bit frames need the final pass: an exposure, a grade or a vignette.
    pub fn needs_8_bit_pass(&self) -> bool {
        self.exposure != 0.0 || self.grade.is_some() || self.vignette.is_some() || self.dither
    }

    /// Exposure finite; a grade's mix 0 to 1; a vignette's strength 0 to 1, radius at least 0,
    /// softness above 0 and color finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !self.exposure.is_finite() {
            return Err(format!("exposure must be finite, not {}", self.exposure));
        }
        if let Some(g) = self.grade
            && !(0.0..=1.0).contains(&g.mix)
        {
            return Err(format!("a grade's mix must be 0 to 1, not {}", g.mix));
        }
        if let Some(v) = self.vignette {
            if !(0.0..=1.0).contains(&v.strength) {
                return Err(format!(
                    "a vignette's strength must be 0 to 1, not {}",
                    v.strength
                ));
            }
            if !(v.radius.is_finite() && v.radius >= 0.0) {
                return Err(format!(
                    "a vignette's radius must be at least 0, not {}",
                    v.radius
                ));
            }
            if !(v.softness.is_finite() && v.softness > 0.0) {
                return Err(format!(
                    "a vignette's softness must be above 0, not {}",
                    v.softness
                ));
            }
            let c = v.color;
            if ![c.r, c.g, c.b].iter().all(|x| x.is_finite() && *x >= 0.0) {
                return Err(format!("a vignette's color must be at least 0, not {c:?}"));
            }
        }
        Ok(())
    }
}

impl Lerp for Finish {
    /// Exposure blends; a grade blends its mix when both have the same LUTs, a vignette its
    /// settings when both have one; otherwise `b`'s.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let grade = match (a.grade, b.grade) {
            (Some(x), Some(y)) if x.from == y.from && x.to == y.to => Some(Grade {
                mix: f64::lerp(&x.mix, &y.mix, t),
                ..y
            }),
            _ => b.grade,
        };
        let vignette = match (a.vignette, b.vignette) {
            (Some(x), Some(y)) => Some(Vignette::lerp(&x, &y, t)),
            _ => b.vignette,
        };
        Finish {
            exposure: f64::lerp(&a.exposure, &b.exposure, t),
            grade,
            vignette,
            ..*b
        }
    }
}

/// Where highlight compression starts (Khronos PBR Neutral: 0.8 - F90).
pub const COMPRESSION_START: f32 = 0.76;
/// How fast compressed highlights desaturate (Khronos PBR Neutral).
pub const DESATURATION: f32 = 0.15;

/// Khronos PBR Neutral without its 0.04 offset: colors whose largest component is at most
/// 0.76 pass through; brighter ones are compressed below 1 toward white, without hue shifts.
pub fn tone_map(c: [f32; 3]) -> [f32; 3] {
    let (ks, kd) = (COMPRESSION_START, DESATURATION);
    let p = c[0].max(c[1]).max(c[2]);
    if p <= ks {
        return c;
    }
    let pn = 1.0 - (1.0 - ks) * (1.0 - ks) / (p + 1.0 - 2.0 * ks);
    let g = 1.0 / (kd * (p - pn) + 1.0);
    c.map(|v| v * pn / p * g + pn * (1.0 - g))
}

/// Jimenez's interleaved gradient noise at pixel (x, y), 0 to 1: `fract(52.9829189 *
/// fract(0.06711056 x + 0.00583715 y))`.
#[expect(
    clippy::excessive_precision,
    reason = "Jimenez's constants as published; f32 rounds them"
)]
pub fn ign(x: u32, y: u32) -> f32 {
    let inner = 0.06711056 * x as f32 + 0.00583715 * y as f32;
    let f = 52.9829189 * (inner - inner.floor());
    f - f.floor()
}

/// The dither's offset in levels for a value `v` (0 to 1, in the space it's quantized in) at
/// `levels` levels (255 for 8 bits, 1023 for 10), from a noise value `u` in [0, 1) ([`ign`]).
/// Triangular on [-1, 1) by the triangle's inverse CDF, blended to uniform `u - 0.5` within half
/// a level of 0 and of 1 so black and white stay exact (Mikkel Gjøl, "Banding in Games: A Noisy
/// Rant", rev. 5; `DECISIONS.md`, "3b-P gate, the triangular dither").
pub fn dither_offset(u: f32, v: f32, levels: f32) -> f32 {
    let u = f64::from(u);
    let triangular = if u < 0.5 {
        engine_core::math::sqrt(2.0 * u) - 1.0
    } else {
        1.0 - engine_core::math::sqrt(2.0 - 2.0 * u)
    };
    let uniform = u - 0.5;
    let half = 0.5 / f64::from(levels);
    let v = f64::from(v);
    let low = (v / half).clamp(0.0, 1.0);
    let high = 1.0 - ((v - (1.0 - half)) / half).clamp(0.0, 1.0);
    let t = low.min(high);
    (uniform + (triangular - uniform) * t) as f32
}

/// How far the vignette pulls a pixel at `uv` (0 to 1 across the screen) toward its color.
pub fn vignette_amount((u, v): (f32, f32), vignette: &Vignette) -> f32 {
    let (dx, dy) = ((u - 0.5) * 2.0, (v - 0.5) * 2.0);
    let d = (dx * dx + dy * dy).sqrt();
    let (lo, hi) = (
        vignette.radius as f32,
        (vignette.radius + vignette.softness) as f32,
    );
    let t = ((d - lo) / (hi - lo)).clamp(0.0, 1.0);
    vignette.strength as f32 * t * t * (3.0 - 2.0 * t)
}

/// Half-float bits as an f32 (exactly: every half is an f32), for reading float targets back.
pub fn f16_value(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let mantissa = (bits & 0x3ff) as f32;
    // 2^n, exactly, for the exponents halves have.
    let two_to = |n: i32| f32::from_bits(((n + 127) as u32) << 23);
    let magnitude = match exponent {
        0 => mantissa * two_to(-24),
        0x1f if mantissa == 0.0 => f32::INFINITY,
        0x1f => f32::NAN,
        e => (1.0 + mantissa / 1024.0) * two_to(e - 15),
    };
    sign * magnitude
}

/// An f32 as half-float bits, rounded to nearest (ties to even), for LUT textures. Values past
/// the half range become infinity.
pub fn f16_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let mantissa = bits & 0x7f_ffff;
    if exponent == 0xff {
        return sign | 0x7c00 | if mantissa != 0 { 0x200 } else { 0 };
    }
    let e = exponent - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        // Subnormal halves (or zero).
        if e < -10 {
            return sign;
        }
        let m = mantissa | 0x80_0000;
        let shift = (14 - e) as u32;
        let half = m >> shift;
        let rest = m & ((1 << shift) - 1);
        let midpoint = 1 << (shift - 1);
        let round = rest > midpoint || (rest == midpoint && half & 1 == 1);
        return sign | (half + round as u32) as u16;
    }
    let half = ((e as u32) << 10) | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    let round = rest > 0x1000 || (rest == 0x1000 && half & 1 == 1);
    sign | (half + round as u32) as u16
}
