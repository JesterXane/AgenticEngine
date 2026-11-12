//! Flipbook animation (`DECISIONS.md`, 2026-11-09, "Track G, ... M6 animation"; M6 steps 1 and 5a
//! in `docs/design/g-depth-animation.md`).
//!
//! - **State in the simulation:** a [`Player`] lives in the game's entity struct, is stepped by a
//!   system in scaled seconds (usually a [`ScaledClock`](crate::scaled_clock::ScaledClock)'s)
//!   through a [`Playhead`], and is hashed. The clips are shared data the game keeps in a slice;
//!   a player names its clip by [`ClipId`], an index into that slice.
//! - **Clips:** frames with their own durations in seconds (each above 0) and a generic image
//!   payload (`engine-render`'s sprite helper maps it to a sprite: one atlas image a frame), played
//!   [`Mode::Once`] (holding the last frame), [`Mode::Loop`], [`Mode::PingPong`] (there and back,
//!   the end frames shown once a turn), [`Mode::ReverseOnce`] (backward, holding the first frame)
//!   or [`Mode::ReverseLoop`]. A player's speed scale (0 or more) multiplies its time.
//! - **Events:** a frame's events fire when the frame is entered, over the span from the previous
//!   time (excluded) to the new time (included), the first advance after a start including the
//!   start, as [`Playhead::crossed`] does: one long step fires everything it skips, in order, once
//!   a pass. [`ClipEvent::Looped`] fires as a loop wraps, [`ClipEvent::Finished`] as a once clip
//!   reaches its end.
//! - **Transitions:** [`Player::play`] switches to a clip [`Switch::Immediate`]ly, in
//!   [`Switch::Sync`] (at the old clip's position, in normalized time) or [`Switch::AtEnd`] of the
//!   current clip's pass, replacing anything queued; [`Player::queue`] plays a clip after the
//!   current one and those queued before it. From the switch, [`Player::weight`] rises from 0 to 1
//!   over the transition's duration: the destination's weight against the pose it left, which an
//!   interruption restarts from 0. Flipbooks use it discretely: they show the destination from the
//!   switch. Only the destination fires events. One track.
//!
//! Only exactly rounded operations, so every target reproduces its own runs.

use crate::state_hash::{StateHash, StateHasher};
use crate::timeline::Playhead;
use std::collections::VecDeque;

/// A clip: an index into the slice of clips the game keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipId(pub u32);

/// One frame: what it shows, for how many seconds, and the events it fires when entered.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipFrame<F, E> {
    pub image: F,
    pub duration: f64,
    pub events: Vec<E>,
}

/// How a clip plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Once, holding the last frame.
    Once,
    /// Again and again.
    Loop,
    /// Forward, then back, again and again; the first and last frames show once a turn.
    PingPong,
    /// Backward once, holding the first frame.
    ReverseOnce,
    /// Backward, again and again.
    ReverseLoop,
}

impl Mode {
    /// Whether a pass plays once and holds, rather than wrapping.
    fn once(self) -> bool {
        matches!(self, Mode::Once | Mode::ReverseOnce)
    }
}

/// Frames and how they play. A pass is its frames in order (there and back for ping-pong,
/// last to first in reverse).
#[derive(Clone, Debug, PartialEq)]
pub struct Clip<F, E> {
    frames: Vec<ClipFrame<F, E>>,
    mode: Mode,
    /// Each step of a pass: its start time and the frame it shows.
    steps: Vec<(f64, usize)>,
    length: f64,
}

impl<F, E> Clip<F, E> {
    /// A clip of `frames` (at least one, each lasting a finite time above 0) played as `mode`.
    pub fn new(frames: Vec<ClipFrame<F, E>>, mode: Mode) -> Self {
        assert!(!frames.is_empty(), "a clip needs at least one frame");
        for frame in &frames {
            assert!(
                frame.duration > 0.0 && frame.duration.is_finite(),
                "a frame's duration must be above 0 and finite, got {}",
                frame.duration
            );
        }
        let n = frames.len();
        let mut order: Vec<usize> = match mode {
            Mode::ReverseOnce | Mode::ReverseLoop => (0..n).rev().collect(),
            _ => (0..n).collect(),
        };
        if mode == Mode::PingPong && n > 2 {
            order.extend((1..n - 1).rev());
        }
        let mut steps = Vec::with_capacity(order.len());
        let mut time = 0.0;
        for index in order {
            steps.push((time, index));
            time += frames[index].duration;
        }
        Clip {
            frames,
            mode,
            steps,
            length: time,
        }
    }

