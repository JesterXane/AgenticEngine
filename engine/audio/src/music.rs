//! Music: players that stream from a ring the game thread fills ahead (`DECISIONS.md`,
//! 2026-11-09, "Track G wave 2, M3 audio parts C and E, plus the music-loop slice of B":
//! M3C-Q6 (b), "music is decoded ahead into a ring per stream (2 s by default, a game
//! setting)", and M3B-Q1 to Q4).
//!
//! The game declares its music players in [`AudioConfig::music`](crate::AudioConfig::music).
//! Each has a ring of i16 frames reserved when the graph is built; a frame holds a left and
//! right sample for each of the player's stems, so the stems of a piece share one playhead
//! and cannot drift. The game thread decodes ahead and sends frames with
//! [`Sender::music_write`](crate::Sender::music_write) (a [`MusicFeeder`] does this from a
//! [`MusicSource`]); the graph plays them out. Nothing here allocates once the graph is built.
//!
//! **An underrun** (the ring runs dry while the player plays, because the game thread
//! stalled) plays silence, is counted in `Stats::music_underruns`, and recovers when frames
//! arrive. It makes no click: the player fades out over the last ramp's worth of frames in
//! the ring, and fades back in. The playhead only moves when a frame is played, so the beat
//! grid stays on the music. A stream that was told it ended ([`Command::MusicEnd`]) plays to
//! its last frame at full level and stops, with no underrun.
//!
//! The stream commands (`MusicTrack`, `MusicWrite`, `MusicEnd`) are applied when the graph
//! receives them, in the order sent, like the PCM commands; the transport commands
//! (`Command::Music`) take a sample-frame time like any other.
//!
//! [`Command::MusicEnd`]: crate::Command::MusicEnd

use crate::command::Command;
use crate::gain::Gain;
use crate::sender::Sender;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A music player, by its index in [`AudioConfig::music`](crate::AudioConfig::music).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MusicId(pub u16);

/// The most stems a player can hold (Godot's `AudioStreamSynchronized` cap, which the design
/// cites).
pub const MOST_STEMS: u32 = 32;

/// One music player, as the game declares it.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicDesc {
    pub name: String,
    /// The bus it plays into.
    pub bus: String,
    /// Stereo stems that share its playhead: 1 to 32.
    pub stems: u32,
    /// How much decoded music its ring holds (2 s by default, M3C-Q6 (b)).
    pub ring_seconds: f32,
}

impl MusicDesc {
    /// A player of one stereo stem with a two-second ring.
    pub fn new(name: &str, bus: &str) -> MusicDesc {
        MusicDesc {
            name: name.to_string(),
            bus: bus.to_string(),
            stems: 1,
            ring_seconds: 2.0,
        }
    }

    pub fn stems(mut self, stems: u32) -> MusicDesc {
        self.stems = stems;
        self
    }

    pub fn ring_seconds(mut self, seconds: f32) -> MusicDesc {
        self.ring_seconds = seconds;
        self
    }

    /// The ring's length in frames at a sample rate.
    pub(crate) fn ring_frames(&self, sample_rate: u32) -> u64 {
        libm::round(self.ring_seconds as f64 * sample_rate as f64) as u64
    }
}

/// What the graph needs to know of the piece a player is about to be fed: its loop and its
/// beat grid. Every position is in frames at the device's rate, counted from the first frame
/// fed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicTrack {
    /// Where the loop starts (M3B-Q2 (b)).
    pub start: u32,
    /// Where the loop ends, or where an unlooped piece ends; 0 if that isn't known.
    pub end: u32,
    /// Whether the playhead goes back to `start` on reaching `end`. The feeder writes the
    /// frames in that order; this keeps the graph's count of the position in step.
    pub looped: bool,
    /// Beats per minute, or 0 for no beat grid (M3B-Q3 (a)).
    pub bpm: f32,
    pub beats_per_bar: u8,
    /// The position of the first beat of the first bar.
    pub first_beat: u32,
}

