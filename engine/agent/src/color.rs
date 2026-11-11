//! OKLab colour and the ΔEOK distance, for the critics (track G, M15 wave 2; `DECISIONS.md`,
//! 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q24 and Q25).
//!
//! - **OKLab** is Björn Ottosson's: linear sRGB times a matrix, a cube root of each of the
//!   three, then a second matrix ("A perceptual color space for image processing",
//!   https://bottosson.github.io/posts/oklab/, read 2026-11-10). The constants below are the
//!   ones in that page's `linear_srgb_to_oklab`, digit for digit; the page says its matrices
//!   were updated on 2021-01-25, and offers the code as public domain or under MIT.
//! - **The cube root** is `engine_core::math::cbrt`, which is libm's, so a critic's numbers are
//!   the same bits on every target and can go into provenance (Q25).
//! - **sRGB to linear light** is the IEC 61966-2-1 transfer function, as
//!   `engine/render/src/color.rs` has it (linear below 0.04045, otherwise
//!   `((c + 0.055) / 1.055)^2.4`), read from a 256-entry table for 8-bit input (Q25).
//! - **ΔEOK** is the straight-line distance in OKLab (CSS Color 4, section 20,
//!   https://www.w3.org/TR/css-color-4/). Checks use it (Q24). ΔEOK2 and ΔEOKr2 come with the
//!   calibration report, which shows all three side by side.
//!
//! Everything is f64. Alpha is the critics' business, not this module's.

use crate::bible::{Metric, Srgb8};
use engine_core::math::{cbrt, pow, sqrt};
use std::sync::OnceLock;

/// A colour in OKLab: lightness from 0 (black) to 1 (white), and two axes, green to red (`a`)
/// and blue to yellow (`b`), both 0 for a grey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklab {
    pub l: f64,
    pub a: f64,
    pub b: f64,
}

/// One 8-bit sRGB channel as linear light, from 0 to 1. The table is built once, with the
/// engine's libm power function, so it is the same on every target.
pub fn linear(byte: u8) -> f64 {
    static TABLE: OnceLock<[f64; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut table = [0.0; 256];
        for byte in 0..=255u8 {
            let c = f64::from(byte) / 255.0;
            table[usize::from(byte)] = if c <= 0.04045 {
                c / 12.92
            } else {
                pow((c + 0.055) / 1.055, 2.4)
            };
        }
        table
    });
    table[usize::from(byte)]
}

impl Oklab {
    /// A colour given as linear-light sRGB.
    pub fn from_linear(r: f64, g: f64, b: f64) -> Oklab {
        let l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
        let m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
        let s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
        Oklab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    /// An 8-bit sRGB colour.
    pub fn from_srgb8(colour: Srgb8) -> Oklab {
        Oklab::from_linear(linear(colour.r), linear(colour.g), linear(colour.b))
    }

    /// How far the colour is from grey: the length of `a` and `b`.
    pub fn chroma(self) -> f64 {
        sqrt(self.a * self.a + self.b * self.b)
    }
}

/// ΔEOK: the straight-line distance between two colours in OKLab.
pub fn delta_e_ok(one: Oklab, other: Oklab) -> f64 {
    let (l, a, b) = (one.l - other.l, one.a - other.a, one.b - other.b);
    sqrt(l * l + a * a + b * b)
}

impl Metric {
    /// The distance between two colours already in OKLab, in this metric.
    pub fn between(self, one: Oklab, other: Oklab) -> f64 {
        match self {
            Metric::DeltaEOk => delta_e_ok(one, other),
        }
    }

    /// The distance between two sRGB colours in this metric.
    pub fn distance(self, one: Srgb8, other: Srgb8) -> f64 {
        self.between(Oklab::from_srgb8(one), Oklab::from_srgb8(other))
    }
}
