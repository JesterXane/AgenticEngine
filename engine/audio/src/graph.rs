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

use crate::command::{Command, CompressorParam, decode};
use crate::compressor::Compressor;
use crate::config::{AudioConfig, BusId, ConfigError, Layout, Target};
use crate::gain::{Gain, Ramp};
use crate::pan::{balance_matrix, pan_gains};
use crate::queue::Consumer;
use crate::source::{Oscillator, PcmBuffer, PcmId, Source, VoiceId};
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
    /// doesn't exist.
    pub invalid: u64,
    /// Voices stolen by the voice cap.
    pub stolen: u64,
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
    pcm: Vec<PcmBuffer>,
    pending: Vec<Pending>,
    snapshot: Move,
    output: Ramp,
    block: [f32; BLOCK_SAMPLES],
    /// Samples of `block` already handed out.
    used: usize,
    scratch: [f32; BLOCK_SAMPLES],
    stats: Stats,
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
            pcm: Vec::new(),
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
        self.pcm.push(PcmBuffer {
            channels: 1,
            samples,
        });
        PcmId(self.pcm.len() as u32 - 1)
    }

    /// Adds a stereo PCM buffer, interleaved left then right; a trailing odd sample is
    /// dropped. Like [`Graph::add_pcm`], it allocates and is for before the graph starts.
    pub fn add_pcm_stereo(&mut self, mut samples: Vec<f32>) -> PcmId {
        samples.truncate(samples.len() / 2 * 2);
        self.pcm.push(PcmBuffer {
            channels: 2,
            samples,
        });
        PcmId(self.pcm.len() as u32 - 1)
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
    pub fn send(&mut self, command: Command, at: Option<u64>) {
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
        while let Some(bytes) = queue.pop() {
            match decode(&bytes) {
                Ok((command, at)) => self.send(command, at),
                Err(_) => self.stats.invalid += 1,
            }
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
            while let Some(p) = self.pending.first()
                && p.at <= start + from as u64
            {
                let command = self.pending.remove(0).command;
                self.apply(command);
            }
            let to = match self.pending.first() {
                Some(p) if p.at < start + BLOCK_FRAMES as u64 => (p.at - start) as usize,
                _ => BLOCK_FRAMES,
            };
            self.piece(from, to);
            from = to;
        }
        self.frame = start + BLOCK_FRAMES as u64;
    }

    /// Renders frames `from..to` of the current block.
    fn piece(&mut self, from: usize, to: usize) {
        self.advance_snapshot((to - from) as u64);

        for slot in self.voices.iter_mut() {
            let Some(voice) = slot else { continue };
            let bus = &mut self.buses[voice.bus as usize];
            let mut ended = false;
            for f in from..to {
                let rate = voice.rate.next() as f64;
                let Some([left, right]) = voice.oscillator.next(&self.pcm, rate) else {
                    ended = true;
                    break;
                };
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
                *slot = None;
            }
        }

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
        let bad_buffer =
            matches!(source, Source::Pcm { buffer } if buffer.0 as usize >= self.pcm.len());
        if bus.0 as usize >= self.buses.len() || bad_buffer {
            self.stats.invalid += 1;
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
                    None => return,
                }
            }
        };
        let stereo = matches!(
            source,
            Source::Pcm { buffer } if self.pcm[buffer.0 as usize].channels == 2
        );
        self.voices[slot] = Some(Voice {
            id,
            bus: bus.0,
            oscillator: Oscillator::new(source, self.rate),
            gain: Ramp::new(gain.as_linear()),
            stereo,
            pan: voice_pan(stereo, pan).map(Ramp::new),
            rate: Ramp::new(1.0),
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
