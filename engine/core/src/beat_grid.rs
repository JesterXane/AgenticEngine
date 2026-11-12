//! The music's beat grid as the simulation sees it (3d step 3; `DECISIONS.md`, "3d's
//! remaining parts, the design questions", Q4: beats predicted from the grid; checklist
//! trait 30, "audio that reacts to gameplay and gameplay that reacts to audio").
//!
//! The simulation doesn't listen to the audio thread for beats: that timing depends on the
//! device, and a replay must give the same result. Instead it computes them from the
//! piece's tempo and the moment its music was started, in simulation time. The audio thread
//! follows the same grid (the music director starts the music a fixed lead after the step
//! that asked), so sound and gameplay agree unless the audio underruns, which the audio
//! report counts.
//!
//! Beat `n` falls at `start + n · 60 / bpm` seconds, computed afresh for every beat so
//! nothing accumulates; a step `k` of `dt` seconds covers `[k·dt, (k+1)·dt)`, so every beat
//! falls in exactly one step.
//!
//! The grid keeps going across section changes when they land on a beat, a bar or a
//! section's end and the sections start on beats (the music director's usual case); a change
//! that lands "now" or enters a section off its grid shifts the music against it, and the
//! game should then start a new grid at the landing.

/// One beat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// Counted from the grid's first beat, 0.
    pub index: u64,
    /// The bar it is in, from 0.
    pub bar: u64,
    /// Its place in its bar, from 0 (0 is the downbeat).
    pub in_bar: u32,
    /// When it falls, in simulation seconds.
    pub at: f64,
}

/// A beat grid in simulation time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatGrid {
    pub bpm: f64,
    pub beats_per_bar: u32,
    /// When beat 0 falls, in simulation seconds.
    pub start: f64,
}

impl BeatGrid {
    /// A grid of `bpm` beats a minute, `beats_per_bar` to a bar, its first beat at `start`
    /// seconds. `None` unless the tempo and start are finite, the tempo above 0 and the bar
    /// at least a beat.
    pub fn new(bpm: f64, beats_per_bar: u32, start: f64) -> Option<BeatGrid> {
        (bpm.is_finite() && bpm > 0.0 && beats_per_bar > 0 && start.is_finite()).then_some(
            BeatGrid {
                bpm,
                beats_per_bar,
                start,
            },
        )
    }

    /// A beat's length in seconds.
    pub fn period(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Beat `index`.
    pub fn beat(&self, index: u64) -> Beat {
        let per_bar = self.beats_per_bar as u64;
        Beat {
            index,
            bar: index / per_bar,
            in_bar: (index % per_bar) as u32,
            at: self.start + index as f64 * self.period(),
        }
    }

    /// The first beat at or after `t`.
    pub fn first_at_or_after(&self, t: f64) -> u64 {
        if t <= self.start {
            return 0;
        }
        let mut n = libm::floor((t - self.start) / self.period()) as u64;
        // The estimate can be one out either way, from rounding.
        while n > 0 && self.beat(n - 1).at >= t {
            n -= 1;
        }
        while self.beat(n).at < t {
            n += 1;
        }
        n
    }

    /// The beats falling in `[from, to)`, in order.
    pub fn between(&self, from: f64, to: f64) -> impl Iterator<Item = Beat> + '_ {
        let first = self.first_at_or_after(from);
        (first..)
            .map(move |n| self.beat(n))
            .take_while(move |b| b.at < to)
    }

    /// The beats falling in fixed step `step` of `dt` seconds: `[step·dt, (step+1)·dt)`.
    pub fn in_step(&self, step: u64, dt: f64) -> impl Iterator<Item = Beat> + '_ {
        self.between(step as f64 * dt, (step + 1) as f64 * dt)
    }

    /// The beat nearest `t` and how far `t` is from it in seconds (negative: early), for
    /// judging an input against the music. Ties go to the earlier beat.
    pub fn nearest(&self, t: f64) -> (Beat, f64) {
        let after = self.beat(self.first_at_or_after(t));
        if after.index == 0 {
            return (after, t - after.at);
        }
        let before = self.beat(after.index - 1);
        if t - before.at <= after.at - t {
            (before, t - before.at)
        } else {
            (after, t - after.at)
        }
    }
}
