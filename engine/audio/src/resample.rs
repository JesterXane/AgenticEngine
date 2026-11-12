//! Sample-rate conversion: our own windowed-sinc resampler, for the game thread at load
//! (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3C-Q8 (a)). The
//! graph runs at the device's rate and has no resampler of its own, so a file at another
//! rate is converted once, after decoding, before its samples go to the PCM arena or a music
//! stream. Nothing here runs on the audio thread, and it allocates freely.
//!
//! **Method** (the design is mine; the figures below are my arithmetic from the standard
//! Kaiser-window formulas, written from memory with no page opened, so not confirmed against
//! a source, and not yet measured):
//! - Output frame `k` sits at input position `k * from / to`, kept as a whole frame and a
//!   fraction with the rates divided by their greatest common divisor, so positions are exact
//!   and never drift.
//! - Each output is a weighted sum of the input frames within the filter's reach. The weights
//!   are a sinc low-pass at 0.94 of the lower of the two rates' half (so going down removes
//!   what the new rate can't hold, and going up removes the images), under a Kaiser window
//!   with beta 9 that spans 32 zero crossings each side.
//! - By the Kaiser formulas that is about 90 dB of stop-band rejection, with a transition
//!   band about 0.09 of the lower rate wide: flat to about 18.7 kHz for 44.1 kHz material.
//! - The fraction takes only `to / gcd` values (160 for 44.1 to 48 kHz), so the weights for
//!   each are worked out once, in a table. Ratios with more than 2048 are worked out for each
//!   output instead (slow, for odd rates). Each set of weights is scaled to add up to 1, so a
//!   constant level comes out unchanged.
//!
//! Past either end of the input the filter reads silence, so the first and last frames within
//! its reach (about 35 input frames) fade slightly.

use crate::pcm::{sample_from_i16, sample_to_i16};

/// Zero crossings of the sinc on each side of its centre.
const HALF_WIDTH: f64 = 32.0;
/// The Kaiser window's shape.
const BETA: f64 = 9.0;
/// The low-pass's cutoff, as a part of the lower rate's half.
const CUTOFF: f64 = 0.94;
/// The most fractions the weights are tabulated for.
const MOST_PHASES: u64 = 2048;

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// How many frames `frames` frames at `from_rate` become at `to_rate`: the ratio rounded to
/// nearest, halves up. 0 if either rate is 0.
pub fn resampled_frames(frames: u64, from_rate: u32, to_rate: u32) -> u64 {
    if from_rate == 0 || to_rate == 0 {
        return 0;
    }
    let (from, to) = (from_rate as u128, to_rate as u128);
    ((frames as u128 * to + from / 2) / from) as u64
}

