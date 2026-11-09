//! Unlock, focus, interruption and failure, as a pure state machine shared by the native and
//! web outputs (`DECISIONS.md`, 2026-11-09, M3-Q14 (a) and M3-Q16 (a)).
//!
//! The host reports what happens (a gesture, a focus change, the device's state, a finished
//! fade, a failed resume) and carries out the [`Action`] it gets back:
//! - a web context starts [`Lifecycle::locked`] and is resumed on each user gesture until it
//!   runs;
//! - losing focus ramps the output to silence, then suspends; focus back resumes, then ramps
//!   up. A resume that fails is retried on the next gesture (web) or update (native);
//! - a suspend or interruption the engine didn't ask for reports `Interrupted`;
//! - no device, or a closed one, is `Failed` for good: silent, never a panic.
//!
//! While suspended for its own focus loss, the state stays `Running` (my detail; the game
//! knows about focus from `Game::focus_changed`).

/// The audio state reported to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioState {
    /// Waiting for a user gesture (web autoplay rules).
    Locked,
    Running,
    /// Stopped by the system or browser, or a resume failed; retried.
    Interrupted,
    /// No output: the device or context couldn't be made or was closed. Silent for good.
    Failed,
}

/// What the device or context reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Suspended,
    Running,
    Interrupted,
    Closed,
}

/// What the host should do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ramp the output to silence, then call [`Lifecycle::faded_out`].
    FadeOut,
    /// Suspend the context or pause the stream, then report its state.
    Suspend,
    /// Resume the context or stream, then report its state or [`Lifecycle::resume_failed`].
    Resume,
    /// Ramp the output back up.
    FadeIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Playing,
    FadingOut,
    Suspended,
    Resuming,
}

#[derive(Clone, Debug)]
pub struct Lifecycle {
    state: AudioState,
    phase: Phase,
    focused: bool,
}

impl Lifecycle {
    /// A context made at startup, suspended until a gesture.
    pub fn locked() -> Lifecycle {
        Lifecycle {
            state: AudioState::Locked,
            phase: Phase::Suspended,
            focused: true,
        }
    }

    /// A stream already playing.
    pub fn running() -> Lifecycle {
        Lifecycle {
            state: AudioState::Running,
            phase: Phase::Playing,
            focused: true,
        }
    }

    /// No device or context.
    pub fn failed() -> Lifecycle {
        Lifecycle {
            state: AudioState::Failed,
            phase: Phase::Suspended,
            focused: true,
        }
    }

    pub fn state(&self) -> AudioState {
        self.state
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    fn failed_state(&self) -> bool {
        self.state == AudioState::Failed
    }

    /// Fails for good.
    pub fn fail(&mut self) {
        self.state = AudioState::Failed;
    }

    /// A user gesture that can unlock audio: resume while not running.
    pub fn gesture(&mut self) -> Option<Action> {
        if self.failed_state() || !self.focused {
            return None;
        }
        match self.phase {
            Phase::Suspended | Phase::Resuming => {
                self.phase = Phase::Resuming;
                Some(Action::Resume)
            }
            Phase::Playing | Phase::FadingOut => None,
        }
    }

    pub fn focus(&mut self, focused: bool) -> Option<Action> {
        if self.failed_state() || focused == self.focused {
            return None;
        }
        self.focused = focused;
        match (focused, self.phase) {
            (false, Phase::Playing) => {
                self.phase = Phase::FadingOut;
                Some(Action::FadeOut)
            }
            (true, Phase::FadingOut) => {
                self.phase = Phase::Playing;
                Some(Action::FadeIn)
            }
            (true, Phase::Suspended) if self.state != AudioState::Locked => {
                self.phase = Phase::Resuming;
                Some(Action::Resume)
            }
            _ => None,
        }
    }

    /// The output finished ramping to silence.
    pub fn faded_out(&mut self) -> Option<Action> {
        if self.failed_state() || self.focused || self.phase != Phase::FadingOut {
            return None;
        }
        self.phase = Phase::Suspended;
        Some(Action::Suspend)
    }

    /// The device or context changed state.
    pub fn device(&mut self, device: DeviceState) -> Option<Action> {
        if self.failed_state() {
            return None;
        }
        match device {
            DeviceState::Closed => {
                self.fail();
                None
            }
            DeviceState::Running => {
                self.state = AudioState::Running;
                match (self.focused, self.phase) {
                    (true, Phase::Playing) | (false, Phase::FadingOut) => None,
                    (true, _) => {
                        self.phase = Phase::Playing;
                        Some(Action::FadeIn)
                    }
                    (false, _) => {
                        self.phase = Phase::FadingOut;
                        Some(Action::FadeOut)
                    }
                }
            }
            DeviceState::Suspended => {
                if matches!(self.phase, Phase::Playing | Phase::FadingOut) {
                    // Not asked for: the system or browser stopped it.
                    self.state = AudioState::Interrupted;
                    self.phase = Phase::Suspended;
                }
                None
            }
            DeviceState::Interrupted => {
                self.state = AudioState::Interrupted;
                self.phase = Phase::Suspended;
                None
            }
        }
    }

    /// A resume was refused.
    pub fn resume_failed(&mut self) {
        if self.phase == Phase::Resuming {
            self.phase = Phase::Suspended;
            if self.state == AudioState::Running {
                self.state = AudioState::Interrupted;
            }
        }
    }

    /// Native retries: resume again while focused and still suspended.
    pub fn retry(&mut self) -> Option<Action> {
        if self.failed_state()
            || !self.focused
            || self.phase != Phase::Suspended
            || self.state == AudioState::Locked
        {
            return None;
        }
        self.phase = Phase::Resuming;
        Some(Action::Resume)
    }
}