    pub fn frames(&self) -> &[ClipFrame<F, E>] {
        &self.frames
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// A pass's length in seconds: the frames' durations, there and back for ping-pong.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// The time within a pass at `time` seconds from the clip's start: wrapped for a loop or
    /// ping-pong, and held at the end for a once clip.
    fn local(&self, time: f64) -> f64 {
        match self.mode {
            Mode::Once | Mode::ReverseOnce => time.min(self.length),
            Mode::Loop | Mode::PingPong | Mode::ReverseLoop => {
                let mut local = time - (time / self.length).floor() * self.length;
                if local < 0.0 {
                    local += self.length;
                }
                if local >= self.length { 0.0 } else { local }
            }
        }
    }

    /// The time within the pass running at `time` seconds from the clip's start (held at the
    /// end for a once clip, wrapped for a loop): what a bone clip's tracks are sampled at
    /// (3c-A step 2c, [`crate::bone_clip`]).
    pub fn pass_time(&self, time: f64) -> f64 {
        self.local(time)
    }

    /// The frame shown at `time` seconds from the clip's start.
    pub fn frame_at(&self, time: f64) -> usize {
        if self.mode.once() && time >= self.length {
            return self.steps[self.steps.len() - 1].1;
        }
        let local = self.local(time);
        let next = self.steps.partition_point(|&(start, _)| start <= local);
        self.steps[next.max(1) - 1].1
    }

    /// The start time for a position `share` (0 to 1) of the way through a pass.
    fn start_at(&self, share: f64) -> f64 {
        match self.mode {
            Mode::Once | Mode::ReverseOnce => (share * self.length).clamp(0.0, self.length),
            Mode::Loop | Mode::PingPong | Mode::ReverseLoop => self.local(share * self.length),
        }
    }

    /// When the pass running at `time` ends: a once clip's end (or `time`, once past it); a loop's
    /// next wrap after `time`.
    fn pass_end(&self, time: f64) -> f64 {
        match self.mode {
            Mode::Once | Mode::ReverseOnce => self.length.max(time),
            Mode::Loop | Mode::PingPong | Mode::ReverseLoop => {
                let mut n = (time / self.length).floor() + 1.0;
                if (n - 1.0) * self.length > time {
                    n -= 1.0;
                }
                if n * self.length <= time {
                    n += 1.0;
                }
                n * self.length
            }
        }
    }
}

impl<F, E: Clone> Clip<F, E> {
    /// The events crossed going from `from` (excluded, or included when `first`) to `to`
    /// (included). When `ending` (the clip is left at a pass's end, `to`), the next pass's first
    /// frame doesn't fire.
    fn crossed(
        &self,
        id: ClipId,
        (from, to): (f64, f64),
        first: bool,
        ending: bool,
        out: &mut Vec<Fired<E>>,
    ) {
        let in_span = |t: f64| (t > from || (first && t >= from)) && t <= to;
        let mut fire = |event: ClipEvent<E>| out.push(Fired { clip: id, event });
        let frame_events = |base: f64, fire: &mut dyn FnMut(ClipEvent<E>)| {
            for &(start, index) in &self.steps {
                if in_span(base + start) {
                    for event in &self.frames[index].events {
                        fire(ClipEvent::Frame(event.clone()));
                    }
                }
            }
        };
        match self.mode {
            Mode::Once | Mode::ReverseOnce => {
                frame_events(0.0, &mut fire);
                if in_span(self.length) {
                    fire(ClipEvent::Finished);
                }
            }
            Mode::Loop | Mode::PingPong | Mode::ReverseLoop => {
                // One pass either side of the span's own, in case its ends round across a wrap;
                // the span decides what fires.
                let first_pass = ((from / self.length).floor() as u64).saturating_sub(1);
                let last_pass = (to / self.length).floor() as u64 + 1;
                for pass in first_pass..=last_pass {
                    let base = pass as f64 * self.length;
                    if pass >= 1 && in_span(base) {
                        fire(ClipEvent::Looped);
                    }
                    if ending && base == to {
                        break;
                    }
                    frame_events(base, &mut fire);
                }
            }
        }
    }
}

/// Something a clip fired: a frame's event, a loop wrapping, or a once clip finishing.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipEvent<E> {
    Frame(E),
    Looped,
    Finished,
}