/// The modified Bessel function of the first kind, order 0, by its power series.
fn bessel_i0(x: f64) -> f64 {
    let half = x / 2.0;
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..64 {
        let factor = half / k as f64;
        term *= factor * factor;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

/// The filter: its weight for an input frame `distance` frames from the output's position.
#[derive(Clone, Copy, Debug)]
struct Kernel {
    /// The cutoff in cycles per input frame, times 2.
    scale: f64,
    /// The window's reach in input frames, each side.
    reach: f64,
    /// 1 / I0(beta).
    window_norm: f64,
}

impl Kernel {
    fn weight(&self, distance: f64) -> f64 {
        let u = distance / self.reach;
        if u.abs() >= 1.0 {
            return 0.0;
        }
        let window = bessel_i0(BETA * libm::sqrt(1.0 - u * u)) * self.window_norm;
        let x = std::f64::consts::PI * self.scale * distance;
        let sinc = if x.abs() < 1e-9 {
            1.0
        } else {
            libm::sin(x) / x
        };
        self.scale * sinc * window
    }

    /// The weights for the `2 * half` input frames around a position `fraction` of a frame
    /// past a whole one, scaled to add up to 1. Tap `t` is the frame `t + 1 - half` frames
    /// from the whole one.
    fn fill(&self, half: usize, fraction: f64, weights: &mut [f64]) {
        let mut sum = 0.0;
        for (t, w) in weights.iter_mut().enumerate() {
            *w = self.weight(t as f64 + 1.0 - half as f64 - fraction);
            sum += *w;
        }
        if sum != 0.0 {
            for w in weights.iter_mut() {
                *w /= sum;
            }
        }
    }
}

struct Filter {
    kernel: Kernel,
    /// Input frames each side of an output's position.
    half: usize,
    /// One set of `2 * half` weights for each phase, or empty when there are too many phases.
    table: Vec<f64>,
    /// One set of weights, for when there is no table.
    scratch: Vec<f64>,
}

/// Converts a stream of interleaved frames from one sample rate to another, a chunk at a
/// time. The output is the same however the input is cut into chunks.
pub struct Resampler {
    channels: usize,
    /// The rates over their greatest common divisor: `step` input frames for every `phases`
    /// output frames.
    step: u64,
    phases: u64,
    /// `None` when the rates are equal: frames pass straight through.
    filter: Option<Filter>,
    /// Input frames not yet done with, interleaved. The first is input frame `base`; frames
    /// before the input's start are silence.
    buffer: Vec<f32>,
    base: i64,
    received: u64,
    produced: u64,
}

impl Resampler {
    /// A resampler for `channels` interleaved channels. `None` if there are no channels or a
    /// rate is 0.
    pub fn new(channels: usize, from_rate: u32, to_rate: u32) -> Option<Resampler> {
        if channels == 0 || from_rate == 0 || to_rate == 0 {
            return None;
        }
        let divisor = gcd(from_rate as u64, to_rate as u64);
        let (step, phases) = (from_rate as u64 / divisor, to_rate as u64 / divisor);
        let filter = (step != phases).then(|| {
            // Going down, the filter widens with the ratio, keeping its zero crossings.
            let ratio = (to_rate as f64 / from_rate as f64).min(1.0);
            let kernel = Kernel {
                scale: CUTOFF * ratio,
                reach: HALF_WIDTH / ratio,
                window_norm: 1.0 / bessel_i0(BETA),
            };
            let half = libm::ceil(kernel.reach) as usize;
            let taps = 2 * half;
            let mut table = Vec::new();
            if phases <= MOST_PHASES {
                table.resize(phases as usize * taps, 0.0);
                for (phase, weights) in table.chunks_mut(taps).enumerate() {
                    kernel.fill(half, phase as f64 / phases as f64, weights);
                }
            }
            Filter {
                kernel,
                half,
                table,
                scratch: vec![0.0; taps],
            }
        });
        let half = filter.as_ref().map_or(0, |f| f.half);
        Some(Resampler {
            channels,
            step,
            phases,
            // Silence before the start, as far back as the first output reaches.
            buffer: vec![0.0; half.saturating_sub(1) * channels],
            base: 1 - half as i64,
            filter,
            received: 0,
            produced: 0,
        })
    }

    /// Takes more input (whole frames; a trailing part of a frame is dropped) and appends
    /// every output frame it now has the input for.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        let whole = input.len() / self.channels * self.channels;
        let input = &input[..whole];
        if self.filter.is_none() {
            output.extend_from_slice(input);
            return;
        }
        self.buffer.extend_from_slice(input);
        self.received += (whole / self.channels) as u64;
        self.produce(output, u64::MAX);
    }

    /// Ends the stream: appends the frames that were waiting for input past the end (which
    /// reads as silence), so that in all `resampled_frames` of the input's frames came out.
    pub fn finish(mut self, output: &mut Vec<f32>) {
        let Some(half) = self.filter.as_ref().map(|f| f.half) else {
            return;
        };
        let total = (self.received as u128 * self.phases as u128 + self.step as u128 / 2)
            / self.step as u128;
        self.buffer
            .resize(self.buffer.len() + half * self.channels, 0.0);
        self.received += half as u64;
        self.produce(output, total as u64);
    }

    /// Appends output frames while their input is there, up to `limit` frames in all.
    fn produce(&mut self, output: &mut Vec<f32>, limit: u64) {
        let Some(filter) = self.filter.as_mut() else {
            return;
        };
        let (half, taps) = (filter.half, 2 * filter.half);
        while self.produced < limit {
            let position = self.produced as u128 * self.step as u128;
            let whole = (position / self.phases as u128) as u64;
            let phase = (position % self.phases as u128) as usize;
            // `whole + half` is the last input frame this output reads.
            if whole + half as u64 >= self.received {
                break;
            }
            let weights = if filter.table.is_empty() {
                filter
                    .kernel
                    .fill(half, phase as f64 / self.phases as f64, &mut filter.scratch);
                &filter.scratch[..]
            } else {
                &filter.table[phase * taps..(phase + 1) * taps]
            };
            // The first input frame it reads, as an index into the buffer.
            let first = (whole as i64 + 1 - half as i64 - self.base) as usize;
            let frames = &self.buffer[first * self.channels..(first + taps) * self.channels];
            for channel in 0..self.channels {
                let mut sum = 0.0f64;
                for (t, weight) in weights.iter().enumerate() {
                    sum += weight * frames[t * self.channels + channel] as f64;
                }
                output.push(sum as f32);
            }
            self.produced += 1;
        }
        // Drop the input no later output reads.
        let position = self.produced as u128 * self.step as u128;
        let next_first = (position / self.phases as u128) as i64 + 1 - half as i64;
        let held = self.buffer.len() / self.channels;
        let done = ((next_first - self.base).max(0) as usize).min(held);
        self.buffer.drain(..done * self.channels);
        self.base += done as i64;
    }
}

/// Converts a whole buffer of interleaved frames. The result has
/// `resampled_frames(frames, from_rate, to_rate)` frames; equal rates give the input back
/// exactly. Empty if there are no channels or a rate is 0.
pub fn resample(input: &[f32], channels: usize, from_rate: u32, to_rate: u32) -> Vec<f32> {
    let Some(mut resampler) = Resampler::new(channels, from_rate, to_rate) else {
        return Vec::new();
    };
    let frames = (input.len() / channels) as u64;
    let mut output =
        Vec::with_capacity(resampled_frames(frames, from_rate, to_rate) as usize * channels);
    resampler.process(input, &mut output);
    resampler.finish(&mut output);
    output
}

/// As [`resample`], for the arena's i16 samples: converted to f32, resampled, and rounded
/// back with clamping (a full-scale input can overshoot between its samples). Equal rates
/// give the input back exactly.
pub fn resample_i16(input: &[i16], channels: usize, from_rate: u32, to_rate: u32) -> Vec<i16> {
    if channels == 0 || from_rate == 0 || to_rate == 0 {
        return Vec::new();
    }
    if from_rate == to_rate {
        return input[..input.len() / channels * channels].to_vec();
    }
    let floats: Vec<f32> = input.iter().map(|&s| sample_from_i16(s)).collect();
    resample(&floats, channels, from_rate, to_rate)
        .into_iter()
        .map(sample_to_i16)
        .collect()
}
