//! The mixer graph: voices into a bus tree, rendered in fixed 128-frame stereo blocks at the
//! device's rate (`DECISIONS.md`, 2026-11-09, M3-Q6 (a)), adapted to any callback size.
//!
//! A voice is mono, panned by the equal-power law, or (a stereo buffer) stereo, panned by the
//! stereo law; each bus has a stereo balance after its gain and mute (`crate::pan`). Every
//! voice has a playback rate (`crate::source`).
//!
//! Each block is split at the frames where timed commands fall, so a command takes effect on
//! exactly its frame (M3-Q13 (b)). Within a piece, voices add into their buses, then every
//! bus runs in the layout's order: its compressors, its gain and mute, then its output goes to
//! its parent (or the output, for the root) and its sends. Sends and sidechain keys both take
//! a bus's output after its gain and mute (my detail).
//!
//! Nothing on the render path allocates: every buffer is made in [`Graph::new`] and
//! [`Graph::add_pcm`] (or [`Graph::add_pcm_stereo`]).

use crate::command::{COMMAND_BYTES, Command, CompressorParam, decode};
use crate::compressor::Compressor;
use crate::config::{AudioConfig, BusId, ConfigError, Layout, Target};
use crate::gain::{Gain, Ramp};
use crate::lowpass::VoiceLowpass;
use crate::music::{Cued, MusicAction, MusicId, MusicMeter, MusicPlayer, MusicWhen};
use crate::pan::{balance_matrix, pan_gains};
use crate::patch::{PatchPlan, PatchState};
use crate::pcm::{Freed, PcmStore, RECORD_SAMPLES, Reserved};
use crate::queue::Consumer;
use crate::report::{ENDED_STAGED, Report, ReportWriter};
use crate::source::{Oscillator, PcmId, Source, VoiceId};
use engine_core::ease::Ease;
use std::ops::Range;

/// Frames per block.
pub const BLOCK_FRAMES: usize = 128;
/// Output channels: stereo, interleaved left then right.
pub const CHANNELS: usize = 2;
const BLOCK_SAMPLES: usize = BLOCK_FRAMES * CHANNELS;
/// Timed commands waiting for their frame (my detail); past this, new ones are dropped.
pub const PENDING_CAPACITY: usize = 1024;

/// Counters for what the graph refused or did on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Commands dropped because [`PENDING_CAPACITY`] commands were already waiting.
    pub dropped: u64,
    /// Commands that didn't decode or named a bus, send, effect, snapshot or buffer that
    /// doesn't exist, and PCM commands out of turn (`crate::pcm`).
    pub invalid: u64,
    /// Voices stolen by the voice cap.
    pub stolen: u64,
    /// PCM loads refused because no run of the arena was long enough.
    pub pcm_refused: u64,
    /// Times a playing music player's ring ran dry (`crate::music`).
    pub music_underruns: u64,
    /// Music samples written to a ring that had no room for them.
    pub music_dropped: u64,
}

struct Voice {
    id: VoiceId,
    bus: u16,
    oscillator: Oscillator,
    gain: Ramp,
    /// Whether the source is a stereo buffer.
    stereo: bool,
    /// The pan as a matrix `[left from left, left from right, right from left, right from
    /// right]`, each ramped. A mono voice uses the first and last as its left and right gains.
    pan: [Ramp; 4],
    /// The playback rate.
    rate: Ramp,
    /// The low-pass positional audio sets (`crate::lowpass`).
    lowpass: VoiceLowpass,
    /// Frames rendered so far.
    played: u64,
    stopping: bool,
    /// When it started, for stealing the oldest.
    started: u64,
}

/// A voice's pan matrix: the equal-power gains for a mono voice, the stereo law for a stereo
/// one.
fn voice_pan(stereo: bool, pan: f32) -> [f32; 4] {
    if stereo {
        balance_matrix(pan)
    } else {
        let (left, right) = pan_gains(pan);
        [left, 0.0, 0.0, right]
    }
}

struct Bus {
    samples: [f32; BLOCK_SAMPLES],
    gain: Ramp,
    mute: Ramp,
    /// The balance last set (clamped), and its matrix's four coefficients, each ramped.
    balance: f32,
    matrix: [Ramp; 4],
    parent: Option<u16>,
    sends: Range<usize>,
    compressors: Vec<Compressor>,
}

struct SendState {
    to: u16,
    gain: Ramp,
}

struct Pending {
    at: u64,
    command: Command,
}

struct MoveValue {
    target: Target,
    from: f32,
    to: f32,
    /// False once a direct command has taken the value over.
    live: bool,
}

/// The snapshot being moved to.
struct Move {
    values: Vec<MoveValue>,
    elapsed: u64,
    duration: u64,
    curve: Ease,
    active: bool,
}

/// The audio graph. It runs on the audio thread (or in the recording sink); the game talks to
/// it through commands.
pub struct Graph {
    rate: u32,
    layout: Layout,
    ramp: u32,
    /// Frames rendered into blocks so far: where the next block starts.
    frame: u64,
    buses: Vec<Bus>,
    sends: Vec<SendState>,
    voices: Vec<Option<Voice>>,
    cap: usize,
    playing: usize,
    started: u64,
    pcm: PcmStore,
    /// The config's patches at this sample rate.
    patches: Vec<PatchPlan>,
    /// A patch voice's state, one for each voice slot.
    patch_states: Vec<PatchState>,
    music: Vec<MusicPlayer>,
    meter: MusicMeter,
    pending: Vec<Pending>,
    snapshot: Move,
    output: Ramp,
    block: [f32; BLOCK_SAMPLES],
    /// Samples of `block` already handed out.
    used: usize,
    scratch: [f32; BLOCK_SAMPLES],
    stats: Stats,
    /// Voices that stopped playing since the last report (`crate::report`), and how many
    /// more there was no room to keep.
    ended: Vec<VoiceId>,
    ended_lost: u64,
}