impl MusicTrack {
    /// A piece that plays once, with no beat grid.
    pub fn unlooped() -> MusicTrack {
        MusicTrack {
            start: 0,
            end: 0,
            looped: false,
            bpm: 0.0,
            beats_per_bar: 4,
            first_beat: 0,
        }
    }

    /// A piece that loops from `end` back to `start`.
    pub fn looped(start: u32, end: u32) -> MusicTrack {
        MusicTrack {
            start,
            end,
            looped: true,
            ..MusicTrack::unlooped()
        }
    }

    /// Sets where an unlooped piece ends.
    pub fn length(mut self, end: u32) -> MusicTrack {
        self.end = end;
        self
    }

    /// Sets the beat grid.
    pub fn grid(mut self, bpm: f32, beats_per_bar: u8, first_beat: u32) -> MusicTrack {
        self.bpm = bpm;
        self.beats_per_bar = beats_per_bar;
        self.first_beat = first_beat;
        self
    }

    /// Whether the graph can use it: a loop must end after it starts, and the tempo must be
    /// finite and not negative.
    pub(crate) fn valid(&self) -> bool {
        (!self.looped || self.end > self.start)
            && self.bpm.is_finite()
            && self.bpm >= 0.0
            && self.beats_per_bar > 0
    }
}

/// The shape of a fade (M3B-Q4 (a): equal-power by default, linear as an option).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FadeCurve {
    /// The gain's square moves as `from^2 cos^2 + to^2 sin^2` of a quarter turn, so a fade
    /// out and a fade in of unrelated material together hold their power level.
    #[default]
    EqualPower,
    /// The gain moves in a straight line.
    Linear,
}

/// The most commands that can wait on one player's beat, bar or end (my detail).
pub const MOST_CUES: usize = 16;

/// When a transport command takes effect (M3B-Q1 (c) and Q3 (a): transitions quantized to
/// the next beat, bar or end of a player, on that player's beat grid).
///
/// A quantized command is looked at on its own time; from then it waits for the named
/// player's playhead, so it lands on the exact frame of the beat even if an underrun has
/// moved the music. "Next" means after the playhead: a command that arrives on a beat waits
/// for the one after. In a looped track the loop's end counts on into its start. With
/// nothing to wait for (the player is stopped, or has no beat grid) the command applies at
/// once; and commands still waiting when the player stops, plays out or changes track apply
/// then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicWhen {
    /// At the command's own time, like any command.
    Now,
    /// On the player's next beat.
    Beat(MusicId),
    /// On the first beat of the player's next bar.
    Bar(MusicId),
    /// At the end of the player's track: a looped track's loop end (each time round), or
    /// where an unlooped one ends.
    End(MusicId),
}

/// What a transport command does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicAction {
    /// Starts a player playing what its ring holds, at full level.
    Play { player: MusicId },
    /// Fades a player out over `seconds` (at least the ramp time), stops it and empties its
    /// ring.
    Stop {
        player: MusicId,
        seconds: f32,
        curve: FadeCurve,
    },
    /// Fades a player's gain to `gain` over `seconds` (at least the ramp time; at once while
    /// it is stopped). Two players faded opposite ways are a crossfade.
    Gain {
        player: MusicId,
        gain: Gain,
        seconds: f32,
        curve: FadeCurve,
    },
    /// Fades one stem of a player. The stem keeps playing silently at a gain of 0, so it
    /// comes back in at the playhead.
    StemGain {
        player: MusicId,
        stem: u8,
        gain: Gain,
        seconds: f32,
        curve: FadeCurve,
    },
}

impl MusicAction {
    /// The player it acts on.
    pub fn player(&self) -> MusicId {
        match *self {
            MusicAction::Play { player }
            | MusicAction::Stop { player, .. }
            | MusicAction::Gain { player, .. }
            | MusicAction::StemGain { player, .. } => player,
        }
    }
}

/// A gain that moves to a target along a [`FadeCurve`] over a number of frames, then holds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fader {
    from: f32,
    to: f32,
    value: f32,
    elapsed: u64,
    frames: u64,
    curve: FadeCurve,
}