/// An event and the clip that fired it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fired<E> {
    pub clip: ClipId,
    pub event: ClipEvent<E>,
}

/// When a transition switches to its clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Switch {
    /// Now, at the offset.
    Immediate,
    /// Now, at the old clip's position in normalized time (plus the offset).
    Sync,
    /// When the current clip's pass ends (a once clip's end, a loop's next wrap), at the offset.
    AtEnd,
}

/// How [`Player::play`] or [`Player::queue`] moves to a clip: its weight rises over `duration`
/// seconds (0 or more) from the switch, which [`Switch`] places, and it starts `offset` (0 to 1)
/// of the way through its pass (Unity's transition offset).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub duration: f64,
    pub switch: Switch,
    pub offset: f64,
}

impl Transition {
    /// A cut: now, from the start, at full weight.
    pub const CUT: Transition = Transition {
        duration: 0.0,
        switch: Switch::Immediate,
        offset: 0.0,
    };

    fn check(&self) {
        assert!(
            self.duration >= 0.0 && self.duration.is_finite(),
            "a transition's duration must be 0 or more and finite, got {}",
            self.duration
        );
        assert!(
            (0.0..=1.0).contains(&self.offset),
            "a transition's offset must be 0 to 1, got {}",
            self.offset
        );
    }
}

impl StateHash for Transition {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.duration.hash_state(hasher);
        let switch: u8 = match self.switch {
            Switch::Immediate => 0,
            Switch::Sync => 1,
            Switch::AtEnd => 2,
        };
        switch.hash_state(hasher);
        self.offset.hash_state(hasher);
    }
}

/// Plays clips from a slice the game keeps (`clips` in every call that needs them; [`ClipId`]s
/// index it).
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    clip: ClipId,
    /// The clip's time when it started (its offset), in seconds.
    start: f64,
    /// Scaled seconds since it started.
    head: Playhead,
    /// Whether the next advance is the first since it started, so its span includes the start.
    fresh: bool,
    speed: f64,
    /// The running transition's duration, and seconds since its switch.
    blend: (f64, f64),
    /// Clips waiting for the current one's pass to end, in order.
    queue: VecDeque<(ClipId, Transition)>,
}

impl Player {
    /// Playing `clip` from its start, at full weight and speed 1.
    pub fn new(clip: ClipId) -> Self {
        Player {
            clip,
            start: 0.0,
            head: Playhead::once(),
            fresh: true,
            speed: 1.0,
            blend: (0.0, 0.0),
            queue: VecDeque::new(),
        }
    }

    /// The clip playing (the destination once a transition has switched).
    pub fn clip(&self) -> ClipId {
        self.clip
    }

