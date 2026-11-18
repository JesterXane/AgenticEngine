//! The host's debug keys, with the `debug-view` feature (track A; `DECISIONS.md`, 2026-11-17,
//! "Track A: the host catches F3" and "Track A step 4"): F3 shows and hides the debug overlay,
//! F4 pauses and resumes the simulation, F5 runs one fixed step while paused, and F6 cycles the
//! speed through 1, 1/2, 1/4 and 1/8. F7 (track C step 5; `DECISIONS.md`, 2026-11-18, "Track C
//! step 5, the arc preview") shows and hides the platformer controller's arc preview. Slow
//! motion runs fewer of the game's fixed steps, each unchanged, by feeding the pacer a clock that
//! runs slower than real time; paused, that clock stands still. The game hears none of these keys.

use engine_platform::input::{InputEvent, Key};

/// The slowest speed, as a divisor of real time.
const SLOWEST: u32 = 8;

/// The debug keys' state.
#[derive(Clone, Debug)]
pub(crate) struct DebugKeys {
    pub shown: bool,
    /// F7: the arc preview shown.
    pub arcs: bool,
    pub paused: bool,
    /// Real time is divided by this: 1, 2, 4 or 8.
    pub speed: u32,
    /// Steps F5 asked for, run in the next frame.
    steps: u32,
    /// The last real clock reading.
    last_ns: Option<u64>,
    /// The slowed clock the pacer reads.
    time_ns: u64,
    /// Real nanoseconds not yet divided into the slowed clock.
    carry_ns: u64,
}

/// What a debug key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Used {
    /// Not a debug key: the game hears it.
    No,
    /// A debug key, kept from the game.
    Yes,
    /// F4 paused or resumed: the audio follows.
    PauseChanged,
}

impl DebugKeys {
    pub fn new() -> Self {
        DebugKeys {
            shown: false,
            arcs: false,
            paused: false,
            speed: 1,
            steps: 0,
            last_ns: None,
            time_ns: 0,
            carry_ns: 0,
        }
    }

    /// One input event. Presses act; repeats and releases of the keys are only kept from the
    /// game.
    pub fn handle(&mut self, event: &InputEvent) -> Used {
        let (key, press) = match *event {
            InputEvent::KeyDown { key, repeat } => (key, !repeat),
            InputEvent::KeyUp { key } => (key, false),
            _ => return Used::No,
        };
        if !matches!(key, Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7) {
            return Used::No;
        }
        if !press {
            return Used::Yes;
        }
        match key {
            Key::F3 => self.shown = !self.shown,
            Key::F7 => self.arcs = !self.arcs,
            Key::F4 => {
                self.paused = !self.paused;
                return Used::PauseChanged;
            }
            Key::F5 if self.paused => self.steps += 1,
            Key::F6 => {
                self.speed = if self.speed >= SLOWEST {
                    1
                } else {
                    self.speed * 2
                }
            }
            _ => {}
        }
        Used::Yes
    }

    /// The slowed clock for a real reading of `real_ns`: real time divided by the speed, with
    /// what doesn't divide carried to the next frame; standing still while paused.
    pub fn time(&mut self, real_ns: u64) -> u64 {
        let elapsed = self.last_ns.map_or(0, |last| real_ns.saturating_sub(last));
        self.last_ns = Some(real_ns);
        if !self.paused {
            let total = elapsed + self.carry_ns;
            self.time_ns += total / self.speed as u64;
            self.carry_ns = total % self.speed as u64;
        }
        self.time_ns
    }

    /// The steps F5 asked for since the last frame.
    pub fn take_steps(&mut self) -> u32 {
        std::mem::take(&mut self.steps)
    }
}