impl Fader {
    pub(crate) fn new(value: f32) -> Fader {
        Fader {
            from: value,
            to: value,
            value,
            elapsed: 0,
            frames: 0,
            curve: FadeCurve::Linear,
        }
    }

    /// Fades from the current value to `to` over `frames` frames (0: at once).
    pub(crate) fn set(&mut self, to: f32, frames: u64, curve: FadeCurve) {
        self.from = self.value;
        self.to = to;
        self.elapsed = 0;
        self.frames = frames;
        self.curve = curve;
        if frames == 0 {
            self.value = to;
        }
    }

    /// Advances one frame and returns the gain for it; the target itself on the last frame.
    pub(crate) fn next(&mut self) -> f32 {
        if self.elapsed < self.frames {
            self.elapsed += 1;
            self.value = if self.elapsed == self.frames {
                self.to
            } else {
                let t = self.elapsed as f64 / self.frames as f64;
                let (from, to) = (self.from as f64, self.to as f64);
                match self.curve {
                    FadeCurve::Linear => (from + (to - from) * t) as f32,
                    FadeCurve::EqualPower => {
                        let angle = t * std::f64::consts::FRAC_PI_2;
                        let (cos, sin) = (libm::cos(angle), libm::sin(angle));
                        libm::sqrt(from * from * cos * cos + to * to * sin * sin) as f32
                    }
                }
            };
        }
        self.value
    }

    pub(crate) fn settled(&self) -> bool {
        self.elapsed >= self.frames
    }
}

/// What a player did while rendering that the graph counts.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rendered {
    pub(crate) underruns: u64,
}

/// One music player in the graph.
pub(crate) struct MusicPlayer {
    pub(crate) bus: u16,
    /// Samples in a frame: two for each stem.
    frame_samples: usize,
    ring: Box<[i16]>,
    /// The index of the oldest sample, and how many samples are held.
    read: usize,
    held: usize,
    playing: bool,
    /// A stop's fade is running.
    stopping: bool,
    /// The stream was told it ended: play it out and stop.
    ended: bool,
    /// In an underrun.
    starved: bool,
    /// The fade around an underrun, from 0 to the ramp's frames.
    fade: u32,
    /// A stop's fade out, 1 while playing.
    transport: Fader,
    /// Frames that have left the ring, played or thrown away.
    taken: u64,
    /// The playhead in the track.
    position: u64,
    track: MusicTrack,
    /// The player's own gain, and each stem's.
    gain: Fader,
    stem_gains: Vec<Fader>,
    /// Frames played of this track, loops and all.
    played: u64,
    /// The track's beat in frames (0: no grid).
    beat_frames: f64,
    sample_rate: u32,
    /// Commands waiting for this player's beat, bar or end.
    cues: Vec<Cue>,
    /// The player stopped or changed track: its waiting commands should go now.
    release: bool,
}

/// A command waiting for a player to have played `at` frames of its track.
#[derive(Clone, Copy, Debug)]
struct Cue {
    at: u64,
    action: MusicAction,
}

/// What became of a quantized command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cued {
    /// It waits on the player.
    Waiting,
    /// There is nothing to wait for (the player is stopped, or has no grid): apply it now.
    Now,
    /// Too many commands wait on the player already.
    Full,
}

impl MusicPlayer {
    pub(crate) fn new(bus: u16, stems: usize, ring_frames: usize, sample_rate: u32) -> MusicPlayer {
        let frame_samples = 2 * stems;
        MusicPlayer {
            bus,
            frame_samples,
            ring: vec![0i16; ring_frames * frame_samples].into_boxed_slice(),
            read: 0,
            held: 0,
            playing: false,
            stopping: false,
            ended: false,
            starved: false,
            fade: 0,
            transport: Fader::new(1.0),
            taken: 0,
            position: 0,
            track: MusicTrack::unlooped(),
            gain: Fader::new(1.0),
            stem_gains: vec![Fader::new(1.0); stems],
            played: 0,
            beat_frames: 0.0,
            sample_rate,
            cues: Vec::with_capacity(MOST_CUES),
            release: false,
        }
    }

