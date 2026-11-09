//! A feed-forward peak compressor with a soft knee and a sidechain key (`DECISIONS.md`,
//! 2026-11-09, M3-Q9 (a)).
//!
//! The design follows the log-domain compressor of Giannoulis, Massberg and Reiss, "Digital
//! Dynamic Range Compressor Design: A Tutorial and Analysis" (JAES 60(6), 2012): the gain
//! computer's soft-knee curve (their eq. 4) and a branching one-pole smoother of the gain
//! reduction in dB (their "smooth branching" detector, placed after the gain computer). Not
//! confirmed: I wrote the equations from memory and did not open the paper in this session.
//! The level is the instantaneous peak of the key's two channels. All maths uses the pinned
//! `libm`, so rendered samples repeat on every run.

use crate::gain::Ramp;

/// The level out of the gain computer for a level in, both in dB: unchanged below the knee,
/// `threshold + (x - threshold) / ratio` above it, and a quadratic across a knee `knee_db`
/// wide centred on the threshold.
pub fn static_curve(x_db: f32, threshold_db: f32, ratio: f32, knee_db: f32) -> f32 {
    let over = x_db - threshold_db;
    let slope = 1.0 / ratio - 1.0;
    if 2.0 * over < -knee_db {
        x_db
    } else if knee_db > 0.0 && 2.0 * over.abs() <= knee_db {
        let into = over + knee_db / 2.0;
        x_db + slope * into * into / (2.0 * knee_db)
    } else {
        threshold_db + over / ratio
    }
}

/// The floor of the detector, in dB: a silent key reads as this level.
const FLOOR_DB: f32 = -200.0;

/// One compressor's running state.
#[derive(Clone, Debug)]
pub(crate) struct Compressor {
    pub threshold: Ramp,
    pub ratio: Ramp,
    pub makeup: Ramp,
    knee_db: f32,
    attack: f32,
    release: f32,
    /// The smoothed gain reduction, in dB (0 or below).
    reduction_db: f32,
    pub key: Option<u16>,
}

/// The one-pole coefficient for a time constant: `exp(-1 / (tau * rate))`, 0 for no time.
fn coefficient(seconds: f32, rate: u32) -> f32 {
    if seconds <= 0.0 {
        0.0
    } else {
        libm::exp(-1.0 / (seconds as f64 * rate as f64)) as f32
    }
}

impl Compressor {
    pub(crate) fn new(plan: &crate::config::CompressorPlan, rate: u32) -> Compressor {
        Compressor {
            threshold: Ramp::new(plan.threshold_db),
            ratio: Ramp::new(plan.ratio),
            makeup: Ramp::new(plan.makeup_db),
            knee_db: plan.knee_db,
            attack: coefficient(plan.attack_seconds, rate),
            release: coefficient(plan.release_seconds, rate),
            reduction_db: 0.0,
            key: plan.key.map(|k| k.0),
        }
    }

    /// The linear gain for one frame, given the key's two samples.
    pub(crate) fn gain(&mut self, key_left: f32, key_right: f32) -> f32 {
        let threshold = self.threshold.next();
        let ratio = self.ratio.next();
        let makeup = self.makeup.next();
        let peak = key_left.abs().max(key_right.abs());
        let level = if peak > 0.0 {
            (20.0 * libm::log10f(peak)).max(FLOOR_DB)
        } else {
            FLOOR_DB
        };
        let target = static_curve(level, threshold, ratio, self.knee_db) - level;
        let coefficient = if target < self.reduction_db {
            self.attack
        } else {
            self.release
        };
        self.reduction_db = coefficient * self.reduction_db + (1.0 - coefficient) * target;
        libm::powf(10.0, (self.reduction_db + makeup) / 20.0)
    }
}
