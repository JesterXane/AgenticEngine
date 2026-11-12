//! A recording audio sink: the audio stand-in of CLAUDE.md rule 5, the counterpart of
//! [`RecordingBackend`](crate::render::RecordingBackend) (`DECISIONS.md`, 2026-11-09, M3-Q17
//! (c)). It renders an `engine-audio` graph offline and keeps:
//! - the command log, each with the frames recorded when it was sent and its own time;
//! - every rendered sample, hashed for goldens with `engine-core`'s portable `StateHash`;
//! - numeric checks over a channel: peak, the largest step between frames, the first frame at
//!   a level, and dB.
//!
//! Every command goes through the same byte encoding as the audio-thread queue, so the sink
//! tests the encoding too.

use engine_audio::{
    AudioConfig, BusId, Command, CompressorParam, ConfigError, Gain, Graph, Layout, MusicAction,
    MusicWhen, Source, VoiceId, decode, encode,
};
use engine_core::ease::Ease;
use engine_core::state_hash::state_hash;

/// One command the sink was given.
#[derive(Clone, Debug, PartialEq)]
pub struct LoggedCommand {
    /// Frames recorded when it was sent. An untimed command takes effect at the start of the
    /// next block the graph renders, which can be later (`Graph::frame`).
    pub frame: u64,
    pub at: Option<u64>,
    pub command: Command,
}

/// Renders a graph offline and records what it was told and what it played.
pub struct RecordingSink {
    graph: Graph,
    pub log: Vec<LoggedCommand>,
    /// Interleaved stereo.
    pub samples: Vec<f32>,
    next_voice: u32,
}

impl RecordingSink {
    pub fn new(config: &AudioConfig, sample_rate: u32) -> Result<RecordingSink, ConfigError> {
        Ok(RecordingSink {
            graph: Graph::new(config, sample_rate)?,
            log: Vec::new(),
            samples: Vec::new(),
            next_voice: 1,
        })
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    /// For setup, such as `add_pcm`.
    pub fn graph_mut(&mut self) -> &mut Graph {
        &mut self.graph
    }

    pub fn layout(&self) -> &Layout {
        self.graph.layout()
    }

    /// Sends a command through the byte encoding, and logs it.
    pub fn send(&mut self, command: Command, at: Option<u64>) {
        let (decoded, decoded_at) =
            decode(&encode(&command, at)).expect("an encoded command decodes");
        self.log.push(LoggedCommand {
            frame: self.frames() as u64,
            at,
            command,
        });
        self.graph.send(decoded, decoded_at);
    }

    /// Plays a source in the centre on a new voice, numbered from 1.
    pub fn play(&mut self, source: Source, bus: BusId, gain: Gain, at: Option<u64>) -> VoiceId {
        self.play_panned(source, bus, gain, 0.0, at)
    }

    /// Plays a source at a pan in [-1 (left), 1 (right)] on a new voice.
    pub fn play_panned(
        &mut self,
        source: Source,
        bus: BusId,
        gain: Gain,
        pan: f32,
        at: Option<u64>,
    ) -> VoiceId {
        let voice = VoiceId(self.next_voice);
        self.next_voice += 1;
        self.send(
            Command::Play {
                voice,
                source,
                bus,
                gain,
                pan,
            },
            at,
        );
        voice
    }

    /// Renders `frames` more frames in one call.
    pub fn render(&mut self, frames: usize) {
        let start = self.samples.len();
        self.samples.resize(start + 2 * frames, 0.0);
        self.graph.render(&mut self.samples[start..]);
    }

    /// Frames recorded.
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }

    pub fn left(&self) -> Vec<f32> {
        self.samples.iter().step_by(2).copied().collect()
    }

    pub fn right(&self) -> Vec<f32> {
        self.samples.iter().skip(1).step_by(2).copied().collect()
    }

    /// The hash of every sample recorded.
    pub fn hash(&self) -> u64 {
        hash_samples(&self.samples)
    }

    /// The command log as readable lines, for asserts and for agents.
    pub fn describe(&self) -> Vec<String> {
        self.log
            .iter()
            .map(|c| {
                let when = match c.at {
                    Some(at) => format!("at frame {at}"),
                    None => "now".to_string(),
                };
                format!("frame {}: {} {when}", c.frame, describe_command(&c.command))
            })
            .collect()
    }
}

fn db(gain: Gain) -> String {
    format!("{:.2} dB", gain.as_db())
}

