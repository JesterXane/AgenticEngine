//! The near-duplicate check (track G, M15 wave 2): how alike two pictures are, by SSIM on small
//! grey versions of them, and which kept master a picture is most like.
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q23 C (a
//! near-duplicate check among kept assets, SSIM on grey thumbnails), and 2026-11-11, "Track G,
//! M15 the near-duplicate check" (sheet tiles are compared with the masters too; a match is
//! labelled and blocks nothing; the line for a match starts as the builder's guess).
//!
//! SSIM is from Z. Wang, A. C. Bovik, H. R. Sheikh and E. P. Simoncelli, "Image quality
//! assessment: from error visibility to structural similarity", IEEE Transactions on Image
//! Processing 13(4), 2004, and the authors' page, <https://www.cns.nyu.edu/~lcv/ssim/>. This
//! code is written from the published formula. None of the authors' MATLAB program is copied:
//! its header restricts that program to educational and research use (read 2026-11-11, and
//! recorded in the same `DECISIONS.md` row). The settings below are the ones the paper and the
//! page give.

use crate::check::{Finding, Outcome, Report};
use crate::critic::{lines_of, outcome_of};
use crate::provenance::CriticOutcome;
use engine_core::math::exp;

/// The side of the square window each local comparison is made in, in pixels.
pub const WINDOW: usize = 11;
/// The standard deviation of the window's Gaussian weights, in pixels.
pub const SIGMA: f64 = 1.5;
/// The two small constants that keep the measure steady where a window is nearly black or
/// nearly flat: `C1 = (K1 L)^2` and `C2 = (K2 L)^2`.
pub const K1: f64 = 0.01;
pub const K2: f64 = 0.03;
/// The largest grey level, `L`.
pub const LEVELS: f64 = 255.0;

/// The grey level shown through an image's clear pixels when it is made grey. The number is the
/// builder's.
pub const GROUND: u8 = 128;

/// From this similarity up, two pictures are called nearly the same. A STARTING NUMBER THAT IS
/// THE BUILDER'S GUESS (`DECISIONS.md`, 2026-11-11, "Track G, M15 the near-duplicate check"):
/// no published number was found, and it is to be revisited in the calibration report once the
/// game has real keeps.
pub const NEAR_DUPLICATE: f64 = 0.95;

/// The check's name in a provenance log.
pub const DUPLICATE: &str = "duplicate";

/// Raised whenever the measuring here changes, so a log says which measuring made its numbers.
pub const DUPLICATE_VERSION: u32 = 1;

/// A picture as grey levels from 0 to 255, row by row, with which of its pixels show anything
/// of the image and which are only the ground seen through it.
#[derive(Clone, Debug, PartialEq)]
pub struct Grey {
    width: usize,
    height: usize,
    levels: Vec<f64>,
    seen: Vec<bool>,
}

/// How many times smaller a picture is made before it is compared: `F = max(1, round(N / 256))`
/// with `N` its shorter side, as the authors' page suggests.
pub fn shrink_factor(width: usize, height: usize) -> usize {
    let shorter = width.min(height);
    // Rounded to the nearest, halves up.
    ((2 * shorter + 256) / 512).max(1)
}

impl Grey {
    /// A grey picture from its levels, every pixel of it seen.
    pub fn new(width: usize, height: usize, levels: Vec<f64>) -> Result<Grey, String> {
        if levels.len() != width * height {
            return Err(format!(
                "{} levels aren't a picture {width} by {height}",
                levels.len()
            ));
        }
        Ok(Grey {
            width,
            height,
            seen: vec![true; levels.len()],
            levels,
        })
    }

    /// The grey picture SSIM compares, from an RGBA8 image with straight alpha.
    ///
    /// Each pixel's grey is `0.299 R + 0.587 G + 0.114 B` of its 8-bit values, shown over
    /// [`GROUND`] by its alpha. The picture is then made [`shrink_factor`] times smaller, each
    /// new pixel the mean of the block it covers; a last partial block is dropped. A pixel is
    /// seen if any pixel it was made from had any alpha.
    ///
    /// The weights are the usual ones for luma. The authors' page says only that MATLAB's
    /// `rgb2gray` was used for colour images; that these are its weights is not confirmed. The
    /// ground and the plain block mean are the builder's.
    pub fn from_rgba(rgba: &[u8], size: (u32, u32)) -> Result<Grey, String> {
        let (width, height) = (size.0 as usize, size.1 as usize);
        if rgba.len() != width * height * 4 {
            return Err(format!(
                "{} bytes aren't the pixels of an image {} by {}",
                rgba.len(),
                size.0,
                size.1
            ));
        }
        let full: Vec<f64> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| {
                let grey = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
                (grey * f64::from(a) + f64::from(GROUND) * f64::from(255 - a)) / 255.0
            })
            .collect();
        let visible: Vec<bool> = rgba.as_chunks::<4>().0.iter().map(|p| p[3] > 0).collect();
        let factor = shrink_factor(width, height);
        if factor == 1 {
            return Ok(Grey {
                width,
                height,
                levels: full,
                seen: visible,
            });
        }
        let (small_w, small_h) = (width / factor, height / factor);
        let mut levels = Vec::with_capacity(small_w * small_h);
        let mut seen = Vec::with_capacity(small_w * small_h);
        for y in 0..small_h {
            for x in 0..small_w {
                let mut sum = 0.0;
                let mut any = false;
                for dy in 0..factor {
                    for dx in 0..factor {
                        let at = (y * factor + dy) * width + x * factor + dx;
                        sum += full[at];
                        any |= visible[at];
                    }
                }
                levels.push(sum / (factor * factor) as f64);
                seen.push(any);
            }
        }
        Ok(Grey {
            width: small_w,
            height: small_h,
            levels,
            seen,
        })
    }

    /// The picture's width and height.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// The levels, row by row.
    pub fn levels(&self) -> &[f64] {
        &self.levels
    }
}

