//! What a voice plays: part A's test sources (a sine, seeded noise and a PCM buffer;
//! `DECISIONS.md`, 2026-11-09, M3-Q12 (a)), with part C's stereo buffers and playback rate
//! (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3C-Q8 (a) and
//! M3C-Q9 (a)).
//!
//! A buffer is mono or stereo. A mono source is panned by the equal-power law, a stereo one
//! by the stereo law (`crate::pan`). Every voice has a playback rate: it scales a sine's
//! frequency and the speed a buffer is read at, and leaves noise alone. A buffer read between
//! its samples is interpolated with the uniform Catmull-Rom cubic through the two samples on
//! each side (samples past either end count as 0); on a whole sample it is read exactly (my
//! details).

use engine_core::rng::Pcg32;

/// A playing sound, numbered by whoever sent its `Play` (the [`Sender`](crate::Sender) counts
/// up from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VoiceId(pub u32);

/// A PCM buffer added with [`Graph::add_pcm`](crate::Graph::add_pcm) or
/// [`Graph::add_pcm_stereo`](crate::Graph::add_pcm_stereo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PcmId(pub u32);

/// What a voice plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// A full-scale sine starting at phase 0, until stopped.
    Sine { hz: f32 },
    /// Uniform white noise in [-1, 1) from a PCG32 seeded with `seed`, until stopped.
    Noise { seed: u64 },
    /// A mono or stereo buffer, played once from its start.
    Pcm { buffer: PcmId },
}

/// A PCM buffer: `samples` holds `channels` (1 or 2) interleaved samples per frame.
#[derive(Clone, Debug)]
pub(crate) struct PcmBuffer {
    pub(crate) channels: usize,
    pub(crate) samples: Vec<f32>,
}

impl PcmBuffer {
    pub(crate) fn frames(&self) -> usize {
        self.samples.len() / self.channels
    }

    /// One channel's sample at a frame; 0 outside the buffer.
    fn at(&self, frame: i64, channel: usize) -> f64 {
        if frame < 0 {
            return 0.0;
        }
        self.samples
            .get(frame as usize * self.channels + channel)
            .copied()
            .unwrap_or(0.0) as f64
    }

    /// One channel at frame `i` plus `t` in (0, 1): the Catmull-Rom cubic through the samples
    /// at `i - 1`, `i`, `i + 1` and `i + 2`.
    fn cubic(&self, i: usize, t: f64, channel: usize) -> f32 {
        let i = i as i64;
        let (p0, p1, p2, p3) = (
            self.at(i - 1, channel),
            self.at(i, channel),
            self.at(i + 1, channel),
            self.at(i + 2, channel),
        );
        let a = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
        let b = 3.0 * (p1 - p2) + p3 - p0;
        (p1 + 0.5 * t * (p2 - p0 + t * (a + t * b))) as f32
    }
}

/// A source's running state.
#[derive(Clone, Debug)]
pub(crate) enum Oscillator {
    Sine {
        phase: f64,
        step: f64,
    },
    Noise(Pcg32),
    /// `at` is the read position in frames.
    Pcm {
        buffer: u32,
        at: f64,
    },
}

impl Oscillator {
    pub(crate) fn new(source: Source, rate: u32) -> Oscillator {
        match source {
            Source::Sine { hz } => Oscillator::Sine {
                phase: 0.0,
                step: if hz.is_finite() {
                    hz as f64 / rate as f64
                } else {
                    0.0
                },
            },
            Source::Noise { seed } => Oscillator::Noise(Pcg32::new(seed, 0)),
            Source::Pcm { buffer } => Oscillator::Pcm {
                buffer: buffer.0,
                at: 0.0,
            },
        }
    }

    /// The next frame as left and right samples (a mono source gives the same sample twice),
    /// or `None` once a buffer has ended. `rate` is the voice's playback rate for this frame.
    pub(crate) fn next(&mut self, pcm: &[PcmBuffer], rate: f64) -> Option<[f32; 2]> {
        match self {
            Oscillator::Sine { phase, step } => {
                let sample = libm::sin(std::f64::consts::TAU * *phase) as f32;
                *phase += *step * rate;
                *phase -= libm::floor(*phase);
                Some([sample, sample])
            }
            Oscillator::Noise(rng) => {
                let sample = rng.next_f32() * 2.0 - 1.0;
                Some([sample, sample])
            }
            Oscillator::Pcm { buffer, at } => {
                let buffer = pcm.get(*buffer as usize)?;
                if *at >= buffer.frames() as f64 {
                    return None;
                }
                let i = *at as usize;
                let t = *at - i as f64;
                let last = buffer.channels - 1;
                let frame = if t == 0.0 {
                    let base = i * buffer.channels;
                    [buffer.samples[base], buffer.samples[base + last]]
                } else {
                    [buffer.cubic(i, t, 0), buffer.cubic(i, t, last)]
                };
                *at += rate;
                Some(frame)
            }
        }
    }
}