fn describe_command(command: &Command) -> String {
    match command {
        Command::Play {
            voice,
            source,
            bus,
            gain,
            pan,
        } => {
            let source = match source {
                Source::Sine { hz } => format!("sine {hz:.2} Hz"),
                Source::Noise { seed } => format!("noise seed {seed}"),
                Source::Pcm { buffer } => format!("pcm {}", buffer.0),
                Source::PcmLoop { buffer } => format!("pcm {} looped", buffer.0),
                Source::Patch { patch, seed } => format!("patch {} seed {seed}", patch.0),
            };
            format!(
                "play voice {} {source} on bus {} at {} pan {pan:.2}",
                voice.0,
                bus.0,
                db(*gain)
            )
        }
        Command::Stop { voice } => format!("stop voice {}", voice.0),
        Command::VoiceGain { voice, gain } => format!("voice {} gain {}", voice.0, db(*gain)),
        Command::VoicePan { voice, pan } => format!("voice {} pan {pan:.2}", voice.0),
        Command::VoiceRate { voice, rate } => format!("voice {} rate {rate:.2}", voice.0),
        Command::VoiceLowpass { voice, hz } => format!("voice {} low-pass {hz:.0} Hz", voice.0),
        Command::PcmReserve {
            buffer,
            frames,
            channels,
        } => format!(
            "reserve pcm {}: {frames} frames, {channels} channels",
            buffer.0
        ),
        Command::PcmWrite {
            buffer,
            offset,
            count,
        } => format!("write pcm {}: {count} samples at {offset}", buffer.0),
        Command::PcmReady { buffer } => format!("pcm {} ready", buffer.0),
        Command::PcmFree { buffer } => format!("free pcm {}", buffer.0),
        Command::MusicTrack { player, track } => {
            let looped = if track.looped {
                format!("loop {}..{}", track.start, track.end)
            } else {
                "no loop".to_string()
            };
            let grid = if track.bpm > 0.0 {
                format!(
                    "{:.2} bpm in {} from frame {}",
                    track.bpm, track.beats_per_bar, track.first_beat
                )
            } else {
                "no beat grid".to_string()
            };
            format!("music {} track, {looped}, {grid}", player.0)
        }
        Command::MusicWrite { player, count } => {
            format!("write music {}: {count} samples", player.0)
        }
        Command::MusicEnd { player } => format!("music {} stream ends", player.0),
        Command::MusicEntry { player, position } => {
            format!("music {} enters its track at {position}", player.0)
        }
        Command::Music { when, action } => {
            let action = match action {
                MusicAction::Play { player } => format!("play music {}", player.0),
                MusicAction::Stop {
                    player,
                    seconds,
                    curve,
                } => format!("stop music {} over {seconds:.3} s {curve:?}", player.0),
                MusicAction::Gain {
                    player,
                    gain,
                    seconds,
                    curve,
                } => format!(
                    "music {} gain {} over {seconds:.3} s {curve:?}",
                    player.0,
                    db(*gain)
                ),
                MusicAction::StemGain {
                    player,
                    stem,
                    gain,
                    seconds,
                    curve,
                } => format!(
                    "music {} stem {stem} gain {} over {seconds:.3} s {curve:?}",
                    player.0,
                    db(*gain)
                ),
            };
            match when {
                MusicWhen::Now => action,
                MusicWhen::Beat(of) => format!("{action} on music {}'s next beat", of.0),
                MusicWhen::Bar(of) => format!("{action} on music {}'s next bar", of.0),
                MusicWhen::End(of) => format!("{action} at music {}'s end", of.0),
            }
        }
        Command::BusGain { bus, gain } => format!("bus {} gain {}", bus.0, db(*gain)),
        Command::BusMute { bus, muted } => {
            format!("bus {} {}", bus.0, if *muted { "mute" } else { "unmute" })
        }
        Command::BusBalance { bus, balance } => format!("bus {} balance {balance:.2}", bus.0),
        Command::SendGain { send, gain } => format!("send {} gain {}", send.0, db(*gain)),
        Command::Compressor {
            bus,
            effect,
            param,
            value,
        } => {
            let param = match param {
                CompressorParam::Threshold => "threshold",
                CompressorParam::Ratio => "ratio",
                CompressorParam::Makeup => "makeup",
            };
            format!("bus {} effect {effect} {param} {value:.2}", bus.0)
        }
        Command::Snapshot {
            snapshot,
            seconds,
            curve,
        } => {
            let curve = match curve {
                Ease::Bezier { .. } => "bezier".to_string(),
                named => format!("{named:?}"),
            };
            format!("snapshot {} over {seconds:.3} s {curve}", snapshot.0)
        }
    }
}

/// The portable hash of samples: their bit patterns, with every NaN as the canonical NaN.
pub fn hash_samples(samples: &[f32]) -> u64 {
    state_hash(samples)
}

/// The largest absolute sample.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

/// The largest absolute change between neighbouring samples of one channel: a click shows up
/// as a large step.
pub fn max_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
}

/// The first index whose absolute sample is at least `level`.
pub fn first_at_or_above(samples: &[f32], level: f32) -> Option<usize> {
    samples.iter().position(|s| s.abs() >= level)
}

/// A linear amplitude in dB; 0 gives minus infinity.
pub fn to_db(amplitude: f32) -> f32 {
    Gain::linear(amplitude.abs()).as_db()
}
