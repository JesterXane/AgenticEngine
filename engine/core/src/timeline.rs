//! Keyframe timelines (`DECISIONS.md`, "Timelines and tweens").
//!
//! - [`Track`]: keys of `(time, value, ease)` for any [`Lerp`] type. The earlier key's ease
//!   shapes the segment to the next key. Before the first key and after the last, the end
//!   values hold. Keys at the same time make a jump.
//! - [`EventTrack`]: `(time, event)` keys, for timed events such as Meat Grinder's death beats.
//! - [`Playhead`]: moves through time (one-shot or looping). [`Playhead::crossed`] returns the
//!   events whose time was crossed by the last advance, in time order; [`Playhead::sample`]
//!   samples a value track at the current time.
//!
//! Tracks are plain data the game keeps as fields; times are seconds of whatever clock drives
//! the playhead (usually a [`ScaledClock`](crate::scaled_clock::ScaledClock)'s scaled time).
//! Only exactly rounded operations are used, so every target gets the same values.

use crate::ease::Ease;
use crate::state_hash::{StateHash, StateHasher};

/// Blending between two values; `t` is 0 at `a` and 1 at `b`.
pub trait Lerp {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self;
}

impl Lerp for f64 {
    /// `(1 - t) a + t b`, which gives `a` at 0 and `b` at 1 exactly.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        (1.0 - t) * a + t * b
    }
}

impl Lerp for f32 {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        f64::lerp(&(*a as f64), &(*b as f64), t) as f32
    }
}

impl Lerp for (f64, f64) {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        (f64::lerp(&a.0, &b.0, t), f64::lerp(&a.1, &b.1, t))
    }
}

impl<const N: usize> Lerp for [f64; N] {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        std::array::from_fn(|i| f64::lerp(&a[i], &b[i], t))
    }
}

/// One keyframe. `ease` shapes the segment from this key to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Key<T> {
    pub time: f64,
    pub value: T,
    pub ease: Ease,
}

impl<T: StateHash> StateHash for Key<T> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.time.hash_state(hasher);
        self.value.hash_state(hasher);
        self.ease.hash_state(hasher);
    }
}

fn check_times(times: impl Iterator<Item = f64>) {
    let mut last = f64::NEG_INFINITY;
    for time in times {
        assert!(time.is_finite(), "key times must be finite, got {time}");
        assert!(
            time >= last,
            "key times must not decrease: {time} after {last}"
        );
        last = time;
    }
}

/// A value over time, from keyframes.
#[derive(Clone, Debug, PartialEq)]
pub struct Track<T> {
    keys: Vec<Key<T>>,
}

impl<T: Lerp + Clone> Track<T> {
    /// A track from keys in time order (at least one; finite, non-decreasing times).
    pub fn new(keys: Vec<Key<T>>) -> Self {
        assert!(!keys.is_empty(), "a track needs at least one key");
        check_times(keys.iter().map(|k| k.time));
        Track { keys }
    }

    /// From `from` at `start` to `to` at `start + duration`, shaped by `ease`.
    pub fn tween(from: T, to: T, start: f64, duration: f64, ease: Ease) -> Self {
        Track::new(vec![
            Key {
                time: start,
                value: from,
                ease,
            },
            Key {
                time: start + duration,
                value: to,
                ease: Ease::Linear,
            },
        ])
    }

    /// The value at `time`.
    pub fn sample(&self, time: f64) -> T {
        // The first key after `time`; the segment starts at the key before it.
        let next = self.keys.partition_point(|k| k.time <= time);
        if next == 0 {
            return self.keys[0].value.clone();
        }
        if next == self.keys.len() {
            return self.keys[next - 1].value.clone();
        }
        let (a, b) = (&self.keys[next - 1], &self.keys[next]);
        let u = (time - a.time) / (b.time - a.time);
        T::lerp(&a.value, &b.value, a.ease.apply(u))
    }

    /// The last key's time.
    pub fn duration(&self) -> f64 {
        self.keys[self.keys.len() - 1].time
    }
}

impl<T: StateHash> StateHash for Track<T> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.keys.hash_state(hasher);
    }
}

