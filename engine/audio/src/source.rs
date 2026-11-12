//! What a voice plays: part A's test sources (a sine, seeded noise and a PCM buffer;
//! `DECISIONS.md`, 2026-11-09, M3-Q12 (a)), with part C's stereo buffers and playback rate
//! (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3C-Q8 (a) and
//! M3C-Q9 (a)).
//!
//! A buffer is mono or stereo (`crate::pcm`). A mono source is panned by the equal-power law,
//! a stereo one by the stereo law (`crate::pan`). Every voice has a playback rate: it scales a
//! sine's frequency and the speed a buffer is read at, and leaves noise alone. A buffer read
//! between its samples is interpolated with the uniform Catmull-Rom cubic through the two
//! samples on each side (samples past either end count as 0); on a whole sample it is read
//! exactly (my details).
//!
//! **Loops** (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the
//! shipped format": "a recorded sound can be started as a loop"). [`Source::PcmLoop`] plays a
//! whole buffer round and round until the voice is stopped. The details are mine:
//! - **The seam:** the frame after the last is the first. Nothing is crossfaded or smoothed,
//!   so the loop has exactly the step the samples have from their last frame to their first:
//!   none for material cut to loop, a click for material that wasn't.
//! - **A rate other than 1:** the read position moves by the rate each frame and, on passing
//!   the end, has whole buffer lengths taken off it, so it keeps the part of a frame it had
//!   and the loop's length stays exactly the buffer's over the rate. Between samples the
//!   cubic reads its neighbours round the seam (the last frame's right-hand neighbours are
//!   the first frames), so the seam is interpolated like any other place in the buffer and
//!   adds no step of its own.
//! - A buffer with no frames ends at once.

use crate::patch::PatchId;
use crate::pcm::PcmStore;
use engine_core::rng::Pcg32;

/// A playing sound, numbered by whoever sent its `Play` (the [`Sender`](crate::Sender) counts
/// up from 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VoiceId(pub u32);

/// A PCM buffer: one added before the graph starts ([`Graph::add_pcm`](crate::Graph::add_pcm),
/// [`Graph::add_pcm_stereo`](crate::Graph::add_pcm_stereo)), which take the lowest unused ids
/// in order, or one loaded into the arena under an id the game picks
/// ([`Command::PcmReserve`](crate::Command::PcmReserve)).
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
    /// A mono or stereo buffer played as a loop, until stopped: after its last frame comes
    /// its first, with nothing added or smoothed (module docs).
    PcmLoop { buffer: PcmId },
    /// A synth patch from the config (`crate::patch`), mono. `seed` seeds its noise layers, so
    /// the same seed gives the same samples.
    Patch { patch: PatchId, seed: u64 },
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
        looped: bool,
    },
    /// The graph keeps a patch voice's state beside its slot and renders it itself.
    Patch {
        patch: u16,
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
                looped: false,
            },
            Source::PcmLoop { buffer } => Oscillator::Pcm {
                buffer: buffer.0,
                at: 0.0,
                looped: true,
            },
            Source::Patch { patch, .. } => Oscillator::Patch { patch: patch.0 },
        }
    }

    /// The buffer this source reads, if it reads one.
    pub(crate) fn buffer(&self) -> Option<PcmId> {
        match self {
            Oscillator::Pcm { buffer, .. } => Some(PcmId(*buffer)),
            _ => None,
        }
    }

    /// The next frame as left and right samples (a mono source gives the same sample twice),
    /// or `None` once a buffer has ended. `rate` is the voice's playback rate for this frame.
    pub(crate) fn next(&mut self, pcm: &PcmStore, rate: f64) -> Option<[f32; 2]> {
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
            Oscillator::Pcm { buffer, at, looped } => {
                let buffer = pcm.view(*buffer)?;
                let frames = buffer.frames();
                let length = frames as f64;
                if *at >= length {
                    if !*looped || frames == 0 {
                        return None;
                    }
                    // Back round, keeping the part of a frame the position is at: whole
                    // buffer lengths come off, so the loop never drifts.
                    *at -= length * libm::floor(*at / length);
                }
                let i = (*at as usize).min(frames - 1);
                let frame = buffer.frame(i, *at - i as f64, *looped);
                *at += rate;
                Some(frame)
            }
            // Rendered by the graph, which holds the patch's plan and state.
            Oscillator::Patch { .. } => None,
        }
    }
}
