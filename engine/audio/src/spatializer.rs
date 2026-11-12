//! The `Spatializer`: the game-side helper that keeps placed voices where they are heard
//! (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3E-Q1 (a), "pure
//! functions plus a `Spatializer` helper that sends gain and pan commands").
//!
//! The game gives it the listener (the camera, M3E-Q5 (a)) and each placed voice's emitter,
//! and calls [`Spatializer::update`] once a frame. It works each voice's gain, pan and
//! low-pass out with [`spatialize`] and sends `VoiceGain`, `VoicePan` and `VoiceLowpass` only
//! for the values that changed; the graph ramps each over its ramp time. It is plain data on
//! the game thread: it never touches the graph, and it works the same natively, on the web
//! and in the recording sink.
//!
//! The helper learns that a voice has ended from the report back (`crate::report`): the game
//! passes each frame's [`Report::ended`](crate::Report::ended) to
//! [`Spatializer::forget_ended`]. [`Spatializer::forget`] is for voices the game stops itself
//! (commands for a voice that has ended do nothing). Loops out of range keep playing silently
//! (M3E-Q8 (a)).

use crate::command::Command;
use crate::config::BusId;
use crate::gain::Gain;
use crate::sender::Sender;
use crate::source::{Source, VoiceId};
use crate::spatial::{Emitter, LOWPASS_OPEN, Listener, Spatial, SpatialSettings, spatialize};

/// A gain is sent again when it has moved by more than this part of itself: about 0.09 dB
/// (my detail).
const GAIN_STEP: f32 = 0.01;
/// A pan is sent again when it has moved by more than this (of the -1 to 1 range).
const PAN_STEP: f32 = 0.005;
/// A low-pass cutoff is sent again when it has moved by more than this part of itself.
const LOWPASS_STEP: f32 = 0.02;

/// Somewhere commands can be sent: a [`Sender`], or any function taking a command and its
/// time and saying whether it was taken (a recording sink, in tests).
pub trait CommandSink {
    fn send_command(&mut self, command: Command, at: Option<u64>) -> bool;
}

impl CommandSink for Sender {
    fn send_command(&mut self, command: Command, at: Option<u64>) -> bool {
        self.send(command, at)
    }
}

impl<F: FnMut(Command, Option<u64>) -> bool> CommandSink for F {
    fn send_command(&mut self, command: Command, at: Option<u64>) -> bool {
        self(command, at)
    }
}

struct Placed {
    voice: VoiceId,
    emitter: Emitter,
    /// The voice's own gain, before placing.
    gain: Gain,
    /// What the graph was last told.
    sent: Spatial,
}

/// Keeps placed voices' gain, pan and low-pass in step with a listener.
pub struct Spatializer {
    settings: SpatialSettings,
    listener: Listener,
    voices: Vec<Placed>,
}

impl Spatializer {
    /// A spatializer with the spec's default listener.
    pub fn new(settings: SpatialSettings) -> Spatializer {
        Spatializer {
            settings,
            listener: Listener::default(),
            voices: Vec::new(),
        }
    }