    /// Fades the player's gain; at once if it isn't playing.
    pub(crate) fn set_gain(&mut self, gain: f32, frames: u64, curve: FadeCurve) {
        let frames = if self.playing { frames } else { 0 };
        self.gain.set(gain, frames, curve);
    }

    /// Fades one stem's gain; at once if the player isn't playing. False if it has no such
    /// stem.
    pub(crate) fn set_stem_gain(
        &mut self,
        stem: usize,
        gain: f32,
        frames: u64,
        curve: FadeCurve,
    ) -> bool {
        let frames = if self.playing { frames } else { 0 };
        match self.stem_gains.get_mut(stem) {
            Some(fader) => {
                fader.set(gain, frames, curve);
                true
            }
            None => false,
        }
    }

    /// How many frames this player has to play before `when` comes, or `None` if there is
    /// nothing to wait for. `u64::MAX` waits for the stream's end, whenever that is.
    fn frames_until(&self, when: MusicWhen) -> Option<u64> {
        if !self.playing {
            return None;
        }
        frames_until(&self.track, self.beat_frames, self.position, when)
    }

    /// Makes a command wait for this player's next beat, bar or end.
    pub(crate) fn cue(&mut self, when: MusicWhen, action: MusicAction) -> Cued {
        let Some(frames) = self.frames_until(when) else {
            return Cued::Now;
        };
        if self.cues.len() >= MOST_CUES {
            return Cued::Full;
        }
        self.cues.push(Cue {
            at: self.played.saturating_add(frames),
            action,
        });
        Cued::Waiting
    }

    /// Takes one waiting command that comes due within the next `within` frames this player
    /// will play, with how many frames from now. A player that is stopped, or whose ring
    /// doesn't hold the frames up to that point, keeps its commands.
    pub(crate) fn take_due(&mut self, within: u64) -> Option<(u64, MusicAction)> {
        if !self.playing {
            return None;
        }
        let buffered = (self.held / self.frame_samples) as u64;
        let played = self.played;
        let index = self.cues.iter().position(|cue| {
            let frames = cue.at.saturating_sub(played);
            frames < within && frames <= buffered
        })?;
        let cue = self.cues.remove(index);
        Some((cue.at.saturating_sub(played), cue.action))
    }

    /// Takes one waiting command of a player that stopped or changed track.
    pub(crate) fn take_released(&mut self) -> Option<MusicAction> {
        if !self.release {
            return None;
        }
        if self.cues.is_empty() {
            self.release = false;
            return None;
        }
        Some(self.cues.remove(0).action)
    }

    pub(crate) fn playing(&self) -> bool {
        self.playing
    }

    pub(crate) fn buffered(&self) -> usize {
        self.held / self.frame_samples
    }

    pub(crate) fn taken(&self) -> u64 {
        self.taken
    }

    pub(crate) fn position(&self) -> u64 {
        self.position
    }

    /// Throws away what the ring holds, counting its whole frames as taken.
    fn flush(&mut self) {
        self.taken += (self.held / self.frame_samples) as u64;
        self.read = 0;
        self.held = 0;
    }

    /// Starts a new piece: stops, empties the ring and rewinds the playhead. False if the
    /// track isn't valid.
    pub(crate) fn set_track(&mut self, track: MusicTrack) -> bool {
        if !track.valid() {
            return false;
        }
        self.flush();
        self.playing = false;
        self.stopping = false;
        self.ended = false;
        self.starved = false;
        self.position = 0;
        self.played = 0;
        self.beat_frames = beat_frames(&track, self.sample_rate);
        self.track = track;
        self.release = true;
        true
    }

    pub(crate) fn end(&mut self) {
        self.ended = true;
    }

    /// Moves the playhead of a stopped, empty player to `position` in its track, so the
    /// stream it is fed starts there. False if it is playing, holds frames, or `position` is
    /// past a known end (or at it).
    pub(crate) fn set_entry(&mut self, position: u32) -> bool {
        let end = self.track.end;
        if self.playing || self.held > 0 || (end > 0 && position >= end) {
            return false;
        }
        self.position = position as u64;
        true
    }