    /// Seconds into the clip since its start, unwrapped (offset included).
    pub fn time(&self) -> f64 {
        self.start + self.head.total()
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// The speed scale (0 or more and finite): 1 as authored, 0 pauses.
    pub fn set_speed(&mut self, speed: f64) {
        assert!(
            speed >= 0.0 && speed.is_finite(),
            "a speed scale must be 0 or more and finite, got {speed}"
        );
        self.speed = speed;
    }

    /// The current clip's weight against the pose it switched from: 0 at the switch, rising to 1
    /// over the transition's duration; 1 with no transition.
    pub fn weight(&self) -> f64 {
        let (duration, elapsed) = self.blend;
        if duration <= 0.0 {
            1.0
        } else {
            (elapsed / duration).min(1.0)
        }
    }

    /// The index of the frame showing.
    pub fn frame<F, E>(&self, clips: &[Clip<F, E>]) -> usize {
        clips[self.clip.0 as usize].frame_at(self.time())
    }

    /// The time within the playing clip's pass ([`Clip::pass_time`]).
    pub fn pass_time<F, E>(&self, clips: &[Clip<F, E>]) -> f64 {
        clips[self.clip.0 as usize].pass_time(self.time())
    }

    /// The image of the frame showing.
    pub fn image<'a, F, E>(&self, clips: &'a [Clip<F, E>]) -> &'a F {
        let clip = &clips[self.clip.0 as usize];
        &clip.frames[clip.frame_at(self.time())].image
    }

    fn switch_to<F, E>(
        &mut self,
        clips: &[Clip<F, E>],
        clip: ClipId,
        transition: Transition,
        share: f64,
    ) {
        self.clip = clip;
        self.start = clips[clip.0 as usize].start_at(share);
        self.head = Playhead::once();
        self.fresh = true;
        self.blend = (transition.duration, 0.0);
    }

    /// Moves to `clip` by `transition` (checked), dropping anything queued. An immediate or synced
    /// switch happens now; an at-end one waits for the current clip's pass to end.
    pub fn play<F, E>(&mut self, clips: &[Clip<F, E>], clip: ClipId, transition: Transition) {
        transition.check();
        self.queue.clear();
        match transition.switch {
            Switch::Immediate => self.switch_to(clips, clip, transition, transition.offset),
            Switch::Sync => {
                let current = &clips[self.clip.0 as usize];
                let share = current.local(self.time()) / current.length;
                self.switch_to(clips, clip, transition, share + transition.offset);
            }
            Switch::AtEnd => self.queue.push_back((clip, transition)),
        }
    }

    /// Plays `clip` after the current clip's pass and anything queued before it, by
    /// `transition` (checked): it always switches at the end of the pass before it, so its switch
    /// is not used, and it starts at its offset.
    pub fn queue(&mut self, clip: ClipId, transition: Transition) {
        transition.check();
        self.queue.push_back((clip, transition));
    }

    /// Plays the current clip on by `amount` scaled seconds, collecting its events; `end` is the
    /// pass end it reaches exactly when it is being left there.
    fn play_on<F, E: Clone>(
        &mut self,
        clips: &[Clip<F, E>],
        amount: f64,
        end: Option<f64>,
        out: &mut Vec<Fired<E>>,
    ) {
        let from = self.time();
        self.head.advance(amount);
        let to = end.unwrap_or_else(|| self.time());
        clips[self.clip.0 as usize].crossed(self.clip, (from, to), self.fresh, end.is_some(), out);
        self.fresh = false;
        self.blend.1 += amount;
    }

    /// Moves on by `dt` scaled seconds (0 or more) times the speed scale, switching to queued clips
    /// as passes end, and returns the events fired, in order.
    pub fn advance<F, E: Clone>(&mut self, clips: &[Clip<F, E>], dt: f64) -> Vec<Fired<E>> {
        assert!(
            dt >= 0.0 && dt.is_finite(),
            "a player can't move backward or by a non-finite step, got {dt}"
        );
        let mut out = Vec::new();
        let mut left = dt * self.speed;
        while let Some(&(next, transition)) = self.queue.front() {
            let from = self.time();
            let end = clips[self.clip.0 as usize].pass_end(from);
            let to_end = end - from;
            if to_end > left {
                break;
            }
            self.play_on(clips, to_end, Some(end), &mut out);
            left -= to_end;
            self.queue.pop_front();
            self.switch_to(clips, next, transition, transition.offset);
        }
        self.play_on(clips, left, None, &mut out);
        out
    }
}

impl StateHash for Player {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.clip.0.hash_state(hasher);
        self.start.hash_state(hasher);
        self.head.hash_state(hasher);
        self.fresh.hash_state(hasher);
        self.speed.hash_state(hasher);
        self.blend.hash_state(hasher);
        (self.queue.len() as u64).hash_state(hasher);
        for (clip, transition) in &self.queue {
            clip.0.hash_state(hasher);
            transition.hash_state(hasher);
        }
    }
}
