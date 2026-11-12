//! Speech from sampled syllables (3d part D, step 4; `DECISIONS.md`, "3d's remaining parts,
//! the design questions", Q5: sampled syllables; design `docs/design/3d-audio-rest.md`).
//!
//! A character speaks by playing one short recorded syllable per syllable of its line, each
//! from its own set, at its own pitch (the voice's playback rate) and level. A [`Speaker`]
//! does the playing: it picks the sample, never the one it played last (the checklist's
//! trait 28, "never repeats a syllable twice in a row"), plays it with its rate set on the
//! voice's first frame, and keeps the voices still sounding so a skipped line can be hushed.
//!
//! What drives it lives elsewhere: when each syllable starts comes from the text reveal
//! (step 5), and its pitch, level and choice of sample from the character's voice and mood
//! (step 6), as a roll the speaker is given, so the same line always sounds the same.

use crate::command::Command;
use crate::config::BusId;
use crate::gain::Gain;
use crate::source::{PcmId, Source, VoiceId};
use crate::spatializer::CommandSink;

/// The most voices a speaker keeps for hushing; older ones have ended long since (syllables
/// are a fraction of a second).
pub const SPEAKER_VOICES: usize = 8;

/// One syllable to play: which sample, how fast (1 is the recording's own pitch) and how
/// loud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syllable {
    pub sample: PcmId,
    pub rate: f32,
    pub gain: Gain,
}

/// Plays a character's syllables (see the module's notes).
#[derive(Clone, Debug)]
pub struct Speaker {
    samples: Vec<PcmId>,
    bus: BusId,
    /// The index of the sample played last.
    last: Option<usize>,
    /// The voices most recently started, oldest first.
    sounding: Vec<VoiceId>,
}

impl Speaker {
    /// A speaker of `samples` (the character's syllable set) into `bus`; `None` for an empty
    /// set.
    pub fn new(samples: Vec<PcmId>, bus: BusId) -> Option<Speaker> {
        (!samples.is_empty()).then(|| Speaker {
            samples,
            bus,
            last: None,
            sounding: Vec::with_capacity(SPEAKER_VOICES),
        })
    }

    pub fn samples(&self) -> &[PcmId] {
        &self.samples
    }

    /// The sample for `roll` (any number; a hash, in practice): one of the set, never the
    /// one picked last, unless the set has only one.
    pub fn pick(&mut self, roll: u64) -> PcmId {
        let n = self.samples.len();
        let index = match self.last {
            Some(last) if n > 1 => {
                // One of the other n - 1, spread evenly.
                let i = (roll % (n as u64 - 1)) as usize;
                if i >= last { i + 1 } else { i }
            }
            _ => (roll % n as u64) as usize,
        };
        self.last = Some(index);
        self.samples[index]
    }

    /// Plays `syllable` as `voice` (a fresh id from the game's `Sender`) at `at`. False if
    /// the sink refused either command.
    pub fn say(
        &mut self,
        sink: &mut impl CommandSink,
        voice: VoiceId,
        syllable: Syllable,
        at: Option<u64>,
    ) -> bool {
        let played = sink.send_command(
            Command::Play {
                voice,
                source: Source::Pcm {
                    buffer: syllable.sample,
                },
                bus: self.bus,
                gain: syllable.gain,
                pan: 0.0,
            },
            at,
        );
        // Sent with the play, the rate applies on the voice's first frame.
        let pitched = sink.send_command(
            Command::VoiceRate {
                voice,
                rate: syllable.rate,
            },
            at,
        );
        if played {
            if self.sounding.len() == SPEAKER_VOICES {
                self.sounding.remove(0);
            }
            self.sounding.push(voice);
        }
        played && pitched
    }

    /// Stops every voice this speaker may still be sounding (a skipped line); each ramps out.
    /// Stopping a voice that has ended is harmless.
    pub fn hush(&mut self, sink: &mut impl CommandSink) {
        for voice in self.sounding.drain(..) {
            sink.send_command(Command::Stop { voice }, None);
        }
    }
}