    /// The free run of the ring after the newest sample, at most `most` samples long. Writing
    /// to it and calling `commit` adds the samples.
    fn free_run(&mut self, most: usize) -> &mut [i16] {
        let capacity = self.ring.len();
        if capacity == 0 {
            return &mut [];
        }
        let at = (self.read + self.held) % capacity;
        let room = (capacity - self.held).min(capacity - at).min(most);
        &mut self.ring[at..at + room]
    }

    /// Adds samples to the ring and returns how many fitted.
    pub(crate) fn write(&mut self, samples: &[i16]) -> usize {
        let mut done = 0;
        while done < samples.len() {
            let run = self.free_run(samples.len() - done);
            let n = run.len();
            if n == 0 {
                break;
            }
            run.copy_from_slice(&samples[done..done + n]);
            self.held += n;
            done += n;
        }
        done
    }

    /// As [`MusicPlayer::write`], from little-endian bytes (a queue record's payload).
    pub(crate) fn write_le(&mut self, bytes: &[u8]) -> usize {
        let pairs = bytes.as_chunks::<2>().0;
        let mut done = 0;
        while done < pairs.len() {
            let run = self.free_run(pairs.len() - done);
            let n = run.len();
            if n == 0 {
                break;
            }
            for (sample, pair) in run.iter_mut().zip(&pairs[done..done + n]) {
                *sample = i16::from_le_bytes(*pair);
            }
            self.held += n;
            done += n;
        }
        done
    }

    pub(crate) fn play(&mut self, ramp: u32) {
        if self.playing && !self.stopping {
            return;
        }
        self.playing = true;
        self.stopping = false;
        self.starved = false;
        self.fade = ramp;
        self.transport = Fader::new(1.0);
    }

    pub(crate) fn stop(&mut self, frames: u64, curve: FadeCurve) {
        if self.playing && !self.stopping {
            self.stopping = true;
            self.transport.set(0.0, frames, curve);
        }
    }

    fn halt(&mut self) {
        self.playing = false;
        self.stopping = false;
        self.release = true;
        self.flush();
    }

    /// Plays frames `from..to` of the block into `bus` (interleaved stereo). `ramp` is the
    /// graph's ramp in frames.
    pub(crate) fn render(
        &mut self,
        bus: &mut [f32],
        from: usize,
        to: usize,
        ramp: u32,
    ) -> Rendered {
        let mut rendered = Rendered::default();
        if !self.playing {
            return rendered;
        }
        let capacity = self.ring.len();
        for f in from..to {
            let frames = self.held / self.frame_samples;
            if frames == 0 {
                // Nothing left to play out or to fade: an ended or stopping player is done.
                if self.ended || self.stopping {
                    self.halt();
                } else if !self.starved {
                    self.starved = true;
                    self.fade = 0;
                    rendered.underruns += 1;
                }
                break;
            }
            self.starved = false;
            // Fade out over the last ramp's worth of frames unless the stream is ending, and
            // back in once there are more.
            let low = !self.ended && frames <= ramp as usize;
            if low {
                self.fade = self.fade.saturating_sub(1);
            } else if self.fade < ramp {
                self.fade += 1;
            }
            let (mut left, mut right) = (0.0f32, 0.0f32);
            for (stem, stem_gain) in self.stem_gains.iter_mut().enumerate() {
                let at = (self.read + 2 * stem) % capacity;
                let gain = stem_gain.next();
                left += self.ring[at] as f32 / 32_768.0 * gain;
                right += self.ring[(at + 1) % capacity] as f32 / 32_768.0 * gain;
            }
            self.read = (self.read + self.frame_samples) % capacity;
            self.held -= self.frame_samples;
            self.taken += 1;
            self.played += 1;
            self.position += 1;
            if self.track.looped && self.position == self.track.end as u64 {
                self.position = self.track.start as u64;
            }
            let mut gain = self.transport.next() * self.gain.next();
            if ramp > 0 {
                gain *= self.fade as f32 / ramp as f32;
            }
            bus[2 * f] += left * gain;
            bus[2 * f + 1] += right * gain;
            if self.stopping && self.transport.settled() {
                self.halt();
                break;
            }
        }
        rendered
    }
}

