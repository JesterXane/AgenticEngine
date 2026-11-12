//! Gains in dB or linear amplitude, and the linear ramps that make every change click-free.

/// A gain, given in dB or as linear amplitude and kept linear inside (`DECISIONS.md`,
/// 2026-11-09, M3-Q11 (c)). Values that aren't a finite, non-negative level become silence
/// (my detail), so a bad value can't reach the audio thread as a NaN.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Gain(f32);

impl Gain {
    /// 0 dB.
    pub const UNITY: Gain = Gain(1.0);
    /// Linear 0: minus infinity dB.
    pub const SILENT: Gain = Gain(0.0);

    /// A linear amplitude: 1 is unity, 0.5 about -6 dB.
    pub fn linear(amplitude: f32) -> Gain {
        if amplitude.is_finite() && amplitude >= 0.0 {
            Gain(amplitude)
        } else {
            Gain::SILENT
        }
    }

    /// A level in dB: 0 is unity, minus infinity silence.
    pub fn db(db: f32) -> Gain {
        if db == f32::NEG_INFINITY {
            return Gain::SILENT;
        }
        if !db.is_finite() {
            return Gain::SILENT;
        }
        Gain::linear(libm::pow(10.0, db as f64 / 20.0) as f32)
    }

    pub fn as_linear(self) -> f32 {
        self.0
    }

    /// The level in dB; silence is minus infinity.
    pub fn as_db(self) -> f32 {
        to_db(self.0)
    }
}

/// 20 log10 of a linear amplitude; 0 gives minus infinity.
pub(crate) fn to_db(amplitude: f32) -> f32 {
    if amplitude <= 0.0 {
        f32::NEG_INFINITY
    } else {
        (20.0 * libm::log10(amplitude as f64)) as f32
    }
}

/// A value that moves to its target in a straight line over a number of frames, then holds.
/// Each `next` advances one frame and returns the value for that frame; the target itself is
/// returned on the last frame of the ramp, exactly.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ramp {
    value: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    pub(crate) fn new(value: f32) -> Ramp {
        Ramp {
            value,
            target: value,
            step: 0.0,
            left: 0,
        }
    }

    /// Ramps from the current value to `target` over `frames` frames (0: at once).
    pub(crate) fn set(&mut self, target: f32, frames: u32) {
        self.target = target;
        if frames == 0 {
            self.value = target;
            self.left = 0;
        } else {
            self.step = (target - self.value) / frames as f32;
            self.left = frames;
        }
    }

    pub(crate) fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            // Measured back from the target, not added up frame by frame: 240 f32 additions
            // drift enough that the last frame's snap to the target is a step larger than the
            // rest (by 1.7e-6 on a 1.41 pan ramp).
            self.value = self.target - self.step * self.left as f32;
        }
        self.value
    }

    /// The value of the last frame advanced.
    pub(crate) fn value(&self) -> f32 {
        self.value
    }

    pub(crate) fn target(&self) -> f32 {
        self.target
    }

    /// Whether the ramp has reached its target.
    pub(crate) fn settled(&self) -> bool {
        self.left == 0
    }
}