/// Timed events in time order. Events at the same time keep their given order.
#[derive(Clone, Debug, PartialEq)]
pub struct EventTrack<E> {
    events: Vec<(f64, E)>,
}

impl<E> EventTrack<E> {
    /// Events in time order (finite, non-decreasing times).
    pub fn new(events: Vec<(f64, E)>) -> Self {
        check_times(events.iter().map(|(t, _)| *t));
        EventTrack { events }
    }
}

impl<E: StateHash> StateHash for EventTrack<E> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.events.len() as u64).hash_state(hasher);
        for (time, event) in &self.events {
            time.hash_state(hasher);
            event.hash_state(hasher);
        }
    }
}

/// A position in a timeline.
///
/// Each [`Playhead::advance`] covers the span from the previous time (excluded) to the new
/// time (included), as Meat Grinder's `passed(t)` does; the first advance also includes time
/// 0, so events at 0 fire. A looping playhead of length `L` wraps its local time into
/// `[0, L)`, and an event at `e` (with `e < L`) fires at `e`, `e + L`, `e + 2L` and so on.
#[derive(Clone, Debug, PartialEq)]
pub struct Playhead {
    /// Unwrapped time.
    total: f64,
    /// Unwrapped time before the last advance.
    previous: f64,
    /// Whether the last advance was the first, so its span includes its start.
    first: bool,
    loop_length: Option<f64>,
    started: bool,
}

impl Playhead {
    /// A playhead that runs once, from 0.
    pub fn once() -> Self {
        Playhead {
            total: 0.0,
            previous: 0.0,
            first: false,
            loop_length: None,
            started: false,
        }
    }

    /// A playhead that wraps every `length` seconds (positive and finite).
    pub fn looping(length: f64) -> Self {
        assert!(
            length > 0.0 && length.is_finite(),
            "a loop's length must be positive and finite, got {length}"
        );
        Playhead {
            loop_length: Some(length),
            ..Playhead::once()
        }
    }

    /// Moves on by `dt` seconds (0 or more).
    pub fn advance(&mut self, dt: f64) {
        assert!(dt >= 0.0, "a playhead can't move backward, got {dt}");
        self.first = !self.started;
        self.started = true;
        self.previous = self.total;
        self.total += dt;
    }

    /// The local time: wrapped into the loop for a looping playhead.
    pub fn time(&self) -> f64 {
        match self.loop_length {
            None => self.total,
            Some(length) => {
                let local = self.total - (self.total / length).floor() * length;
                if local >= length { 0.0 } else { local }
            }
        }
    }

    /// The unwrapped time since the start.
    pub fn total(&self) -> f64 {
        self.total
    }

    /// The events crossed by the last advance, in time order.
    pub fn crossed<'a, E>(&self, track: &'a EventTrack<E>) -> Vec<&'a E> {
        let mut out = Vec::new();
        if !self.started {
            return out;
        }
        let (from, to) = (self.previous, self.total);
        let in_span = |t: f64| (t > from || (self.first && t >= from)) && t <= to;
        match self.loop_length {
            None => out.extend(
                track
                    .events
                    .iter()
                    .filter(|(t, _)| in_span(*t))
                    .map(|(_, e)| e),
            ),
            Some(length) => {
                let first_pass = (from / length).floor() as u64;
                let last_pass = (to / length).floor() as u64;
                for pass in first_pass..=last_pass {
                    let base = pass as f64 * length;
                    for (time, event) in &track.events {
                        if *time < length && in_span(base + time) {
                            out.push(event);
                        }
                    }
                }
            }
        }
        out
    }

    /// `track`'s value at the local time.
    pub fn sample<T: Lerp + Clone>(&self, track: &Track<T>) -> T {
        track.sample(self.time())
    }
}

impl StateHash for Playhead {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.total.hash_state(hasher);
        self.previous.hash_state(hasher);
        self.first.hash_state(hasher);
        self.started.hash_state(hasher);
        self.loop_length.is_some().hash_state(hasher);
        self.loop_length.unwrap_or(0.0).hash_state(hasher);
    }
}