/// A track's beat in frames at `sample_rate` (0: no grid).
pub(crate) fn beat_frames(track: &MusicTrack, sample_rate: u32) -> f64 {
    if track.bpm > 0.0 {
        60.0 * sample_rate as f64 / track.bpm as f64
    } else {
        0.0
    }
}

/// Grid point `n` of a grid with `unit` frames between points.
fn grid_point(track: &MusicTrack, unit: f64, n: u64) -> u64 {
    track.first_beat as u64 + libm::round(n as f64 * unit) as u64
}

/// The first grid point after `position` (`or_at`: at or after it).
fn next_point(track: &MusicTrack, unit: f64, position: u64, or_at: bool) -> u64 {
    let first = track.first_beat as u64;
    let mut n = if position > first {
        libm::floor((position - first) as f64 / unit) as u64
    } else {
        0
    };
    // The estimate can be one out either way, from rounding.
    let before = |point: u64| point < position || (!or_at && point == position);
    while n > 0 && !before(grid_point(track, unit, n - 1)) {
        n -= 1;
    }
    while before(grid_point(track, unit, n)) {
        n += 1;
    }
    grid_point(track, unit, n)
}

/// How many frames a playing player at `position` in `track` plays before `when` comes, or
/// `None` if there is nothing to wait for; `u64::MAX` waits for an unknown end. The graph
/// quantizes with this, and 3d's sections predict where a transition lands with the same
/// arithmetic.
pub(crate) fn frames_until(
    track: &MusicTrack,
    beat_frames: f64,
    position: u64,
    when: MusicWhen,
) -> Option<u64> {
    let end = track.end as u64;
    let unit = match when {
        MusicWhen::Now => return None,
        MusicWhen::End(_) => {
            return match end {
                0 => Some(u64::MAX),
                _ if position < end => Some(end - position),
                _ => None,
            };
        }
        MusicWhen::Beat(_) => beat_frames,
        MusicWhen::Bar(_) => beat_frames * track.beats_per_bar as f64,
    };
    // A grid finer than a frame is no grid.
    if unit.is_nan() || unit < 1.0 {
        return None;
    }
    let point = next_point(track, unit, position, false);
    if track.looped && position < end && point >= end {
        // The loop's end comes first: count on from its start.
        let start = track.start as u64;
        let after = next_point(track, unit, start, true);
        let extra = if after < end { after - start } else { 0 };
        return Some(end - position + extra);
    }
    Some(point - position)
}
/// How many frames have left each player's ring, readable from the game thread while the
/// graph runs on another (it is updated at the end of every block). A feeder needs it to
/// know how much room the ring has. On the web, where the graph is in another memory, the
/// worklet has to post the same numbers back instead.
#[derive(Clone, Debug)]
pub struct MusicMeter {
    taken: Arc<[AtomicU64]>,
}

