//! The book's pictures, made at load (track F step 4; `DECISIONS.md`, 2026-11-30, "Track F: the
//! plan"): the paper's grain laid over the whole view, the stack of pages at the book's edge, the
//! gutter's shadow where the book folds, and the facing page past it. Moved out of bar-test's and
//! lanternfold's `vignette.rs` unchanged; where each is placed stays the game's.

use engine_render::image::Image;

fn ramp(t: f64) -> f64 {
    crate::Curve::Smooth.at(t)
}

/// The grain's picture's size in the games (stretched over the view).
pub const GRAIN_SIZE: (u32, u32) = (1024, 576);
/// The games' page edge's width.
pub const PAGE_EDGE: u32 = 28;
/// The facing page's paper in the dusk (dimmer than the painted page's cream, unpainted).
pub const FACING_PAPER: [f64; 3] = [118.0, 110.0, 92.0];

/// A hash of `(x, y, seed)` to 0..1, for the paper's procedural pictures.
pub fn noise(x: u32, y: u32, seed: u32) -> f64 {
    let mut h = x
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(y.wrapping_mul(0xd816_3841))
        .wrapping_add(seed.wrapping_mul(0xcb1a_b31f));
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    f64::from(h & 0xffff) / 65535.0
}

/// Smooth noise: `noise` at the corners of `cell`-pixel cells, eased between them.
pub fn smooth(x: u32, y: u32, cell: u32, seed: u32) -> f64 {
    let (cx, cy) = (x / cell, y / cell);
    let (fx, fy) = (
        ramp(f64::from(x % cell) / f64::from(cell)),
        ramp(f64::from(y % cell) / f64::from(cell)),
    );
    let at = |i: u32, j: u32| noise(cx + i, cy + j, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// The paper's grain: a fine tooth over a broad mottling, light and dark, mostly clear.
pub fn grain(size: (u32, u32)) -> Result<Image, String> {
    let (w, h) = size;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let tooth = smooth(x, y, 2, 1) - 0.5;
            let mottle = smooth(x, y, 24, 5) - 0.5;
            let v = tooth * 0.9 + mottle * 0.25;
            let (shade, a) = if v >= 0.0 {
                (250u8, (v * 255.0).min(255.0) as u8)
            } else {
                (60u8, (-v * 255.0).min(255.0) as u8)
            };
            rgba.extend([shade, shade.saturating_sub(12), shade.saturating_sub(30), a]);
        }
    }
    Image::new((w, h), rgba)
}

/// The stack of pages at the book's edge, `width` wide: cream, ruled with fine darker page lines, 8
/// tall (stretched).
pub fn pages(width: u32) -> Result<Image, String> {
    let (w, h) = (width, 8u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..h {
        for x in 0..w {
            let line = x % 4 == 3 || noise(x, 0, 11) > 0.85;
            let (r, g, b) = if line {
                (170, 155, 128)
            } else {
                (236, 226, 200)
            };
            rgba.extend([r, g, b, 255]);
        }
    }
    Image::new((w, h), rgba)
}

/// The gutter's shadow over the page as it curves down into the fold: clear, then deepening
/// slowly and more steeply toward the crease, eased at both ends as a curve's falling light is.
pub fn gutter() -> Result<Image, String> {
    let w = 128u32;
    let mut rgba = Vec::with_capacity((w * 4 * 4) as usize);
    for _ in 0..4 {
        for x in 0..w {
            let t = f64::from(x) / f64::from(w - 1);
            let shade = 0.96 * engine_core::math::pow(ramp(t), 1.4);
            rgba.extend([10, 12, 22, (shade * 255.0).round() as u8]);
        }
    }
    Image::new((w, 4), rgba)
}

/// The facing page past the fold, its paper `paper`: rising out of the crease's dark, its paper
/// catching the light as it curves up, then lying flat and plain (the next spread, unpainted).
pub fn facing(paper: [f64; 3]) -> Result<Image, String> {
    let w = 128u32;
    let dark = [10.0, 12.0, 22.0];
    let mut rgba = Vec::with_capacity((w * 4 * 4) as usize);
    for _ in 0..4 {
        for x in 0..w {
            let t = f64::from(x) / f64::from(w - 1);
            // Out of the crease over the first eighth, a soft highlight where it turns, then flat.
            let rise = ramp(t / 0.12);
            let turn = 0.12 * (1.0 - ((t - 0.16) / 0.1).abs()).max(0.0);
            for c in 0..3 {
                let v = dark[c] + (paper[c] - dark[c]) * rise + 255.0 * turn * rise;
                rgba.push(v.round().clamp(0.0, 255.0) as u8);
            }
            rgba.push(255);
        }
    }
    Image::new((w, 4), rgba)
}
