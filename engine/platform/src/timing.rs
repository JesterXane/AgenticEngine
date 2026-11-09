//! Fixed-step timing on integer nanoseconds.
//!
//! The simulation always steps by `1 / rate_hz` seconds; the host reports how much real time
//! passed, and [`FixedStep::advance`] says how many steps to run and how far the next step
//! has progressed, for drawing between steps. Time is kept as `elapsed_ns * rate_hz`, which
//! reaches 1e9 exactly once per step, so whole-number rates never drift or drop a step
//! (Meat Grinder's f64 version needed a 1e-9 fudge for that).
//!
//! Behavior follows Meat Grinder's `src/loop.js`: long stalls are clamped to a max frame time
//! and the excess dropped. Steps per frame are also capped; past the cap, whole steps are
//! dropped but the fraction of a step is kept.

const NS_PER_S: u64 = 1_000_000_000;

/// What one frame should do: run `steps` simulation steps, then draw `alpha` of the way
/// (in `[0, 1)`) from the last step toward the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub steps: u32,
    pub alpha: f64,
}

/// Fixed-step accumulator.
#[derive(Clone, Debug)]
pub struct FixedStep {
    rate_hz: u64,
    max_frame_ns: u64,
    max_steps: u32,
    /// Elapsed nanoseconds times the rate; one step per `NS_PER_S`.
    accumulator: u64,
}

impl FixedStep {
    /// A loop stepping `rate_hz` times a second. Each frame's elapsed time is clamped to
    /// `max_frame_ns`, and at most `max_steps` steps run per frame.
    pub fn new(rate_hz: u32, max_frame_ns: u64, max_steps: u32) -> Self {
        assert!(rate_hz >= 1, "rate_hz must be at least 1");
        assert!(max_steps >= 1, "max_steps must be at least 1");
        FixedStep {
            rate_hz: rate_hz as u64,
            max_frame_ns,
            max_steps,
            accumulator: 0,
        }
    }

    /// The simulation step in seconds: `1 / rate_hz`.
    pub fn dt(&self) -> f64 {
        1.0 / self.rate_hz as f64
    }

    /// Adds a frame's elapsed real time and returns the steps to run and the draw fraction.
    pub fn advance(&mut self, elapsed_ns: u64) -> Frame {
        let elapsed = elapsed_ns.min(self.max_frame_ns);
        self.accumulator = self
            .accumulator
            .saturating_add(elapsed.saturating_mul(self.rate_hz));
        let whole = self.accumulator / NS_PER_S;
        self.accumulator %= NS_PER_S;
        Frame {
            steps: whole.min(self.max_steps as u64) as u32,
            alpha: self.accumulator as f64 / NS_PER_S as f64,
        }
    }
}

/// Frames per second, measured over a sample window; reads 0 until the first window ends.
#[derive(Clone, Debug)]
pub struct FpsCounter {
    sample_ns: u64,
    frames: u64,
    time_ns: u64,
    value: u32,
}

impl FpsCounter {
    pub fn new(sample_ns: u64) -> Self {
        FpsCounter {
            sample_ns,
            frames: 0,
            time_ns: 0,
            value: 0,
        }
    }

    /// Counts one frame that took `elapsed_ns`.
    pub fn tick(&mut self, elapsed_ns: u64) {
        self.frames += 1;
        self.time_ns = self.time_ns.saturating_add(elapsed_ns);
        if self.time_ns >= self.sample_ns && self.time_ns > 0 {
            // Rounded to the nearest whole frame rate, halves up.
            let rate = (self.frames * NS_PER_S + self.time_ns / 2) / self.time_ns;
            self.value = rate.min(u32::MAX as u64) as u32;
            self.frames = 0;
            self.time_ns = 0;
        }
    }

    /// The last completed sample's frame rate.
    pub fn value(&self) -> u32 {
        self.value
    }
}

/// Reads monotonic time in nanoseconds. The host passes a real clock; tests pass the test
/// kit's fake one.
pub trait Clock {
    fn now_ns(&self) -> u64;
}

/// Reads wall-clock time: Unix time in milliseconds, for records such as when a slot was
/// saved. It can jump (the player sets their clock), so nothing that must be ordered or
/// replayed reads it. The host passes a real one; tests pass the test kit's fake one.
pub trait WallClock {
    fn unix_ms(&self) -> u64;
}

/// Drives a [`FixedStep`] from clock readings, one per drawn frame. Each frame steps by the
/// time since the previous one; the first frame, and the first after [`Pacer::resume`], step
/// by nothing, so time spent paused is never caught up.
#[derive(Clone, Debug)]
pub struct Pacer {
    step: FixedStep,
    last_ns: Option<u64>,
    running: bool,
}

impl Pacer {
    pub fn new(step: FixedStep) -> Self {
        Pacer {
            step,
            last_ns: None,
            running: true,
        }
    }

    /// The simulation step in seconds.
    pub fn dt(&self) -> f64 {
        self.step.dt()
    }

    /// The frame for a clock reading of `now_ns`. While paused, no steps run and the draw
    /// fraction stays put. A clock going backward counts as no time.
    pub fn frame(&mut self, now_ns: u64) -> Frame {
        if !self.running {
            return self.step.advance(0);
        }
        let elapsed = self.last_ns.map_or(0, |last| now_ns.saturating_sub(last));
        self.last_ns = Some(now_ns);
        self.step.advance(elapsed)
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    /// Restarts the clock: the next frame steps by nothing.
    pub fn resume(&mut self) {
        if !self.running {
            self.running = true;
            self.last_ns = None;
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }
}