impl MusicMeter {
    pub(crate) fn new(players: usize) -> MusicMeter {
        MusicMeter {
            taken: (0..players).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    pub(crate) fn store(&self, player: usize, taken: u64) {
        if let Some(slot) = self.taken.get(player) {
            slot.store(taken, Ordering::Relaxed);
        }
    }

    /// Frames that have left a player's ring since the graph was built, played or thrown
    /// away; 0 for a player that doesn't exist.
    pub fn taken(&self, player: MusicId) -> u64 {
        self.taken
            .get(player.0 as usize)
            .map_or(0, |slot| slot.load(Ordering::Relaxed))
    }
}

/// Decoded music, as a feeder reads it: interleaved i16 frames at the device's rate, each a
/// left and right sample for every stem.
pub trait MusicSource {
    /// Fills `out` (a whole number of frames) from the current position and returns the
    /// frames read. Fewer than asked means the source has ended.
    fn read(&mut self, out: &mut [i16]) -> usize;

    /// Moves to a frame.
    fn seek(&mut self, frame: u64);
}

/// The game thread's side of a music stream: it reads a [`MusicSource`] ahead and queues the
/// frames for a player, keeping the ring as full as it can within a budget of frames a call
/// (so decoding can be sliced across the game's frames, as M16's loading is).
///
/// **Loops** (M3B-Q2 (b)) are made here: on reaching the track's `end` the feeder seeks the
/// source back to `start`, so every pass is exactly `end - start` frames and the seam is
/// sample-exact. With a crossfade set, the frames after `end` (the old pass's tail) are mixed
/// under the first frames of the new pass: the tail fades out as the new pass fades in. A
/// source that ends before the loop's end just ends.
pub struct MusicFeeder {
    player: MusicId,
    frame_samples: usize,
    ring_frames: u64,
    /// Samples queued for the ring since the graph was built.
    written: u64,
    /// Samples read from the source that the queue had no room for yet.
    pending: Vec<i16>,
    pending_at: usize,
    source_done: bool,
    end_sent: bool,
    track: MusicTrack,
    /// The track position of the next frame to read.
    position: u64,
    crossfade: u32,
    curve: FadeCurve,
    /// The old pass's frames past the loop's end, and how many of them have been mixed in.
    tail: Vec<i16>,
    tail_at: usize,
    /// A `MusicEntry` the queue had no room for: sent before any frame.
    entry_pending: Option<u32>,
}

impl MusicFeeder {
    /// A feeder for a player of `stems` stems whose ring holds `ring_frames` frames
    /// ([`Layout::music_ring_frames`](crate::Layout::music_ring_frames)).
    pub fn new(player: MusicId, stems: u32, ring_frames: u64) -> MusicFeeder {
        MusicFeeder {
            player,
            frame_samples: 2 * stems.max(1) as usize,
            ring_frames,
            written: 0,
            pending: Vec::new(),
            pending_at: 0,
            source_done: false,
            end_sent: false,
            track: MusicTrack::unlooped(),
            position: 0,
            crossfade: 0,
            curve: FadeCurve::EqualPower,
            tail: Vec::new(),
            tail_at: 0,
            entry_pending: None,
        }
    }

    /// Sets the crossfade at a loop's seam: `frames` frames (0 for none), along `curve`. It
    /// applies from the next seam.
    pub fn crossfade(&mut self, frames: u32, curve: FadeCurve) {
        self.crossfade = frames;
        self.curve = curve;
    }

    /// Starts a new piece on the player: the graph empties the ring and takes the track's
    /// loop and beat grid. The source should be at the piece's first frame. False if the
    /// queue was full (try again).
    pub fn start(&mut self, sender: &mut Sender, track: MusicTrack) -> bool {
        self.start_at(sender, track, 0)
    }

    /// Starts a new piece part-way through: the stream's first frame is track position
    /// `entry`, and the loop, beat grid and end stay where `track` puts them (3d's sections,
    /// `docs/design/3d-audio-rest.md` step 1). The source should be at frame `entry`. False
    /// if the queue was full (try again).
    pub fn start_at(&mut self, sender: &mut Sender, track: MusicTrack, entry: u32) -> bool {
        let sent = sender.send(
            Command::MusicTrack {
                player: self.player,
                track,
            },
            None,
        );
        if sent {
            self.pending.clear();
            self.pending_at = 0;
            self.source_done = false;
            self.end_sent = false;
            self.track = track;
            self.position = entry as u64;
            self.tail.clear();
            self.tail_at = 0;
            self.entry_pending = (entry > 0).then_some(entry);
            self.send_entry(sender);
        }
        sent
    }

    /// Sends a waiting `MusicEntry`; false if it still waits.
    fn send_entry(&mut self, sender: &mut Sender) -> bool {
        let Some(position) = self.entry_pending else {
            return true;
        };
        let player = self.player;
        if sender.send(Command::MusicEntry { player, position }, None) {
            self.entry_pending = None;
            true
        } else {
            false
        }
    }

    /// Whether the source has ended and everything, with the end itself, has been queued.
    pub fn ended(&self) -> bool {
        self.end_sent
    }

    /// Reads up to `most_frames` frames from the source, as far as the ring has room, and
    /// queues them. `taken` is the player's count from the [`MusicMeter`]. Returns the frames
    /// queued by this call. (A crossfade's tail is read whole at the seam, over the budget.)
    ///
    /// It never fills the queue's last [`Sender::command_room`] records, so the commands sent
    /// after it fit: a fill bigger than that is spread over the next calls, the frames read
    /// and not yet queued waiting in the feeder (`DECISIONS.md`, 2026-11-12, "Track G, M3's
    /// demo: music prefill and rate on filters").
    pub fn pump(
        &mut self,
        source: &mut dyn MusicSource,
        sender: &mut Sender,
        taken: u64,
        most_frames: usize,
    ) -> usize {
        // No frame may reach the ring before the entry it starts at.
        if !self.send_entry(sender) {
            return 0;
        }
        let mut queued = 0;
        let mut read = 0;
        loop {
            if self.pending_at < self.pending.len() {
                let n =
                    sender.music_write_leaving_room(self.player, &self.pending[self.pending_at..]);
                self.pending_at += n;
                self.written += n as u64;
                queued += n;
                if self.pending_at < self.pending.len() {
                    break;
                }
            }
            if self.source_done {
                if !self.end_sent {
                    self.end_sent = sender.send(
                        Command::MusicEnd {
                            player: self.player,
                        },
                        None,
                    );
                }
                break;
            }
            let in_ring = self
                .written
                .div_ceil(self.frame_samples as u64)
                .saturating_sub(taken);
            let room = self.ring_frames.saturating_sub(in_ring);
            let mut want = room.min((most_frames - read) as u64);
            let looped = self.track.looped && self.track.end > self.track.start;
            if looped {
                // Read no further than the loop's end.
                want = want.min((self.track.end as u64).saturating_sub(self.position));
            }
            let want = want as usize;
            if want == 0 {
                break;
            }
            self.pending.clear();
            self.pending.resize(want * self.frame_samples, 0);
            self.pending_at = 0;
            let got = source.read(&mut self.pending).min(want);
            self.pending.truncate(got * self.frame_samples);
            self.source_done = got < want;
            self.mix_tail();
            self.position += got as u64;
            read += got;
            if looped && !self.source_done && self.position >= self.track.end as u64 {
                self.turn(source);
            }
        }
        queued / self.frame_samples
    }

    /// At the loop's end: keeps the tail for the crossfade and goes back to the loop's start.
    fn turn(&mut self, source: &mut dyn MusicSource) {
        self.tail.clear();
        self.tail_at = 0;
        if self.crossfade > 0 {
            // Frames the source doesn't have past the loop's end stay silent.
            self.tail
                .resize(self.crossfade as usize * self.frame_samples, 0);
            source.read(&mut self.tail);
        }
        source.seek(self.track.start as u64);
        self.position = self.track.start as u64;
    }

    /// Mixes the old pass's tail under the frames just read into `pending`.
    fn mix_tail(&mut self) {
        let total = self.tail.len() / self.frame_samples;
        if self.tail_at >= total {
            return;
        }
        let frames = (self.pending.len() / self.frame_samples).min(total - self.tail_at);
        for i in 0..frames {
            let t = (self.tail_at + i) as f64 / total as f64;
            let (fade_in, fade_out) = match self.curve {
                FadeCurve::Linear => (t, 1.0 - t),
                FadeCurve::EqualPower => {
                    let angle = t * std::f64::consts::FRAC_PI_2;
                    (libm::sin(angle), libm::cos(angle))
                }
            };
            for s in 0..self.frame_samples {
                let head = &mut self.pending[i * self.frame_samples + s];
                let tail = self.tail[(self.tail_at + i) * self.frame_samples + s];
                let mixed = *head as f64 * fade_in + tail as f64 * fade_out;
                *head = libm::round(mixed).clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            }
        }
        self.tail_at += frames;
    }
}