/// `seconds` at `rate`, rounded to whole frames; 0 for a negative or non-finite time.
fn frames(seconds: f32, rate: u32) -> u64 {
    if seconds.is_finite() && seconds > 0.0 {
        libm::round(seconds as f64 * rate as f64) as u64
    } else {
        0
    }
}

/// A balance as stored: clamped to [-1, 1], NaN the centre.
fn clamp_balance(balance: f32) -> f32 {
    if balance.is_nan() {
        0.0
    } else {
        balance.clamp(-1.0, 1.0)
    }
}

/// A target's current value (a balance is the one last set).
fn current(buses: &mut [Bus], sends: &mut [SendState], target: Target) -> Option<f32> {
    match target {
        Target::Balance(b) => buses.get(b.0 as usize).map(|b| b.balance),
        other => param(buses, sends, other).map(|r| r.value()),
    }
}

/// Ramps a target to `value` over `frames`; false if it doesn't exist. A balance ramps its
/// matrix's coefficients.
fn move_to(
    buses: &mut [Bus],
    sends: &mut [SendState],
    target: Target,
    value: f32,
    frames: u32,
) -> bool {
    match target {
        Target::Balance(b) => match buses.get_mut(b.0 as usize) {
            Some(bus) => {
                bus.balance = clamp_balance(value);
                for (ramp, to) in bus.matrix.iter_mut().zip(balance_matrix(bus.balance)) {
                    ramp.set(to, frames);
                }
                true
            }
            None => false,
        },
        other => match param(buses, sends, other) {
            Some(r) => {
                r.set(value, frames);
                true
            }
            None => false,
        },
    }
}

fn param<'a>(
    buses: &'a mut [Bus],
    sends: &'a mut [SendState],
    target: Target,
) -> Option<&'a mut Ramp> {
    match target {
        Target::BusGain(b) => buses.get_mut(b.0 as usize).map(|b| &mut b.gain),
        Target::SendGain(s) => sends.get_mut(s.0 as usize).map(|s| &mut s.gain),
        Target::Threshold(b, e) => buses
            .get_mut(b.0 as usize)?
            .compressors
            .get_mut(e as usize)
            .map(|c| &mut c.threshold),
        Target::Ratio(b, e) => buses
            .get_mut(b.0 as usize)?
            .compressors
            .get_mut(e as usize)
            .map(|c| &mut c.ratio),
        Target::Makeup(b, e) => buses
            .get_mut(b.0 as usize)?
            .compressors
            .get_mut(e as usize)
            .map(|c| &mut c.makeup),
        Target::Balance(_) => None,
    }
}

