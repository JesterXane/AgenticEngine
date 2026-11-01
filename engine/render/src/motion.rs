//! Motion blur (`DECISIONS.md`, "Motion blur"; native tier: backends other than GL): each item
//! carries its step's motion (the current step's affine minus the previous one's, [`step_motion`])
//! and a blurred layer group writes each pixel's motion beside its color. The group's target is
//! then blurred along the largest motion among each pixel's 8×8 tile and its neighbours, by
//! `shutter` of a step, in `2 × samples + 1` equal taps centred on the pixel ([`motion_taps`]).
//!
//! The functions here are the CPU reference for what the shaders compute.

use crate::transform::Affine;
use engine_core::timeline::Lerp;

/// The side of the tiles the blur's velocity is dilated over, in pixels.
pub const MOTION_TILE: u32 = 8;

/// Motion blur settings. Shutter 0 is off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionBlur {
    /// How much of a simulation step's motion each pixel is blurred over, 0 to 2.
    pub shutter: f64,
    /// Taps on each side of the pixel, 1 to 16.
    pub samples: u32,
}

impl MotionBlur {
    pub const OFF: MotionBlur = MotionBlur {
        shutter: 0.0,
        samples: 4,
    };

    /// `shutter` of a step's motion, 4 samples each way.
    pub fn new(shutter: f64) -> MotionBlur {
        MotionBlur {
            shutter,
            ..MotionBlur::OFF
        }
    }

    pub fn is_on(&self) -> bool {
        self.shutter > 0.0
    }

    /// Shutter 0 to 2; samples 1 to 16.
    pub fn check(&self) -> Result<(), String> {
        if !(0.0..=2.0).contains(&self.shutter) {
            return Err(format!(
                "a motion blur's shutter must be 0 to 2, not {}",
                self.shutter
            ));
        }
        if !(1..=16).contains(&self.samples) {
            return Err(format!(
                "a motion blur's samples must be 1 to 16, not {}",
                self.samples
            ));
        }
        Ok(())
    }
}

impl Lerp for MotionBlur {
    /// The shutter blended, the samples taken from `b`.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        MotionBlur {
            shutter: f64::lerp(&a.shutter, &b.shutter, t),
            samples: b.samples,
        }
    }
}

/// An item's motion over a step: its current-step affine less its previous-step one.
pub fn step_motion(previous: Affine, current: Affine) -> [f64; 6] {
    std::array::from_fn(|i| current.m[i] - previous.m[i])
}

/// How far a point moved over the step, from its `motion` and its place (x, y) before the
/// affine.
pub fn velocity(motion: &[f64; 6], (x, y): (f64, f64)) -> (f64, f64) {
    let [a, b, c, d, e, f] = *motion;
    (a * x + c * y + e, b * x + d * y + f)
}

/// Where along the blurred motion each tap falls, -0.5 to 0.5.
pub fn motion_taps(samples: u32) -> Vec<f64> {
    let n = samples as i32;
    (-n..=n).map(|i| i as f64 / (2 * n) as f64).collect()
}
