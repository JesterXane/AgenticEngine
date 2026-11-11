//! A voice's low-pass: what the rear cue, occlusion and the distance low-pass of positional
//! audio set (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3E-Q4
//! (b) and Q6 (b), "reuses part C's biquad").
//!
//! It is the Cookbook low-pass of `crate::synth` at a Q of 1 over root 2 (flat, 12 dB an
//! octave). A voice with no low-pass, or one at or above [`LOWPASS_OPEN`], is not filtered at
//! all: its samples pass through exactly.
//!
//! Click-free changes (my design): a cutoff that moves is ramped over the ramp time, with the
//! coefficients worked out again every 16 frames. A filter that comes in on a voice already
//! playing starts with no history, so its first samples would jump; instead the filtered
//! signal is faded in over the unfiltered one across the ramp time, and faded out the same way
//! when the cutoff opens again. On a voice's first frame there is nothing to jump from, so
//! the filter applies at once.

use crate::gain::Ramp;
use crate::spatial::LOWPASS_OPEN;
use crate::synth::{Biquad, FilterKind};

const Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// Frames between coefficient updates while the cutoff moves.
const CONTROL_FRAMES: u64 = 16;

#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceLowpass {
    /// Whether the filter is running (and being mixed in).
    active: bool,
    cutoff: Ramp,
    /// How much of the output is the filtered signal: 0 to 1.
    mix: Ramp,
    filters: [Biquad; 2],
    /// Frames since the filter came in.
    frame: u64,
}

impl VoiceLowpass {
    /// No low-pass.
    pub(crate) fn new() -> VoiceLowpass {
        VoiceLowpass {
            active: false,
            cutoff: Ramp::new(LOWPASS_OPEN),
            mix: Ramp::new(0.0),
            filters: [Biquad::new(); 2],
            frame: 0,
        }
    }

    /// Moves the cutoff to `hz` (finite and above 0) over `ramp` frames. `first_frame`: the
    /// voice hasn't played a frame yet, so the change applies at once.
    pub(crate) fn set(&mut self, hz: f32, ramp: u32, first_frame: bool) {
        let ramp = if first_frame { 0 } else { ramp };
        if hz >= LOWPASS_OPEN {
            if self.active {
                self.mix.set(0.0, ramp);
                self.active = ramp > 0;
            }
        } else if self.active {
            self.cutoff.set(hz, ramp);
            self.mix.set(1.0, ramp);
        } else {
            // Coming in: start at the cutoff, with no history, and fade in.
            self.active = true;
            self.cutoff = Ramp::new(hz);
            self.mix = Ramp::new(0.0);
            self.mix.set(1.0, ramp);
            self.filters = [Biquad::new(); 2];
            self.frame = 0;
        }
    }

    /// Filters one frame. A mono voice passes the same sample twice and gets it back twice.
    pub(crate) fn process(&mut self, frame: [f32; 2], stereo: bool, sample_rate: f64) -> [f32; 2] {
        if !self.active {
            return frame;
        }
        let hz = self.cutoff.next() as f64;
        if self.frame.is_multiple_of(CONTROL_FRAMES) {
            for filter in &mut self.filters {
                filter.set(FilterKind::Lowpass, hz, Q, sample_rate);
            }
        }
        self.frame += 1;
        let left = self.filters[0].process(frame[0] as f64) as f32;
        let right = if stereo {
            self.filters[1].process(frame[1] as f64) as f32
        } else {
            left
        };
        let mix = self.mix.next();
        if self.mix.settled() && mix == 0.0 {
            self.active = false;
        }
        [
            frame[0] * (1.0 - mix) + left * mix,
            frame[1] * (1.0 - mix) + right * mix,
        ]
    }
}
