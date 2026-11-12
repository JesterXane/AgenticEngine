//! Commands to the audio thread, each encoded in a fixed-size record (`DECISIONS.md`,
//! 2026-11-09, M3-Q5 (a) and M3-Q13 (b)). The same bytes serve the native queue, a later
//! `postMessage` batch to the web worklet, and the recording sink.
//!
//! Record layout (my design), little-endian:
//! - byte 0: the command's tag; byte 1: 1 if a time follows, else 0; bytes 8..16: the time,
//!   in sample frames since the graph started;
//! - bytes 16..64: the command's fields, as `encode` writes them (`Play`'s pan at 40..44 and its patch at 44..46).

use crate::config::{BusId, SendId, SnapshotId};
use crate::gain::Gain;
use crate::music::{FadeCurve, MusicAction, MusicId, MusicTrack, MusicWhen};
use crate::patch::PatchId;
use crate::source::{PcmId, Source, VoiceId};
use engine_core::ease::Ease;

/// The size of one encoded command.
pub const COMMAND_BYTES: usize = 64;

/// A compressor value a command or snapshot can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressorParam {
    /// In dB.
    Threshold,
    /// At least 1.
    Ratio,
    /// In dB.
    Makeup,
}

/// One change to the mixer. Gains ramp over the config's ramp time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Starts a voice on a bus at a pan in [-1 (left), 1 (right)], 0 the centre. Past the
    /// voice cap it steals the quietest, then the oldest.
    Play {
        voice: VoiceId,
        source: Source,
        bus: BusId,
        gain: Gain,
        pan: f32,
    },
    /// Ramps a voice out and frees it.
    Stop {
        voice: VoiceId,
    },
    VoiceGain {
        voice: VoiceId,
        gain: Gain,
    },
    /// Moves a voice's pan, ramped like a gain.
    VoicePan {
        voice: VoiceId,
        pan: f32,
    },
    /// Moves a voice's playback rate (1 is the source's own speed and pitch), ramped like a
    /// gain; on the voice's first frame it applies at once. It scales a sine's frequency and
    /// the speed a buffer is read at. A rate that isn't finite and above 0 is refused.
    VoiceRate {
        voice: VoiceId,
        rate: f32,
    },
    /// Moves a voice's low-pass cutoff in Hz (`crate::lowpass`), ramped; on the voice's first
    /// frame it applies at once. At or above 20 kHz (`LOWPASS_OPEN`) the voice is not filtered.
    /// A cutoff that isn't finite and above 0 is refused.
    VoiceLowpass {
        voice: VoiceId,
        hz: f32,
    },
    BusGain {
        bus: BusId,
        gain: Gain,
    },
    BusMute {
        bus: BusId,
        muted: bool,
    },
    /// Moves a bus's stereo balance in [-1 (left), 1 (right)], ramped like a gain.
    BusBalance {
        bus: BusId,
        balance: f32,
    },
    SendGain {
        send: SendId,
        gain: Gain,
    },
    /// Sets a value of the `effect`-th effect in a bus's chain.
    Compressor {
        bus: BusId,
        effect: u8,
        param: CompressorParam,
        value: f32,
    },
    /// Moves to a snapshot over `seconds` along `curve`, starting from the current values.
    Snapshot {
        snapshot: SnapshotId,
        seconds: f32,
        curve: Ease,
    },
    /// Reserves arena space for a buffer of `frames` frames of `channels` (1 or 2) channels,
    /// under an id no buffer is using (`crate::pcm`). With no run of the arena long enough
    /// it is refused and counted in `Stats::pcm_refused`.
    ///
    /// The four PCM commands are applied when the graph receives them, in the order sent;
    /// a time on them is ignored.
    PcmReserve {
        buffer: PcmId,
        frames: u32,
        channels: u8,
    },
    /// Writes `count` samples at `offset` (in samples from the buffer's start; interleaved
    /// for a stereo buffer) of a reserved buffer. Writes come in order: `offset` must be where
    /// the last write ended. The samples themselves follow this command in the queue, 32 to
    /// a record as little-endian i16 ([`Sender::pcm_write`](crate::Sender::pcm_write) sends
    /// both). Given to [`Graph::send`](crate::Graph::send) it has no samples and is invalid:
    /// use [`Graph::pcm_write`](crate::Graph::pcm_write) there.
    PcmWrite {
        buffer: PcmId,
        offset: u32,
        count: u16,
    },
    /// Marks a buffer playable. Every sample must have been written.
    PcmReady {
        buffer: PcmId,
    },
    /// Returns a buffer's space to the arena. Voices playing it ramp out first, and the space
    /// (and the id) is free once they are silent.
    PcmFree {
        buffer: PcmId,
    },
    /// Starts a new piece on a music player (`crate::music`): stops it, empties its ring,
    /// rewinds its playhead and sets its loop and beat grid.
    ///
    /// `MusicTrack`, `MusicWrite` and `MusicEnd` are applied when the graph receives them, in
    /// the order sent, like the PCM commands; a time on them is ignored.
    MusicTrack {
        player: MusicId,
        track: MusicTrack,
    },
    /// Adds `count` samples to a music player's ring: frames of a left and right i16 for each
    /// stem. The samples follow this command in the queue, as a `PcmWrite`'s do
    /// ([`Sender::music_write`](crate::Sender::music_write) sends both). Given to
    /// [`Graph::send`](crate::Graph::send) it has no samples and is invalid: use
    /// [`Graph::music_write`](crate::Graph::music_write) there.
    MusicWrite {
        player: MusicId,
        count: u16,
    },
    /// Tells a music player its stream has ended: it plays what its ring holds and stops.
    MusicEnd {
        player: MusicId,
    },
    /// Sets where in its track a music player's first frame is, sent straight after its
    /// `MusicTrack` (3d's sections, `docs/design/3d-audio-rest.md` step 1): the stream then
    /// starts part-way through the track, and its loop, beat grid and end stay where the
    /// track puts them. Valid only while the player is stopped with an empty ring, and inside
    /// the track (before a known end). Applied on arrival, like `MusicTrack`.
    MusicEntry {
        player: MusicId,
        position: u32,
    },
    /// A transport command for a music player, at this command's time.
    Music {
        when: MusicWhen,
        action: MusicAction,
    },
}

