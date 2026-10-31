//! Colors in linear light with premultiplied alpha (`DECISIONS.md`, "Render API"): blending
//! premultiplied colors avoids dark fringes on scaled painted edges, and one blend mode covers
//! normal and additive drawing. Output is converted to sRGB.
//!
//! The sRGB transfer function is the IEC 61966-2-1 one (linear below 0.04045, otherwise
//! `((c + 0.055) / 1.055)^2.4`), computed with the engine's libm functions.

use engine_core::math::{exp2, log2};
use engine_core::timeline::Lerp;

/// A linear-light color with premultiplied alpha, each component usually in [0, 1]. Color
/// above 1 is light brighter than white: kept in HDR, clamped by 8-bit targets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

fn pow(x: f64, y: f64) -> f64 {
    if x <= 0.0 { 0.0 } else { exp2(y * log2(x)) }
}

fn decode(srgb: f64) -> f64 {
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        pow((srgb + 0.055) / 1.055, 2.4)
    }
}

fn encode(linear: f64) -> f64 {
    if linear <= 0.0031308 {
        linear * 12.92
    } else {
        1.055 * pow(linear, 1.0 / 2.4) - 0.055
    }
}

fn to_byte(unit: f64) -> u8 {
    (unit.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Color {
    pub const TRANSPARENT: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    pub const WHITE: Color = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    pub const BLACK: Color = Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    /// Light added over whatever is beneath (premultiplied with alpha 0): Hollow Knight's
    /// "soft transparent shapes". Above 1 is light brighter than white, kept in HDR.
    pub fn glow(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b, a: 0.0 }
    }

    /// From straight (not premultiplied) linear components.
    pub fn linear(r: f32, g: f32, b: f32, a: f32) -> Self {
        Color {
            r: r * a,
            g: g * a,
            b: b * a,
            a,
        }
    }

    /// From straight sRGB bytes, as image editors and CSS give them.
    pub fn srgb8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let channel = |v: u8| decode(v as f64 / 255.0) as f32;
        Color::linear(channel(r), channel(g), channel(b), a as f32 / 255.0)
    }

    /// Straight sRGB bytes.
    pub fn to_srgb8(self) -> [u8; 4] {
        if self.a <= 0.0 {
            return [0, 0, 0, 0];
        }
        let a = self.a as f64;
        let channel = |v: f32| to_byte(encode(v as f64 / a));
        [
            channel(self.r),
            channel(self.g),
            channel(self.b),
            to_byte(a),
        ]
    }

    /// Componentwise product, for tinting: premultiplied colors multiply directly.
    /// Encodes the premultiplied components as they are, without dividing by alpha: the bytes
    /// of a premultiplied sRGB texel, which decodes back to these linear values.
    pub fn to_srgb8_premultiplied(self) -> [u8; 4] {
        let channel = |v: f32| to_byte(encode(v as f64));
        [
            channel(self.r),
            channel(self.g),
            channel(self.b),
            to_byte(self.a as f64),
        ]
    }

    pub fn multiply(self, other: Color) -> Color {
        Color {
            r: self.r * other.r,
            g: self.g * other.g,
            b: self.b * other.b,
            a: self.a * other.a,
        }
    }
}

impl Lerp for Color {
    /// Componentwise, premultiplied.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Color {
            r: f32::lerp(&a.r, &b.r, t),
            g: f32::lerp(&a.g, &b.g, t),
            b: f32::lerp(&a.b, &b.b, t),
            a: f32::lerp(&a.a, &b.a, t),
        }
    }
}