    pub fn settings(&self) -> &SpatialSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: SpatialSettings) {
        self.settings = settings;
    }

    pub fn listener(&self) -> &Listener {
        &self.listener
    }

    /// Moves the listener: every placed voice follows at the next `update`.
    pub fn set_listener(&mut self, listener: Listener) {
        self.listener = listener;
    }

    /// Voices being kept in place.
    pub fn len(&self) -> usize {
        self.voices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }

    /// What a voice of `gain` at `emitter` plays at for the listener as it is now: its gain
    /// (the placed gain times the voice's own), pan and low-pass.
    pub fn place(&self, emitter: &Emitter, gain: Gain) -> Spatial {
        let mut placed = spatialize(&self.listener, emitter, &self.settings);
        placed.gain *= gain.as_linear();
        placed
    }

    /// Plays a source at an emitter and keeps it in place: the voice starts at its placed
    /// gain and pan, with its low-pass set from its first frame. The id is valid even if the
    /// queue dropped a command (the next `update` then sends what is missing).
    pub fn play(
        &mut self,
        sender: &mut Sender,
        source: Source,
        bus: BusId,
        gain: Gain,
        emitter: Emitter,
        at: Option<u64>,
    ) -> VoiceId {
        let placed = self.place(&emitter, gain);
        let voice = sender.play_panned(source, bus, Gain::linear(placed.gain), placed.pan, at);
        let mut sent = placed;
        if placed.lowpass_hz < LOWPASS_OPEN {
            let hz = placed.lowpass_hz;
            if !sender.send(Command::VoiceLowpass { voice, hz }, at) {
                sent.lowpass_hz = LOWPASS_OPEN;
            }
        }
        self.voices.push(Placed {
            voice,
            emitter,
            gain,
            sent,
        });
        voice
    }

    /// Keeps in place a voice the game started itself with [`Spatializer::place`]'s gain and
    /// pan and no low-pass. If the voice is tracked already, its emitter and gain are set.
    pub fn track(&mut self, voice: VoiceId, emitter: Emitter, gain: Gain) {
        let mut sent = self.place(&emitter, gain);
        sent.lowpass_hz = LOWPASS_OPEN;
        match self.voices.iter_mut().find(|v| v.voice == voice) {
            Some(placed) => {
                placed.emitter = emitter;
                placed.gain = gain;
            }
            None => self.voices.push(Placed {
                voice,
                emitter,
                gain,
                sent,
            }),
        }
    }

    /// Moves a voice's emitter (or changes its occlusion). False if the voice isn't tracked.
    pub fn set_emitter(&mut self, voice: VoiceId, emitter: Emitter) -> bool {
        match self.voices.iter_mut().find(|v| v.voice == voice) {
            Some(placed) => {
                placed.emitter = emitter;
                true
            }
            None => false,
        }
    }

    /// Changes a voice's own gain. False if the voice isn't tracked.
    pub fn set_gain(&mut self, voice: VoiceId, gain: Gain) -> bool {
        match self.voices.iter_mut().find(|v| v.voice == voice) {
            Some(placed) => {
                placed.gain = gain;
                true
            }
            None => false,
        }
    }

    /// Stops keeping a voice in place (it has ended, or the game stopped it). False if it
    /// wasn't tracked.
    pub fn forget(&mut self, voice: VoiceId) -> bool {
        let before = self.voices.len();
        self.voices.retain(|v| v.voice != voice);
        self.voices.len() < before
    }

    /// Works every placed voice out again and sends a command for each gain, pan or low-pass
    /// that has changed since the graph was last told. Returns how many commands were taken.
    /// A command the sink refuses (a full queue) is sent again at the next update.
    pub fn update<S: CommandSink + ?Sized>(&mut self, sink: &mut S) -> usize {
        let mut taken = 0;
        for placed in &mut self.voices {
            let voice = placed.voice;
            let mut now = spatialize(&self.listener, &placed.emitter, &self.settings);
            now.gain *= placed.gain.as_linear();
            let sent = &mut placed.sent;

            let gain_moved = (now.gain - sent.gain).abs() > GAIN_STEP * now.gain.max(sent.gain)
                || ((now.gain == 0.0) != (sent.gain == 0.0));
            if gain_moved {
                let gain = Gain::linear(now.gain);
                if sink.send_command(Command::VoiceGain { voice, gain }, None) {
                    sent.gain = now.gain;
                    taken += 1;
                }
            }
            if (now.pan - sent.pan).abs() > PAN_STEP {
                let pan = now.pan;
                if sink.send_command(Command::VoicePan { voice, pan }, None) {
                    sent.pan = now.pan;
                    taken += 1;
                }
            }
            let lowpass_moved = (now.lowpass_hz - sent.lowpass_hz).abs()
                > LOWPASS_STEP * now.lowpass_hz.max(sent.lowpass_hz)
                || ((now.lowpass_hz >= LOWPASS_OPEN) != (sent.lowpass_hz >= LOWPASS_OPEN));
            if lowpass_moved {
                let hz = now.lowpass_hz;
                if sink.send_command(Command::VoiceLowpass { voice, hz }, None) {
                    sent.lowpass_hz = now.lowpass_hz;
                    taken += 1;
                }
            }
        }
        taken
    }
}

impl Spatializer {
    /// Stops keeping in place the voices a report says have stopped playing
    /// ([`Report::ended`](crate::Report::ended)), and returns how many it was tracking. With
    /// this called each frame the game need not call [`Spatializer::forget`] for voices that
    /// end by themselves. (If [`Report::ended_lost`](crate::Report::ended_lost) has moved,
    /// some endings were never reported: `forget` is still there for those.)
    pub fn forget_ended(&mut self, ended: &[VoiceId]) -> usize {
        if ended.is_empty() {
            return 0;
        }
        let before = self.voices.len();
        self.voices.retain(|v| !ended.contains(&v.voice));
        before - self.voices.len()
    }
}