/// The window's weights along one side: a Gaussian of [`SIGMA`], adding up to 1. The square
/// window is these along each side, multiplied.
fn weights() -> [f64; WINDOW] {
    let mut weights = [0.0; WINDOW];
    let middle = (WINDOW / 2) as f64;
    let mut total = 0.0;
    for (place, weight) in weights.iter_mut().enumerate() {
        let from_middle = place as f64 - middle;
        *weight = exp(-(from_middle * from_middle) / (2.0 * SIGMA * SIGMA));
        total += *weight;
    }
    for weight in &mut weights {
        *weight /= total;
    }
    weights
}

/// The weighted mean of `values` in every window that fits wholly inside the picture: along the
/// rows first, then down the columns.
fn windowed(values: &[f64], width: usize, height: usize, weights: &[f64; WINDOW]) -> Vec<f64> {
    let (out_w, out_h) = (width - WINDOW + 1, height - WINDOW + 1);
    let mut rows = vec![0.0; out_w * height];
    for y in 0..height {
        for x in 0..out_w {
            let mut sum = 0.0;
            for (k, weight) in weights.iter().enumerate() {
                sum += weight * values[y * width + x + k];
            }
            rows[y * out_w + x] = sum;
        }
    }
    let mut out = vec![0.0; out_w * out_h];
    for y in 0..out_h {
        for x in 0..out_w {
            let mut sum = 0.0;
            for (k, weight) in weights.iter().enumerate() {
                sum += weight * rows[(y + k) * out_w + x];
            }
            out[y * out_w + x] = sum;
        }
    }
    out
}

/// Whether each window that fits inside the picture holds any pixel that is `true` in `either`.
fn any_in_window(either: &[bool], width: usize, height: usize) -> Vec<bool> {
    let (out_w, out_h) = (width - WINDOW + 1, height - WINDOW + 1);
    let mut rows = vec![false; out_w * height];
    for y in 0..height {
        for x in 0..out_w {
            rows[y * out_w + x] = (0..WINDOW).any(|k| either[y * width + x + k]);
        }
    }
    let mut out = vec![false; out_w * out_h];
    for y in 0..out_h {
        for x in 0..out_w {
            out[y * out_w + x] = (0..WINDOW).any(|k| rows[(y + k) * out_w + x]);
        }
    }
    out
}

