//! Speech from sampled syllables (3d part D, step 4; `DECISIONS.md`, "3d's remaining parts,
//! the design questions", Q5: sampled syllables; design `docs/design/3d-audio-rest.md`).
//!
//! A character speaks by playing one short recorded syllable per syllable of its line, each
//! from its own set, at its own pitch (the voice's playback rate) and level. A [`Speaker`]
//! does the playing: it picks the sample, never the one it played last (the checklist's
//! trait 28, "never repeats a syllable twice in a row"), plays it with its rate set on the
//! voice's first frame, and keeps the voices still sounding so a skipped line can be hushed.
//!
//! When each syllable starts comes from the text reveal (`engine_ui::reveal`, step 5). Its
//! pitch, level and choice of sample come from the character's [`VoiceDesc`] and [`Mood`]
//! (step 6; Q7), hashed from the line's id and the syllable's index; with
//! [`Speaker::begin_line`] at each line's start, the same line always sounds the same.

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

    /// Starts a new line: the next pick may be any sample. Called at each line's start, it
    /// makes a line's samples depend only on the line itself (never-twice-in-a-row holds
    /// within the line), so the same line always sounds the same whatever came before.
    pub fn begin_line(&mut self) {
        self.last = None;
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

/// How a syllable sits in its line, for intonation: the game reads it off the text reveal's
/// syllable marks (`engine_ui::reveal::SyllableMark`: `before_pause` and `question`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Mid-phrase.
    #[default]
    Level,
    /// The last syllable before a pause or the line's end: the voice falls.
    Fall,
    /// The last syllable before a `?`: the voice rises.
    Rise,
}

impl Tone {
    /// The tone of a syllable with the reveal's flags.
    pub fn of(before_pause: bool, question: bool) -> Tone {
        match (before_pause, question) {
            (false, _) => Tone::Level,
            (true, false) => Tone::Fall,
            (true, true) => Tone::Rise,
        }
    }
}

/// How a mood shifts a voice (`DECISIONS.md`, "3d's remaining parts, the design questions",
/// Q7: mood presets shift pitch, speed and emphasis).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mood {
    /// Multiplies the voice's pitch (its playback rate).
    pub pitch: f32,
    /// Multiplies the voice's random pitch range.
    pub range: f32,
    /// Multiplies how fast the line reveals (the game applies it to the reveal's letters a
    /// second).
    pub speed: f32,
    /// Multiplies the voice's emphasis chance (capped at 1).
    pub emphasis: f32,
    /// Multiplies the voice's level.
    pub gain: f32,
}

impl Mood {
    /// As the voice is described.
    pub const CALM: Mood = Mood {
        pitch: 1.0,
        range: 1.0,
        speed: 1.0,
        emphasis: 1.0,
        gain: 1.0,
    };
    /// Higher, wider, quicker and more emphatic.
    pub const EXCITED: Mood = Mood {
        pitch: 1.12,
        range: 1.5,
        speed: 1.3,
        emphasis: 2.0,
        gain: 1.1,
    };
    /// Lower, flatter, slower and quieter.
    pub const SAD: Mood = Mood {
        pitch: 0.9,
        range: 0.5,
        speed: 0.75,
        emphasis: 0.4,
        gain: 0.8,
    };
}

impl Default for Mood {
    fn default() -> Mood {
        Mood::CALM
    }
}

/// A character's voice, as data (Q7): its pitch and how it varies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceDesc {
    /// The playback rate of a level syllable (1 is the recordings' own pitch).
    pub pitch: f32,
    /// Each syllable's pitch varies at random by up to this many semitones either way.
    pub range: f32,
    /// The chance in [0, 1] a syllable is emphasized.
    pub emphasis: f32,
    /// How many semitones an emphasized syllable goes up.
    pub lift: f32,
    /// Semitones a falling syllable goes down, and a rising one up.
    pub fall: f32,
    pub rise: f32,
    /// The voice's level, linear; an emphasized syllable is a quarter louder.
    pub gain: f32,
}

impl Default for VoiceDesc {
    fn default() -> VoiceDesc {
        VoiceDesc {
            pitch: 1.0,
            range: 2.0,
            emphasis: 0.15,
            lift: 3.0,
            fall: 2.0,
            rise: 4.0,
            gain: 0.8,
        }
    }
}

/// The hash streams a syllable's choices are drawn from (my detail): separate, so changing
/// one rule doesn't move the others.
const STREAM_PICK: u32 = 0;
const STREAM_PITCH: u32 = 1;
const STREAM_EMPHASIS: u32 = 2;

impl VoiceDesc {
    /// Syllable `index` of line `line` (the line table's id, step 7), in `mood`, with `tone`.
    /// Everything random is hashed from the line and the syllable, so a line always sounds
    /// the same; the speaker supplies the sample, never the one it played last.
    pub fn syllable(
        &self,
        speaker: &mut Speaker,
        line: u64,
        index: u32,
        tone: Tone,
        mood: Mood,
    ) -> Syllable {
        use engine_core::hash::{hash2, to_unit_f64};
        let draw = |stream: u32| to_unit_f64(hash2(index, stream, line));
        let sample = speaker.pick(hash2(index, STREAM_PICK, line));
        let mut semitones = (2.0 * draw(STREAM_PITCH) - 1.0) * (self.range * mood.range) as f64;
        let emphasis = (self.emphasis * mood.emphasis).clamp(0.0, 1.0) as f64;
        let emphasized = draw(STREAM_EMPHASIS) < emphasis;
        if emphasized {
            semitones += self.lift as f64;
        }
        semitones += match tone {
            Tone::Level => 0.0,
            Tone::Fall => -(self.fall as f64),
            Tone::Rise => self.rise as f64,
        };
        let rate = (self.pitch * mood.pitch) as f64 * engine_core::math::exp2(semitones / 12.0);
        let gain = self.gain * mood.gain * if emphasized { 1.25 } else { 1.0 };
        Syllable {
            sample,
            rate: rate as f32,
            gain: Gain::linear(gain),
        }
    }
}

/// How a character speaks: a design choice a game makes per character (`DECISIONS.md`,
/// 2026-11-13, "3d part D redesigned: natural voiced lines", point 3).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Delivery {
    /// Each line's own recording (the line table's audio id), played as the line opens; the text
    /// is paced to it (`engine_ui::reveal::Reveal::fitted`).
    #[default]
    Lines,
    /// Gibberish: a sampled syllable as each syllable of the text is drawn, in this voice
    /// ([`Speaker`], [`VoiceDesc`]).
    Gibberish(VoiceDesc),
}