/// Why bytes didn't decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    UnknownCommand(u8),
    UnknownSource(u8),
    UnknownParam(u8),
    UnknownCurve(u8),
    /// A music command's "when", action or fade curve.
    UnknownMusic(u8),
    /// A yes-or-no byte that is neither 0 nor 1.
    BadFlag(u8),
}

const PLAY: u8 = 1;
const STOP: u8 = 2;
const VOICE_GAIN: u8 = 3;
const BUS_GAIN: u8 = 4;
const BUS_MUTE: u8 = 5;
const SEND_GAIN: u8 = 6;
const COMPRESSOR: u8 = 7;
const SNAPSHOT: u8 = 8;
const VOICE_PAN: u8 = 9;
const BUS_BALANCE: u8 = 10;
const VOICE_RATE: u8 = 11;
const PCM_RESERVE: u8 = 12;
const PCM_WRITE: u8 = 13;
const PCM_READY: u8 = 14;
const PCM_FREE: u8 = 15;
const MUSIC_TRACK: u8 = 16;
const MUSIC_WRITE: u8 = 17;
const MUSIC_END: u8 = 18;
const MUSIC: u8 = 19;
const VOICE_LOWPASS: u8 = 20;
const MUSIC_ENTRY: u8 = 21;

const WHEN_NOW: u8 = 0;
const WHEN_BEAT: u8 = 1;
const WHEN_BAR: u8 = 2;
const WHEN_END: u8 = 3;
const MUSIC_PLAY: u8 = 1;
const MUSIC_STOP: u8 = 2;
const MUSIC_GAIN: u8 = 3;
const MUSIC_STEM_GAIN: u8 = 4;
const FADE_EQUAL_POWER: u8 = 0;
const FADE_LINEAR: u8 = 1;

const SINE: u8 = 1;
const NOISE: u8 = 2;
const PCM: u8 = 3;
const PATCH: u8 = 4;
const PCM_LOOP: u8 = 5;

const BEZIER: u8 = 255;

struct Writer([u8; COMMAND_BYTES]);

impl Writer {
    fn u8(&mut self, at: usize, v: u8) {
        self.0[at] = v;
    }
    fn u16(&mut self, at: usize, v: u16) {
        self.0[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, at: usize, v: u32) {
        self.0[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, at: usize, v: f32) {
        self.u32(at, v.to_bits());
    }
    fn f64(&mut self, at: usize, v: f64) {
        self.u64(at, v.to_bits());
    }
}

struct Reader<'a>(&'a [u8; COMMAND_BYTES]);

impl Reader<'_> {
    fn u8(&self, at: usize) -> u8 {
        self.0[at]
    }
    fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }
    fn u32(&self, at: usize) -> u32 {
        let mut b = [0u8; 4];
        b.copy_from_slice(&self.0[at..at + 4]);
        u32::from_le_bytes(b)
    }
    fn u64(&self, at: usize) -> u64 {
        let mut b = [0u8; 8];
        b.copy_from_slice(&self.0[at..at + 8]);
        u64::from_le_bytes(b)
    }
    fn f32(&self, at: usize) -> f32 {
        f32::from_bits(self.u32(at))
    }
    fn f64(&self, at: usize) -> f64 {
        f64::from_bits(self.u64(at))
    }
    fn gain(&self, at: usize) -> Gain {
        Gain::linear(self.f32(at))
    }
    fn flag(&self, at: usize) -> Result<bool, DecodeError> {
        match self.u8(at) {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(DecodeError::BadFlag(other)),
        }
    }
}