/// The mean SSIM of two grey pictures, from the paper's formula: in each window that fits
/// inside the pictures, with Gaussian weights,
/// `((2 m1 m2 + C1)(2 s12 + C2)) / ((m1^2 + m2^2 + C1)(s1^2 + s2^2 + C2))`,
/// where `m` are the weighted means, `s^2` the weighted variances and `s12` the weighted
/// covariance; then the mean over the windows. 1 is identical. None if the pictures differ in
/// size, or are smaller than one window.
///
/// THE BUILDER'S ADDITION to the paper's mean: a window in which neither picture shows anything
/// (clear ground in both) is left out, so two cut-outs aren't called alike for sharing
/// emptiness. Seen on real cut-outs on 2026-11-11: with every window counted, different street
/// lanterns scored 0.85 to 0.91 against each other, most of each picture being clear. For
/// pictures with nothing clear every window counts, and this is the paper's plain mean. None
/// too if no window is left.
pub fn ssim(one: &Grey, two: &Grey) -> Option<f64> {
    if one.size() != two.size() || one.width < WINDOW || one.height < WINDOW {
        return None;
    }
    let (width, height) = one.size();
    let weights = weights();
    let product =
        |a: &[f64], b: &[f64]| -> Vec<f64> { a.iter().zip(b).map(|(p, q)| p * q).collect() };
    let m1 = windowed(&one.levels, width, height, &weights);
    let m2 = windowed(&two.levels, width, height, &weights);
    let s11 = windowed(&product(&one.levels, &one.levels), width, height, &weights);
    let s22 = windowed(&product(&two.levels, &two.levels), width, height, &weights);
    let s12 = windowed(&product(&one.levels, &two.levels), width, height, &weights);
    let c1 = (K1 * LEVELS) * (K1 * LEVELS);
    let c2 = (K2 * LEVELS) * (K2 * LEVELS);
    let either: Vec<bool> = one
        .seen
        .iter()
        .zip(&two.seen)
        .map(|(p, q)| *p || *q)
        .collect();
    let counted = any_in_window(&either, width, height);
    let mut total = 0.0;
    let mut windows = 0u64;
    for i in 0..m1.len() {
        if !counted[i] {
            continue;
        }
        windows += 1;
        let (a, b) = (m1[i], m2[i]);
        let (var1, var2, cov) = (s11[i] - a * a, s22[i] - b * b, s12[i] - a * b);
        total +=
            ((2.0 * a * b + c1) * (2.0 * cov + c2)) / ((a * a + b * b + c1) * (var1 + var2 + c2));
    }
    (windows > 0).then(|| total / windows as f64)
}

/// Which kept master a picture is most like, and whether that is near enough to say so.
#[derive(Clone, Debug, PartialEq)]
pub struct DuplicateReading {
    /// The master the picture is most like, by name, and the similarity. None with no master of
    /// its size to compare with.
    pub nearest: Option<(String, f64)>,
    pub report: Report,
}

impl DuplicateReading {
    /// Report where the picture is nearly the same as a master, or pass. It never fails.
    pub fn outcome(&self) -> CriticOutcome {
        outcome_of(&self.report)
    }

    /// `ssim`, where there was a master to compare with.
    pub fn measures(&self) -> Vec<(&'static str, f64)> {
        self.nearest
            .iter()
            .map(|(_, score)| ("ssim", *score))
            .collect()
    }

    /// One line per finding for a `critic` event.
    pub fn finding_lines(&self) -> Vec<String> {
        lines_of(&self.report)
    }
}

/// Compares a picture with each of `masters` (a name and a grey picture apiece) and names the
/// one it is most like; of two equally like, the first. Masters of another size are passed
/// over. From [`NEAR_DUPLICATE`] up it says so, as a report under the key `near_duplicate`:
/// nothing is blocked (`DECISIONS.md`, 2026-11-11, "Track G, M15 the near-duplicate check").
pub fn duplicate_report(picture: &Grey, masters: &[(&str, &Grey)]) -> DuplicateReading {
    let mut nearest: Option<(String, f64)> = None;
    for (name, master) in masters {
        if let Some(score) = ssim(picture, master)
            && nearest.as_ref().is_none_or(|(_, most)| score > *most)
        {
            nearest = Some(((*name).to_owned(), score));
        }
    }
    let findings = nearest
        .iter()
        .filter(|(_, score)| *score >= NEAR_DUPLICATE)
        .map(|(name, score)| Finding {
            rule: "near_duplicate".to_owned(),
            line: 0,
            outcome: Outcome::Report,
            message: format!(
                "nearly the same as `{name}`: similarity {score:.3}, at or above {NEAR_DUPLICATE:.3}, a starting line that is the builder's guess"
            ),
        })
        .collect();
    DuplicateReading {
        nearest,
        report: Report { findings },
    }
}
