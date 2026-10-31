//! Bloom (`DECISIONS.md`, "Bloom"): Jimenez's mip chain from Call of Duty: Advanced Warfare
//! (SIGGRAPH 2014), as LearnOpenGL's "Physically Based Bloom" describes it. The scene's bloom
//! source is soft-thresholded ([`prefilter`], Jasper Flick's curve) and downsampled with a
//! 13-tap filter ([`DOWNSAMPLE_WEIGHTS`]), the first step through a Karis average
//! ([`karis_weight`]) against fireflies, down a chain of half-size mips ([`mip_sizes`]); then
//! 3×3 tent upsamples ([`TENT_WEIGHTS`]) climb back, each added into the next larger mip. The
//! output pass adds `strength` times the chain averaged over its mips to the scene. HDR only.
//!
//! The functions here are the CPU reference for what the shaders compute.

use engine_core::timeline::Lerp;

/// Bloom settings. `strength` 0 is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// How much of the averaged chain is added, 0 to 1.
    pub strength: f64,
    /// The brightness (largest component, HDR) from which light blooms; 0 blooms everything.
    pub threshold: f64,
    /// How softly the threshold fades in, 0 (a hard knee) to 1.
    pub soft: f64,
    /// Mips in the chain from half resolution, 1 to 8 (fewer where it reaches 1×1 first).
    pub mips: u32,
    /// The upsample tent's radius in texture coordinates.
    pub radius: f64,
}

impl Bloom {
    pub const OFF: Bloom = Bloom {
        strength: 0.0,
        threshold: 1.0,
        soft: 0.5,
        mips: 6,
        radius: 0.005,
    };

    /// `strength` of bloom from `threshold`, with a half-soft knee, 6 mips and a 0.005 radius.
    pub fn new(strength: f64, threshold: f64) -> Self {
        Bloom {
            strength,
            threshold,
            ..Bloom::OFF
        }
    }

    pub fn is_on(&self) -> bool {
        self.strength > 0.0
    }

    /// Strength and softness 0 to 1, threshold finite and at least 0, mips 1 to 8, radius
    /// finite and above 0.
    pub fn check(&self) -> Result<(), String> {
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        if !unit(self.strength) {
            return Err(format!(
                "bloom strength must be 0 to 1, not {}",
                self.strength
            ));
        }
        if !(self.threshold.is_finite() && self.threshold >= 0.0) {
            return Err(format!(
                "a bloom threshold must be at least 0, not {}",
                self.threshold
            ));
        }
        if !unit(self.soft) {
            return Err(format!(
                "a bloom's soft knee must be 0 to 1, not {}",
                self.soft
            ));
        }
        if !(1..=8).contains(&self.mips) {
            return Err(format!("bloom mips must be 1 to 8, not {}", self.mips));
        }
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Err(format!(
                "a bloom radius must be above 0, not {}",
                self.radius
            ));
        }
        Ok(())
    }
}

impl Lerp for Bloom {
    /// The settings blended, the mips taken from `b`.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Bloom {
            strength: f64::lerp(&a.strength, &b.strength, t),
            threshold: f64::lerp(&a.threshold, &b.threshold, t),
            soft: f64::lerp(&a.soft, &b.soft, t),
            mips: b.mips,
            radius: f64::lerp(&a.radius, &b.radius, t),
        }
    }
}

/// Flick's soft threshold ("Bloom", Catlike Coding): with brightness `b` the largest component
/// and knee = threshold × soft, the curve `s = clamp(b - t + knee, 0, 2 knee)² / (4 knee)`, and
/// the color scaled by `max(s, b - t) / b`.
pub fn prefilter(c: [f32; 3], threshold: f32, soft: f32) -> [f32; 3] {
    let brightness = c[0].max(c[1]).max(c[2]);
    let knee = threshold * soft;
    let s = (brightness - threshold + knee).clamp(0.0, 2.0 * knee);
    let s = s * s / (4.0 * knee + 0.00001);
    let contribution = s.max(brightness - threshold) / brightness.max(0.00001);
    c.map(|v| v * contribution)
}

/// The Karis average's weight for a group of taps' color: `1 / (1 + luma)`, here the Rec. 709
/// luma of the linear color (LearnOpenGL takes it of the sRGB-encoded color; our choice keeps
/// it in linear light).
pub fn karis_weight(c: [f32; 3]) -> f32 {
    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    1.0 / (1.0 + luma)
}

/// The chain's mip sizes for a `target`: half its size (rounded up), halving again, up to
/// `mips` of them, stopping once a mip is 1×1.
pub fn mip_sizes(target: (u32, u32), mips: u32) -> Vec<(u32, u32)> {
    let half = |(w, h): (u32, u32)| (w.div_ceil(2).max(1), h.div_ceil(2).max(1));
    let mut sizes = Vec::new();
    let mut size = target;
    for _ in 0..mips {
        size = half(size);
        sizes.push(size);
        if size == (1, 1) {
            break;
        }
    }
    sizes
}

/// The 13-tap downsample: offsets in source texels and weights (LearnOpenGL: the center
/// 0.125, the outer corners 0.03125, the outer edges 0.0625, the inner corners 0.125).
pub const DOWNSAMPLE_WEIGHTS: [((f32, f32), f32); 13] = [
    ((-2.0, -2.0), 0.03125),
    ((0.0, -2.0), 0.0625),
    ((2.0, -2.0), 0.03125),
    ((-2.0, 0.0), 0.0625),
    ((0.0, 0.0), 0.125),
    ((2.0, 0.0), 0.0625),
    ((-2.0, 2.0), 0.03125),
    ((0.0, 2.0), 0.0625),
    ((2.0, 2.0), 0.03125),
    ((-1.0, -1.0), 0.125),
    ((1.0, -1.0), 0.125),
    ((-1.0, 1.0), 0.125),
    ((1.0, 1.0), 0.125),
];

/// The 3×3 tent upsample: offsets in units of the radius and weights (1 2 1, 2 4 2, 1 2 1
/// over 16).
pub const TENT_WEIGHTS: [((f32, f32), f32); 9] = [
    ((-1.0, -1.0), 0.0625),
    ((0.0, -1.0), 0.125),
    ((1.0, -1.0), 0.0625),
    ((-1.0, 0.0), 0.125),
    ((0.0, 0.0), 0.25),
    ((1.0, 0.0), 0.125),
    ((-1.0, 1.0), 0.0625),
    ((0.0, 1.0), 0.125),
    ((1.0, 1.0), 0.0625),
];