fn param_tag(param: CompressorParam) -> u8 {
    match param {
        CompressorParam::Threshold => 1,
        CompressorParam::Ratio => 2,
        CompressorParam::Makeup => 3,
    }
}

/// Encodes a command and its optional time (`None`: as soon as possible).
pub fn encode(command: &Command, at: Option<u64>) -> [u8; COMMAND_BYTES] {
    let mut w = Writer([0; COMMAND_BYTES]);
    if let Some(at) = at {
        w.u8(1, 1);
        w.u64(8, at);
    }
    match *command {
        Command::Play {
            voice,
            source,
            bus,
            gain,
            pan,
        } => {
            w.u8(0, PLAY);
            w.u32(20, voice.0);
            w.u16(24, bus.0);
            w.f32(28, gain.as_linear());
            w.f32(40, pan);
            match source {
                Source::Sine { hz } => {
                    w.u8(16, SINE);
                    w.f32(32, hz);
                }
                Source::Noise { seed } => {
                    w.u8(16, NOISE);
                    w.u64(32, seed);
                }
                Source::Pcm { buffer } => {
                    w.u8(16, PCM);
                    w.u32(32, buffer.0);
                }
                Source::PcmLoop { buffer } => {
                    w.u8(16, PCM_LOOP);
                    w.u32(32, buffer.0);
                }
                Source::Patch { patch, seed } => {
                    w.u8(16, PATCH);
                    w.u64(32, seed);
                    w.u16(44, patch.0);
                }
            }
        }
        Command::Stop { voice } => {
            w.u8(0, STOP);
            w.u32(16, voice.0);
        }
        Command::VoiceGain { voice, gain } => {
            w.u8(0, VOICE_GAIN);
            w.u32(16, voice.0);
            w.f32(20, gain.as_linear());
        }
        Command::VoicePan { voice, pan } => {
            w.u8(0, VOICE_PAN);
            w.u32(16, voice.0);
            w.f32(20, pan);
        }
        Command::VoiceRate { voice, rate } => {
            w.u8(0, VOICE_RATE);
            w.u32(16, voice.0);
            w.f32(20, rate);
        }
        Command::VoiceLowpass { voice, hz } => {
            w.u8(0, VOICE_LOWPASS);
            w.u32(16, voice.0);
            w.f32(20, hz);
        }
        Command::PcmReserve {
            buffer,
            frames,
            channels,
        } => {
            w.u8(0, PCM_RESERVE);
            w.u32(16, buffer.0);
            w.u32(20, frames);
            w.u8(24, channels);
        }
        Command::PcmWrite {
            buffer,
            offset,
            count,
        } => {
            w.u8(0, PCM_WRITE);
            w.u32(16, buffer.0);
            w.u32(20, offset);
            w.u16(24, count);
        }
        Command::PcmReady { buffer } => {
            w.u8(0, PCM_READY);
            w.u32(16, buffer.0);
        }
        Command::PcmFree { buffer } => {
            w.u8(0, PCM_FREE);
            w.u32(16, buffer.0);
        }
        Command::MusicTrack { player, track } => {
            w.u8(0, MUSIC_TRACK);
            w.u16(16, player.0);
            w.u8(18, track.looped as u8);
            w.u8(19, track.beats_per_bar);
            w.u32(20, track.start);
            w.u32(24, track.end);
            w.u32(28, track.first_beat);
            w.f32(32, track.bpm);
        }
        Command::MusicWrite { player, count } => {
            w.u8(0, MUSIC_WRITE);
            w.u16(16, player.0);
            w.u16(18, count);
        }
        Command::MusicEnd { player } => {
            w.u8(0, MUSIC_END);
            w.u16(16, player.0);
        }
        Command::MusicEntry { player, position } => {
            w.u8(0, MUSIC_ENTRY);
            w.u16(16, player.0);
            w.u32(20, position);
        }
        Command::Music { when, action } => {
            w.u8(0, MUSIC);
            // Bytes 16..20 hold the "when", 20..36 the action.
            let (when_tag, of) = match when {
                MusicWhen::Now => (WHEN_NOW, MusicId(0)),
                MusicWhen::Beat(of) => (WHEN_BEAT, of),
                MusicWhen::Bar(of) => (WHEN_BAR, of),
                MusicWhen::End(of) => (WHEN_END, of),
            };
            w.u8(16, when_tag);
            w.u16(18, of.0);
            let curve_tag = |curve| match curve {
                FadeCurve::EqualPower => FADE_EQUAL_POWER,
                FadeCurve::Linear => FADE_LINEAR,
            };
            w.u16(22, action.player().0);
            match action {
                MusicAction::Play { .. } => w.u8(20, MUSIC_PLAY),
                MusicAction::Stop { seconds, curve, .. } => {
                    w.u8(20, MUSIC_STOP);
                    w.u8(21, curve_tag(curve));
                    w.f32(32, seconds);
                }
                MusicAction::Gain {
                    gain,
                    seconds,
                    curve,
                    ..
                } => {
                    w.u8(20, MUSIC_GAIN);
                    w.u8(21, curve_tag(curve));
                    w.f32(28, gain.as_linear());
                    w.f32(32, seconds);
                }
                MusicAction::StemGain {
                    stem,
                    gain,
                    seconds,
                    curve,
                    ..
                } => {
                    w.u8(20, MUSIC_STEM_GAIN);
                    w.u8(21, curve_tag(curve));
                    w.u8(24, stem);
                    w.f32(28, gain.as_linear());
                    w.f32(32, seconds);
                }
            }
        }
        Command::BusGain { bus, gain } => {
            w.u8(0, BUS_GAIN);
            w.u16(16, bus.0);
            w.f32(20, gain.as_linear());
        }
        Command::BusBalance { bus, balance } => {
            w.u8(0, BUS_BALANCE);
            w.u16(16, bus.0);
            w.f32(20, balance);
        }
        Command::BusMute { bus, muted } => {
            w.u8(0, BUS_MUTE);
            w.u16(16, bus.0);
            w.u8(18, muted as u8);
        }
        Command::SendGain { send, gain } => {
            w.u8(0, SEND_GAIN);
            w.u16(16, send.0);
            w.f32(20, gain.as_linear());
        }
        Command::Compressor {
            bus,
            effect,
            param,
            value,
        } => {
            w.u8(0, COMPRESSOR);
            w.u16(16, bus.0);
            w.u8(18, effect);
            w.u8(19, param_tag(param));
            w.f32(20, value);
        }
        Command::Snapshot {
            snapshot,
            seconds,
            curve,
        } => {
            w.u8(0, SNAPSHOT);
            w.u16(16, snapshot.0);
            w.f32(20, seconds);
            match curve {
                Ease::Bezier { x1, y1, x2, y2 } => {
                    w.u8(24, BEZIER);
                    w.f64(32, x1);
                    w.f64(40, y1);
                    w.f64(48, x2);
                    w.f64(56, y2);
                }
                named => {
                    let index = Ease::FUNCTIONS
                        .iter()
                        .position(|&f| f == named)
                        .expect("every named curve is in Ease::FUNCTIONS");
                    w.u8(24, index as u8);
                }
            }
        }
    }
    w.0
}