impl Graph {
    /// Builds the graph for a config at the device's sample rate.
    pub fn new(config: &AudioConfig, sample_rate: u32) -> Result<Graph, ConfigError> {
        let layout = config.layout()?;
        if sample_rate == 0 {
            return Err(ConfigError::BadValue {
                what: "sample rate 0".into(),
            });
        }
        let mut sends = Vec::with_capacity(layout.sends.len());
        for send in &layout.sends {
            sends.push(SendState {
                to: send.to.0,
                gain: Ramp::new(send.gain),
            });
        }
        let buses = layout
            .buses
            .iter()
            .enumerate()
            .map(|(i, plan)| {
                let first = layout.sends.iter().position(|s| s.from.0 as usize == i);
                let count = layout
                    .sends
                    .iter()
                    .filter(|s| s.from.0 as usize == i)
                    .count();
                let start = first.unwrap_or(0);
                Bus {
                    samples: [0.0; BLOCK_SAMPLES],
                    gain: Ramp::new(plan.gain),
                    mute: Ramp::new(if plan.muted { 0.0 } else { 1.0 }),
                    balance: clamp_balance(plan.balance),
                    matrix: balance_matrix(plan.balance).map(Ramp::new),
                    parent: plan.parent.map(|p| p.0),
                    sends: start..start + count,
                    compressors: plan
                        .compressors
                        .iter()
                        .map(|c| Compressor::new(c, sample_rate))
                        .collect(),
                }
            })
            .collect();
        let cap = layout.voice_cap as usize;
        let patches: Vec<PatchPlan> = layout
            .patches
            .iter()
            .map(|patch| PatchPlan::new(patch, sample_rate))
            .collect();
        let most_layers = patches
            .iter()
            .map(PatchPlan::layer_count)
            .max()
            .unwrap_or(0);
        let most_values = layout.snapshots.iter().map(Vec::len).max().unwrap_or(0);
        let ramp = frames(layout.ramp_seconds, sample_rate) as u32;
        Ok(Graph {
            rate: sample_rate,
            ramp,
            frame: 0,
            buses,
            sends,
            // Room for a full set of voices plus as many fading out after a steal.
            voices: (0..2 * cap).map(|_| None).collect(),
            cap,
            playing: 0,
            started: 0,
            pcm: PcmStore::new(layout.pcm_arena_samples, layout.pcm_buffers as usize),
            patch_states: vec![PatchState::with_layers(most_layers); 2 * cap],
            meter: MusicMeter::new(layout.music.len()),
            music: layout
                .music
                .iter()
                .map(|(desc, bus)| {
                    MusicPlayer::new(
                        bus.0,
                        desc.stems as usize,
                        desc.ring_frames(sample_rate) as usize,
                        sample_rate,
                    )
                })
                .collect(),
            patches,
            pending: Vec::with_capacity(PENDING_CAPACITY),
            snapshot: Move {
                values: Vec::with_capacity(most_values),
                elapsed: 0,
                duration: 0,
                curve: Ease::Linear,
                active: false,
            },
            output: Ramp::new(1.0),
            block: [0.0; BLOCK_SAMPLES],
            used: BLOCK_SAMPLES,
            scratch: [0.0; BLOCK_SAMPLES],
            stats: Stats::default(),
            ended: Vec::with_capacity(ENDED_STAGED),
            ended_lost: 0,
            layout,
        })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Frames rendered into blocks so far: an untimed command takes effect here.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Voices playing, not counting those ramping out.
    pub fn voices(&self) -> usize {
        self.playing
    }

    /// Whether a voice is playing and not ramping out.
    pub fn is_playing(&self, voice: VoiceId) -> bool {
        self.voices
            .iter()
            .flatten()
            .any(|v| v.id == voice && !v.stopping)
    }

    /// Adds a mono PCM buffer for `Source::Pcm`. This allocates: call it before the graph
    /// moves to the audio thread.
    pub fn add_pcm(&mut self, samples: Vec<f32>) -> PcmId {
        self.pcm.add_owned(1, samples)
    }

    /// Adds a stereo PCM buffer, interleaved left then right; a trailing odd sample is
    /// dropped. Like [`Graph::add_pcm`], it allocates and is for before the graph starts.
    pub fn add_pcm_stereo(&mut self, mut samples: Vec<f32>) -> PcmId {
        samples.truncate(samples.len() / 2 * 2);
        self.pcm.add_owned(2, samples)
    }

    /// Writes samples into a buffer reserved with `PcmReserve`, at `offset` (in samples from
    /// its start), and applies at once. This is [`Command::PcmWrite`] for callers that hold
    /// the graph (the recording sink, a worklet's message handler); the queue carries the
    /// same thing for [`Sender::pcm_write`](crate::Sender::pcm_write). False, and counted as
    /// invalid, if the buffer isn't loading, the offset isn't where the last write ended, or
    /// the samples don't fit.
    pub fn pcm_write(&mut self, buffer: PcmId, offset: u32, samples: &[i16]) -> bool {
        let written = self.pcm.write(buffer, offset as usize, samples);
        if !written {
            self.stats.invalid += 1;
        }
        written
    }

    /// Whether a buffer loaded into the arena is ready to play.
    pub fn pcm_ready(&self, buffer: PcmId) -> bool {
        self.pcm.is_ready(buffer)
    }

    /// Samples of the PCM arena not reserved (they may be in several runs).
    pub fn pcm_arena_free(&self) -> usize {
        self.pcm.arena_free()
    }

    /// Ramps the whole output to a gain (the host's fade for focus and suspend).
    pub fn set_output_gain(&mut self, gain: Gain) {
        self.output.set(gain.as_linear(), self.ramp);
    }

    /// Whether the output has finished ramping to silence.
    pub fn output_silent(&self) -> bool {
        self.output.settled() && self.output.value() == 0.0
    }

    /// Queues a command for its frame (`None`, or a frame already rendered: the next block).
    /// The PCM commands are applied here and now instead, in the order they arrive.
    pub fn send(&mut self, command: Command, at: Option<u64>) {
        if matches!(
            command,
            Command::PcmReserve { .. }
                | Command::PcmWrite { .. }
                | Command::PcmReady { .. }
                | Command::PcmFree { .. }
        ) {
            self.apply_pcm(command);
            return;
        }
        if matches!(
            command,
            Command::MusicTrack { .. }
                | Command::MusicWrite { .. }
                | Command::MusicEnd { .. }
                | Command::MusicEntry { .. }
        ) {
            self.apply_stream(command);
            // A new track lets go of the commands that waited on the old one.
            self.release_cues(self.frame);
            return;
        }
        let at = at.unwrap_or(self.frame).max(self.frame);
        if self.pending.len() >= PENDING_CAPACITY {
            self.stats.dropped += 1;
            return;
        }
        let index = self.pending.partition_point(|p| p.at <= at);
        self.pending.insert(index, Pending { at, command });
    }

    /// Takes every command waiting in the queue.
    pub fn drain(&mut self, queue: &mut Consumer) {
        self.take_records(&mut || queue.pop());
    }

    /// Takes a batch of records as bytes: what [`Consumer::take_batch`] gave on the game's
    /// side, for a graph in another memory (the web worklet, where the batch is posted as a
    /// message). It is the same as [`Graph::drain`] on the same records. Returns the whole
    /// records taken. Bytes past the last whole record are ignored and counted invalid; so
    /// is a write command whose sample records were cut off.
    pub fn receive(&mut self, bytes: &[u8]) -> usize {
        let (records, odd) = bytes.as_chunks::<COMMAND_BYTES>();
        if !odd.is_empty() {
            self.stats.invalid += 1;
        }
        let mut records = records.iter();
        self.take_records(&mut || records.next().copied());
        bytes.len() / COMMAND_BYTES
    }

    /// Takes records from `next` until it runs out: commands, and the records of samples that
    /// follow each write command.
    fn take_records(&mut self, next: &mut dyn FnMut() -> Option<[u8; COMMAND_BYTES]>) {
        while let Some(bytes) = next() {
            match decode(&bytes) {
                Ok((
                    Command::PcmWrite {
                        buffer,
                        offset,
                        count,
                    },
                    _,
                )) => self.drain_samples(next, buffer, offset as usize, count as usize),
                Ok((Command::MusicWrite { player, count }, _)) => {
                    self.drain_music(next, player, count as usize)
                }
                Ok((command, at)) => self.send(command, at),
                Err(_) => self.stats.invalid += 1,
            }
        }
    }

    /// Takes the records of samples that follow a `PcmWrite` and writes them. A write the
    /// buffer can't take is counted invalid once, and its records are still taken, so the
    /// commands after them stay in step.
    fn drain_samples(
        &mut self,
        next: &mut dyn FnMut() -> Option<[u8; COMMAND_BYTES]>,
        buffer: PcmId,
        offset: usize,
        count: usize,
    ) {
        let mut written = true;
        let mut done = 0;
        while done < count {
            // `Sender::pcm_write` queues a command and its records together, so they are here.
            let Some(record) = next() else {
                written = false;
                break;
            };
            let n = (count - done).min(RECORD_SAMPLES);
            written &= self.pcm.write_le(buffer, offset + done, &record[..2 * n]);
            done += n;
        }
        if !written {
            self.stats.invalid += 1;
        }
    }

    /// Takes the records of samples that follow a `MusicWrite` into the player's ring.
    /// Samples the ring has no room for are dropped and counted.
    fn drain_music(
        &mut self,
        next: &mut dyn FnMut() -> Option<[u8; COMMAND_BYTES]>,
        player: MusicId,
        count: usize,
    ) {
        let mut done = 0;
        let mut known = true;
        while done < count {
            let Some(record) = next() else {
                known = false;
                break;
            };
            let n = (count - done).min(RECORD_SAMPLES);
            match self.music.get_mut(player.0 as usize) {
                Some(music) => {
                    let fitted = music.write_le(&record[..2 * n]);
                    self.stats.music_dropped += (n - fitted) as u64;
                }
                None => known = false,
            }
            done += n;
        }
        if !known {
            self.stats.invalid += 1;
        }
    }

    /// Adds samples to a music player's ring (frames of a left and right i16 for each stem)
    /// and returns how many fitted; the rest are dropped and counted in
    /// `Stats::music_dropped`. This is [`Command::MusicWrite`] for callers that hold the
    /// graph; an unknown player takes none and counts as invalid.
    pub fn music_write(&mut self, player: MusicId, samples: &[i16]) -> usize {
        match self.music.get_mut(player.0 as usize) {
            Some(music) => {
                let fitted = music.write(samples);
                self.stats.music_dropped += (samples.len() - fitted) as u64;
                fitted
            }
            None => {
                self.stats.invalid += 1;
                0
            }
        }
    }

    /// Whether a music player is playing (or waiting in an underrun).
    pub fn music_playing(&self, player: MusicId) -> bool {
        self.music
            .get(player.0 as usize)
            .is_some_and(MusicPlayer::playing)
    }

    /// Whole frames waiting in a music player's ring.
    pub fn music_buffered(&self, player: MusicId) -> usize {
        self.music
            .get(player.0 as usize)
            .map_or(0, MusicPlayer::buffered)
    }

    /// Frames that have left a music player's ring since the graph was built, played or
    /// thrown away. A feeder subtracts it from what it has written to know the ring's room.
    pub fn music_taken(&self, player: MusicId) -> u64 {
        self.music
            .get(player.0 as usize)
            .map_or(0, MusicPlayer::taken)
    }

    /// A music player's playhead in its track, in frames.
    pub fn music_position(&self, player: MusicId) -> u64 {
        self.music
            .get(player.0 as usize)
            .map_or(0, MusicPlayer::position)
    }

    /// A handle that reads every player's `music_taken` from another thread.
    pub fn music_meter(&self) -> MusicMeter {
        self.meter.clone()
    }

    /// Notes that a voice is no longer playing (or never started), for the next report.
    fn note_ended(&mut self, voice: VoiceId) {
        if self.ended.len() < ENDED_STAGED {
            self.ended.push(voice);
        } else {
            self.ended_lost += 1;
        }
    }

    /// Writes the report back to the game (`crate::report`): the counters, each music
    /// player's frames taken, and the voices that stopped playing since the last report. Call
    /// it on the audio thread after rendering. Ended voices the channel has no room for wait
    /// here for the next call (up to [`ENDED_STAGED`]; the rest are counted as lost).
    pub fn report(&mut self, writer: &mut ReportWriter) {
        let taken = writer.write(
            self.frame,
            &self.stats,
            self.ended_lost,
            self.music.iter().map(MusicPlayer::taken),
            &self.ended,
        );
        self.ended.drain(..taken);
    }

    /// Fills a report directly, for a graph that has no channel to its game (the web worklet,
    /// which then posts [`Report::write_bytes`]): the same contents [`Graph::report`] writes.
    /// `report`'s lists are cleared and filled, so a kept report stops allocating once its
    /// lists have grown.
    pub fn fill_report(&mut self, report: &mut Report) {
        report.frame = self.frame;
        report.stats = self.stats;
        report.ended_lost = self.ended_lost;
        report.music_taken.clear();
        report
            .music_taken
            .extend(self.music.iter().map(MusicPlayer::taken));
        report.ended.clear();
        report.ended.append(&mut self.ended);
    }

    /// Moves the voices that stopped playing since the last report (or the last call) onto
    /// the end of `out`: the report's list for a caller that holds the graph, such as the
    /// recording sink.
    pub fn take_ended(&mut self, out: &mut Vec<VoiceId>) {
        out.append(&mut self.ended);
    }

    /// Ended voices that could not be kept for a report, counted since the graph was built.
    pub fn ended_lost(&self) -> u64 {
        self.ended_lost
    }

    fn apply_stream(&mut self, command: Command) {
        let valid = match command {
            Command::MusicTrack { player, track } => self
                .music
                .get_mut(player.0 as usize)
                .is_some_and(|music| music.set_track(track)),
            Command::MusicEnd { player } => self
                .music
                .get_mut(player.0 as usize)
                .map(MusicPlayer::end)
                .is_some(),
            Command::MusicEntry { player, position } => self
                .music
                .get_mut(player.0 as usize)
                .is_some_and(|music| music.set_entry(position)),
            // A `MusicWrite` that reaches here came without its samples.
            _ => false,
        };
        if !valid {
            self.stats.invalid += 1;
        }
    }

    fn apply_music(&mut self, action: MusicAction) {
        let (ramp, rate) = (self.ramp, self.rate);
        let Some(music) = self.music.get_mut(action.player().0 as usize) else {
            self.stats.invalid += 1;
            return;
        };
        // Every fade takes at least the ramp, so none clicks.
        let fade = |seconds: f32| frames(seconds, rate).max(ramp as u64);
        let valid = match action {
            MusicAction::Play { .. } => {
                music.play(ramp);
                true
            }
            MusicAction::Stop { seconds, curve, .. } => {
                music.stop(fade(seconds), curve);
                true
            }
            MusicAction::Gain {
                gain,
                seconds,
                curve,
                ..
            } => {
                music.set_gain(gain.as_linear(), fade(seconds), curve);
                true
            }
            MusicAction::StemGain {
                stem,
                gain,
                seconds,
                curve,
                ..
            } => music.set_stem_gain(stem as usize, gain.as_linear(), fade(seconds), curve),
        };
        if !valid {
            self.stats.invalid += 1;
        }
    }

    /// Applies a transport command that waits for a player's beat, bar or end: it joins that
    /// player's waiting commands, or applies now if there is nothing to wait for.
    fn cue_music(&mut self, when: MusicWhen, action: MusicAction) {
        let of = match when {
            MusicWhen::Now => return self.apply_music(action),
            MusicWhen::Beat(of) | MusicWhen::Bar(of) | MusicWhen::End(of) => of,
        };
        match self
            .music
            .get_mut(of.0 as usize)
            .map(|m| m.cue(when, action))
        {
            Some(Cued::Waiting) => {}
            Some(Cued::Now) => self.apply_music(action),
            Some(Cued::Full) => self.stats.dropped += 1,
            None => self.stats.invalid += 1,
        }
    }

    /// Queues a command for a frame, in time order after those already there.
    fn queue(&mut self, at: u64, command: Command) {
        let index = self.pending.partition_point(|p| p.at <= at);
        self.pending.insert(index, Pending { at, command });
    }

    /// Moves the waiting music commands that come due in the next `within` frames into the
    /// timed queue, each at its exact frame. `now` is the frame about to be rendered.
    fn schedule_cues(&mut self, now: u64, within: usize) {
        for i in 0..self.music.len() {
            while self.pending.len() < PENDING_CAPACITY {
                let Some((frames, action)) = self.music[i].take_due(within as u64) else {
                    break;
                };
                let when = MusicWhen::Now;
                self.queue(now + frames, Command::Music { when, action });
            }
        }
    }

    /// Queues, for frame `at`, the commands that waited on players that have stopped or
    /// changed track.
    fn release_cues(&mut self, at: u64) {
        for i in 0..self.music.len() {
            while let Some(action) = self.music[i].take_released() {
                if self.pending.len() >= PENDING_CAPACITY {
                    self.stats.dropped += 1;
                    continue;
                }
                let when = MusicWhen::Now;
                self.queue(at, Command::Music { when, action });
            }
        }
    }

    fn apply_pcm(&mut self, command: Command) {
        match command {
            Command::PcmReserve {
                buffer,
                frames,
                channels,
            } => match self.pcm.reserve(buffer, frames, channels) {
                Reserved::Done => {}
                Reserved::Invalid => self.stats.invalid += 1,
                Reserved::Refused => self.stats.pcm_refused += 1,
            },
            Command::PcmReady { buffer } => {
                if !self.pcm.ready(buffer) {
                    self.stats.invalid += 1;
                }
            }
            Command::PcmFree { buffer } => match self.pcm.free(buffer) {
                Freed::Done => {}
                Freed::Invalid => self.stats.invalid += 1,
                Freed::Waiting => {
                    // Ramp out the voices playing it; the space returns when they end.
                    let ramp = self.ramp;
                    for voice in self.voices.iter_mut().flatten() {
                        if voice.oscillator.buffer() == Some(buffer) && !voice.stopping {
                            voice.stopping = true;
                            voice.gain.set(0.0, ramp);
                            self.playing -= 1;
                        }
                    }
                }
            },
            // A `PcmWrite` that reaches here came without its samples (module docs of
            // `crate::command`); nothing else is passed in.
            _ => self.stats.invalid += 1,
        }
    }

    /// Fills `out` with interleaved stereo frames. A trailing odd sample is left alone.
    pub fn render(&mut self, out: &mut [f32]) {
        let wanted = out.len() / CHANNELS * CHANNELS;
        let mut done = 0;
        while done < wanted {
            if self.used == BLOCK_SAMPLES {
                self.render_block();
                self.used = 0;
            }
            let n = (BLOCK_SAMPLES - self.used).min(wanted - done);
            out[done..done + n].copy_from_slice(&self.block[self.used..self.used + n]);
            self.used += n;
            done += n;
        }
    }

    fn render_block(&mut self) {
        for bus in &mut self.buses {
            bus.samples = [0.0; BLOCK_SAMPLES];
        }
        let start = self.frame;
        let mut from = 0usize;
        while from < BLOCK_FRAMES {
            let now = start + from as u64;
            // Waiting music commands that come due in the rest of this block get their frame;
            // then the commands due now are applied, which may leave more waiting.
            self.schedule_cues(now, BLOCK_FRAMES - from);
            while let Some(p) = self.pending.first()
                && p.at <= now
            {
                let command = self.pending.remove(0).command;
                self.apply(command);
            }
            self.schedule_cues(now, BLOCK_FRAMES - from);
            let to = match self.pending.first() {
                Some(p) if p.at < start + BLOCK_FRAMES as u64 => (p.at - start) as usize,
                _ => BLOCK_FRAMES,
            };
            self.piece(from, to);
            from = to;
        }
        self.frame = start + BLOCK_FRAMES as u64;
        for (i, music) in self.music.iter().enumerate() {
            self.meter.store(i, music.taken());
        }
    }

    /// Renders frames `from..to` of the current block.
    fn piece(&mut self, from: usize, to: usize) {
        self.advance_snapshot((to - from) as u64);

        for (slot, patch_state) in self.voices.iter_mut().zip(&mut self.patch_states) {
            let Some(voice) = slot else { continue };
            let bus = &mut self.buses[voice.bus as usize];
            let mut ended = false;
            for f in from..to {
                let rate = voice.rate.next() as f64;
                let frame = match &mut voice.oscillator {
                    Oscillator::Patch { patch } => patch_state
                        .next(&self.patches[*patch as usize], rate)
                        .map(|sample| [sample, sample]),
                    other => other.next(&self.pcm, rate),
                };
                let Some(frame) = frame else {
                    ended = true;
                    break;
                };
                let [left, right] = voice.lowpass.process(frame, voice.stereo, self.rate as f64);
                let gain = voice.gain.next();
                if voice.stereo {
                    let (l, r) = (left * gain, right * gain);
                    let [ll, lr, rl, rr] = &mut voice.pan;
                    bus.samples[2 * f] += ll.next() * l + lr.next() * r;
                    bus.samples[2 * f + 1] += rl.next() * l + rr.next() * r;
                } else {
                    let y = left * gain;
                    bus.samples[2 * f] += y * voice.pan[0].next();
                    bus.samples[2 * f + 1] += y * voice.pan[3].next();
                }
                voice.played += 1;
                if voice.stopping && voice.gain.settled() {
                    ended = true;
                    break;
                }
            }
            if ended {
                if !voice.stopping {
                    self.playing -= 1;
                }
                if let Some(buffer) = voice.oscillator.buffer() {
                    self.pcm.end_voice(buffer);
                }
                // As `note_ended`, which can't be called while the voices are borrowed.
                if self.ended.len() < ENDED_STAGED {
                    self.ended.push(voice.id);
                } else {
                    self.ended_lost += 1;
                }
                *slot = None;
            }
        }

        for music in &mut self.music {
            let bus = &mut self.buses[music.bus as usize].samples;
            let rendered = music.render(bus, from, to, self.ramp);
            self.stats.music_underruns += rendered.underruns;
        }
        // A player that stopped or played out in this piece lets its waiting commands go,
        // at the piece's end.
        self.release_cues(self.frame + to as u64);

        let range = 2 * from..2 * to;
        for i in 0..self.layout.order().len() {
            let b = self.layout.order()[i].0 as usize;
            for c in 0..self.buses[b].compressors.len() {
                let key = self.buses[b].compressors[c].key.unwrap_or(b as u16) as usize;
                self.scratch[range.clone()]
                    .copy_from_slice(&self.buses[key].samples[range.clone()]);
                let bus = &mut self.buses[b];
                let compressor = &mut bus.compressors[c];
                for f in from..to {
                    let g = compressor.gain(self.scratch[2 * f], self.scratch[2 * f + 1]);
                    bus.samples[2 * f] *= g;
                    bus.samples[2 * f + 1] *= g;
                }
            }
            let bus = &mut self.buses[b];
            for f in from..to {
                let g = bus.gain.next() * bus.mute.next();
                bus.samples[2 * f] *= g;
                bus.samples[2 * f + 1] *= g;
            }
            // Balance, skipped while it is settled at the centre so that passes exactly.
            let centred = bus
                .matrix
                .iter()
                .zip([1.0, 0.0, 0.0, 1.0])
                .all(|(r, c)| r.settled() && r.value() == c);
            if !centred {
                let [ll, lr, rl, rr] = &mut bus.matrix;
                for f in from..to {
                    let (l, r) = (bus.samples[2 * f], bus.samples[2 * f + 1]);
                    bus.samples[2 * f] = ll.next() * l + lr.next() * r;
                    bus.samples[2 * f + 1] = rl.next() * l + rr.next() * r;
                }
            }
            self.scratch[range.clone()].copy_from_slice(&bus.samples[range.clone()]);
            let parent = bus.parent;
            let sends = bus.sends.clone();
            match parent {
                Some(p) => {
                    let into = &mut self.buses[p as usize].samples;
                    for s in range.clone() {
                        into[s] += self.scratch[s];
                    }
                }
                None => {
                    for f in from..to {
                        let g = self.output.next();
                        self.block[2 * f] = self.scratch[2 * f] * g;
                        self.block[2 * f + 1] = self.scratch[2 * f + 1] * g;
                    }
                }
            }
            for s in sends {
                let send = &mut self.sends[s];
                let into = &mut self.buses[send.to as usize].samples;
                for f in from..to {
                    let g = send.gain.next();
                    into[2 * f] += self.scratch[2 * f] * g;
                    into[2 * f + 1] += self.scratch[2 * f + 1] * g;
                }
            }
        }
    }

    /// Moves the snapshot's values on by `frames`, as straight ramps to where the curve is at
    /// the end of this piece (or the move's end, if sooner).
    fn advance_snapshot(&mut self, frames: u64) {
        let snapshot = &mut self.snapshot;
        if !snapshot.active {
            return;
        }
        let step = frames.min(snapshot.duration - snapshot.elapsed);
        snapshot.elapsed += step;
        let end = snapshot.elapsed == snapshot.duration;
        let eased = if end {
            1.0
        } else {
            snapshot
                .curve
                .apply(snapshot.elapsed as f64 / snapshot.duration as f64) as f32
        };
        for value in snapshot.values.iter().filter(|v| v.live) {
            let v = if end {
                value.to
            } else {
                value.from + (value.to - value.from) * eased
            };
            move_to(
                &mut self.buses,
                &mut self.sends,
                value.target,
                v,
                step as u32,
            );
        }
        if end {
            snapshot.active = false;
        }
    }

    /// Takes a value out of the snapshot move, once a direct command sets it.
    fn take_over(&mut self, target: Target) {
        for value in &mut self.snapshot.values {
            if value.target == target {
                value.live = false;
            }
        }
    }

    fn set(&mut self, target: Target, value: f32) {
        self.take_over(target);
        if !move_to(&mut self.buses, &mut self.sends, target, value, self.ramp) {
            self.stats.invalid += 1;
        }
    }

    fn voice_mut(&mut self, id: VoiceId) -> Option<&mut Voice> {
        self.voices
            .iter_mut()
            .flatten()
            .find(|v| v.id == id && !v.stopping)
    }

    fn apply(&mut self, command: Command) {
        match command {
            Command::Play {
                voice,
                source,
                bus,
                gain,
                pan,
            } => self.play(voice, source, bus, gain, pan),
            Command::Stop { voice } => {
                let ramp = self.ramp;
                let stopped = match self.voice_mut(voice) {
                    Some(v) => {
                        v.stopping = true;
                        v.gain.set(0.0, ramp);
                        true
                    }
                    None => false,
                };
                if stopped {
                    self.playing -= 1;
                }
            }
            Command::VoiceGain { voice, gain } => {
                let ramp = self.ramp;
                if let Some(v) = self.voice_mut(voice) {
                    v.gain.set(gain.as_linear(), ramp);
                }
            }
            Command::VoicePan { voice, pan } => {
                let ramp = self.ramp;
                if let Some(v) = self.voice_mut(voice) {
                    for (ramped, to) in v.pan.iter_mut().zip(voice_pan(v.stereo, pan)) {
                        ramped.set(to, ramp);
                    }
                }
            }
            Command::VoiceRate { voice, rate } => {
                if !(rate.is_finite() && rate > 0.0) {
                    self.stats.invalid += 1;
                    return;
                }
                let ramp = self.ramp;
                if let Some(v) = self.voice_mut(voice) {
                    // On the voice's first frame there is nothing to glide from.
                    v.rate.set(rate, if v.played == 0 { 0 } else { ramp });
                }
            }
            Command::VoiceLowpass { voice, hz } => {
                if !(hz.is_finite() && hz > 0.0) {
                    self.stats.invalid += 1;
                    return;
                }
                let ramp = self.ramp;
                if let Some(v) = self.voice_mut(voice) {
                    v.lowpass.set(hz, ramp, v.played == 0);
                }
            }
            Command::BusGain { bus, gain } => self.set(Target::BusGain(bus), gain.as_linear()),
            Command::BusMute { bus, muted } => {
                let ramp = self.ramp;
                match self.buses.get_mut(bus.0 as usize) {
                    Some(b) => b.mute.set(if muted { 0.0 } else { 1.0 }, ramp),
                    None => self.stats.invalid += 1,
                }
            }
            Command::BusBalance { bus, balance } => self.set(Target::Balance(bus), balance),
            Command::SendGain { send, gain } => self.set(Target::SendGain(send), gain.as_linear()),
            Command::Compressor {
                bus,
                effect,
                param,
                value,
            } => {
                let valid = value.is_finite() && (param != CompressorParam::Ratio || value >= 1.0);
                if !valid {
                    self.stats.invalid += 1;
                    return;
                }
                let target = match param {
                    CompressorParam::Threshold => Target::Threshold(bus, effect),
                    CompressorParam::Ratio => Target::Ratio(bus, effect),
                    CompressorParam::Makeup => Target::Makeup(bus, effect),
                };
                self.set(target, value);
            }
            Command::Snapshot {
                snapshot,
                seconds,
                curve,
            } => self.start_snapshot(snapshot.0 as usize, seconds, curve),
            // `send` applies these on arrival; they are never queued for a frame.
            pcm @ (Command::PcmReserve { .. }
            | Command::PcmWrite { .. }
            | Command::PcmReady { .. }
            | Command::PcmFree { .. }) => self.apply_pcm(pcm),
            stream @ (Command::MusicTrack { .. }
            | Command::MusicWrite { .. }
            | Command::MusicEnd { .. }
            | Command::MusicEntry { .. }) => self.apply_stream(stream),
            Command::Music { when, action } => self.cue_music(when, action),
        }
    }

    fn start_snapshot(&mut self, index: usize, seconds: f32, curve: Ease) {
        let Some(values) = self.layout.snapshots.get(index) else {
            self.stats.invalid += 1;
            return;
        };
        let duration = frames(seconds, self.rate);
        self.snapshot.values.clear();
        self.snapshot.active = false;
        if duration == 0 {
            // No time to move: one ordinary ramp, like a direct change.
            let ramp = self.ramp;
            for &(target, to) in values {
                move_to(&mut self.buses, &mut self.sends, target, to, ramp);
            }
            return;
        }
        for &(target, to) in values {
            if let Some(from) = current(&mut self.buses, &mut self.sends, target) {
                self.snapshot.values.push(MoveValue {
                    target,
                    from,
                    to,
                    live: true,
                });
            }
        }
        self.snapshot.elapsed = 0;
        self.snapshot.duration = duration;
        self.snapshot.curve = curve;
        self.snapshot.active = true;
    }

    fn play(&mut self, id: VoiceId, source: Source, bus: BusId, gain: Gain, pan: f32) {
        let bad_source = match source {
            Source::Pcm { buffer } | Source::PcmLoop { buffer } => {
                self.pcm.channels(buffer).is_none()
            }
            Source::Patch { patch, .. } => patch.0 as usize >= self.patches.len(),
            Source::Sine { .. } | Source::Noise { .. } => false,
        };
        if bus.0 as usize >= self.buses.len() || bad_source {
            self.stats.invalid += 1;
            // It never started: report it, so nothing waits on it.
            self.note_ended(id);
            return;
        }
        if self.playing >= self.cap {
            self.steal();
        }
        let slot = match self.voices.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                // Every slot is busy, half of them fading out: cut the nearest to silence.
                let nearest = self
                    .voices
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| v.as_ref().filter(|v| v.stopping).map(|v| (i, v)))
                    .min_by(|a, b| a.1.gain.value().total_cmp(&b.1.gain.value()))
                    .map(|(i, _)| i);
                match nearest {
                    Some(i) => i,
                    None => {
                        self.note_ended(id);
                        return;
                    }
                }
            }
        };
        // A voice cut to make room gives up its buffer here, since it never reaches its end.
        if let Some(cut) = self.voices[slot].as_ref().map(|v| v.id) {
            self.note_ended(cut);
        }
        if let Some(buffer) = self.voices[slot]
            .as_ref()
            .and_then(|v| v.oscillator.buffer())
        {
            self.pcm.end_voice(buffer);
        }
        let stereo = match source {
            Source::Pcm { buffer } | Source::PcmLoop { buffer } => {
                self.pcm.start_voice(buffer) == Some(2)
            }
            Source::Patch { patch, seed } => {
                self.patch_states[slot].start(&self.patches[patch.0 as usize], seed);
                false
            }
            Source::Sine { .. } | Source::Noise { .. } => false,
        };
        self.voices[slot] = Some(Voice {
            id,
            bus: bus.0,
            oscillator: Oscillator::new(source, self.rate),
            gain: Ramp::new(gain.as_linear()),
            stereo,
            pan: voice_pan(stereo, pan).map(Ramp::new),
            rate: Ramp::new(1.0),
            lowpass: VoiceLowpass::new(),
            played: 0,
            stopping: false,
            started: self.started,
        });
        self.started += 1;
        self.playing += 1;
    }

    /// Ramps out the quietest playing voice, the oldest among equals.
    fn steal(&mut self) {
        let victim = self
            .voices
            .iter_mut()
            .flatten()
            .filter(|v| !v.stopping)
            .min_by(|a, b| {
                a.gain
                    .target()
                    .total_cmp(&b.gain.target())
                    .then(a.started.cmp(&b.started))
            });
        if let Some(v) = victim {
            v.stopping = true;
            v.gain.set(0.0, self.ramp);
            self.playing -= 1;
            self.stats.stolen += 1;
        }
    }
}
