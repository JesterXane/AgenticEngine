//! Part A's test sources: a sine, seeded noise and a PCM buffer (`DECISIONS.md`, 2026-11-09,
//! M3-Q12 (a)). Every source is mono and plays on both channels at its voice's gain.

use engine_core::rng::Pcg32;

/// A playing sound, numbered by whoever sent its `Play` (the [`Sender`](crate::Sender) counts
/// up from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VoiceId(pub u32);

/// A PCM buffer added with [`Graph::add_pcm`](crate::Graph::add_pcm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PcmId(pub u32);

/// What a voice plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// A full-scale sine starting at phase 0, until stopped.
    Sine { hz: f32 },
    /// Uniform white noise in [-1, 1) from a PCG32 seeded with `seed`, until stopped.
    Noise { seed: u64 },
    /// A mono buffer, played once from its start.
    Pcm { buffer: PcmId },
}

/// A source's running state.
#[derive(Clone, Debug)]
pub(crate) enum Oscillator {
    Sine { phase: f64, step: f64 },
    Noise(Pcg32),
    Pcm { buffer: u32, at: usize },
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
                at: 0,
            },
        }
    }

    /// The next sample, or `None` once a buffer has ended.
    pub(crate) fn next(&mut self, pcm: &[Vec<f32>]) -> Option<f32> {
        match self {
            Oscillator::Sine { phase, step } => {
                let sample = libm::sin(std::f64::consts::TAU * *phase) as f32;
                *phase += *step;
                *phase -= libm::floor(*phase);
                Some(sample)
            }
            Oscillator::Noise(rng) => Some(rng.next_f32() * 2.0 - 1.0),
            Oscillator::Pcm { buffer, at } => {
                let sample = pcm.get(*buffer as usize)?.get(*at).copied()?;
                *at += 1;
                Some(sample)
            }
        }
    }
}