/// Decodes a command and its time.
pub fn decode(bytes: &[u8; COMMAND_BYTES]) -> Result<(Command, Option<u64>), DecodeError> {
    let r = Reader(bytes);
    let at = if r.flag(1)? { Some(r.u64(8)) } else { None };
    let command = match r.u8(0) {
        PLAY => Command::Play {
            voice: VoiceId(r.u32(20)),
            bus: BusId(r.u16(24)),
            gain: r.gain(28),
            pan: r.f32(40),
            source: match r.u8(16) {
                SINE => Source::Sine { hz: r.f32(32) },
                NOISE => Source::Noise { seed: r.u64(32) },
                PCM => Source::Pcm {
                    buffer: PcmId(r.u32(32)),
                },
                PCM_LOOP => Source::PcmLoop {
                    buffer: PcmId(r.u32(32)),
                },
                PATCH => Source::Patch {
                    patch: PatchId(r.u16(44)),
                    seed: r.u64(32),
                },
                other => return Err(DecodeError::UnknownSource(other)),
            },
        },
        STOP => Command::Stop {
            voice: VoiceId(r.u32(16)),
        },
        VOICE_GAIN => Command::VoiceGain {
            voice: VoiceId(r.u32(16)),
            gain: r.gain(20),
        },
        VOICE_PAN => Command::VoicePan {
            voice: VoiceId(r.u32(16)),
            pan: r.f32(20),
        },
        VOICE_RATE => Command::VoiceRate {
            voice: VoiceId(r.u32(16)),
            rate: r.f32(20),
        },
        VOICE_LOWPASS => Command::VoiceLowpass {
            voice: VoiceId(r.u32(16)),
            hz: r.f32(20),
        },
        PCM_RESERVE => Command::PcmReserve {
            buffer: PcmId(r.u32(16)),
            frames: r.u32(20),
            channels: r.u8(24),
        },
        PCM_WRITE => Command::PcmWrite {
            buffer: PcmId(r.u32(16)),
            offset: r.u32(20),
            count: r.u16(24),
        },
        PCM_READY => Command::PcmReady {
            buffer: PcmId(r.u32(16)),
        },
        PCM_FREE => Command::PcmFree {
            buffer: PcmId(r.u32(16)),
        },
        MUSIC_TRACK => Command::MusicTrack {
            player: MusicId(r.u16(16)),
            track: MusicTrack {
                looped: r.flag(18)?,
                beats_per_bar: r.u8(19),
                start: r.u32(20),
                end: r.u32(24),
                first_beat: r.u32(28),
                bpm: r.f32(32),
            },
        },
        MUSIC_WRITE => Command::MusicWrite {
            player: MusicId(r.u16(16)),
            count: r.u16(18),
        },
        MUSIC_END => Command::MusicEnd {
            player: MusicId(r.u16(16)),
        },
        MUSIC_ENTRY => Command::MusicEntry {
            player: MusicId(r.u16(16)),
            position: r.u32(20),
        },
        MUSIC => {
            let when = match r.u8(16) {
                WHEN_NOW => MusicWhen::Now,
                WHEN_BEAT => MusicWhen::Beat(MusicId(r.u16(18))),
                WHEN_BAR => MusicWhen::Bar(MusicId(r.u16(18))),
                WHEN_END => MusicWhen::End(MusicId(r.u16(18))),
                other => return Err(DecodeError::UnknownMusic(other)),
            };
            let curve = match r.u8(21) {
                FADE_EQUAL_POWER => FadeCurve::EqualPower,
                FADE_LINEAR => FadeCurve::Linear,
                other => return Err(DecodeError::UnknownMusic(other)),
            };
            let player = MusicId(r.u16(22));
            let action = match r.u8(20) {
                MUSIC_PLAY => MusicAction::Play { player },
                MUSIC_STOP => MusicAction::Stop {
                    player,
                    seconds: r.f32(32),
                    curve,
                },
                MUSIC_GAIN => MusicAction::Gain {
                    player,
                    gain: r.gain(28),
                    seconds: r.f32(32),
                    curve,
                },
                MUSIC_STEM_GAIN => MusicAction::StemGain {
                    player,
                    stem: r.u8(24),
                    gain: r.gain(28),
                    seconds: r.f32(32),
                    curve,
                },
                other => return Err(DecodeError::UnknownMusic(other)),
            };
            Command::Music { when, action }
        }
        BUS_GAIN => Command::BusGain {
            bus: BusId(r.u16(16)),
            gain: r.gain(20),
        },
        BUS_BALANCE => Command::BusBalance {
            bus: BusId(r.u16(16)),
            balance: r.f32(20),
        },
        BUS_MUTE => Command::BusMute {
            bus: BusId(r.u16(16)),
            muted: r.flag(18)?,
        },
        SEND_GAIN => Command::SendGain {
            send: SendId(r.u16(16)),
            gain: r.gain(20),
        },
        COMPRESSOR => Command::Compressor {
            bus: BusId(r.u16(16)),
            effect: r.u8(18),
            param: match r.u8(19) {
                1 => CompressorParam::Threshold,
                2 => CompressorParam::Ratio,
                3 => CompressorParam::Makeup,
                other => return Err(DecodeError::UnknownParam(other)),
            },
            value: r.f32(20),
        },
        SNAPSHOT => Command::Snapshot {
            snapshot: SnapshotId(r.u16(16)),
            seconds: r.f32(20),
            curve: match r.u8(24) {
                BEZIER => Ease::Bezier {
                    x1: r.f64(32),
                    y1: r.f64(40),
                    x2: r.f64(48),
                    y2: r.f64(56),
                },
                i => *Ease::FUNCTIONS
                    .get(i as usize)
                    .ok_or(DecodeError::UnknownCurve(i))?,
            },
        },
        other => return Err(DecodeError::UnknownCommand(other)),
    };
    Ok((command, at))
}
