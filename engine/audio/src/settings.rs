//! Output settings the game passes in (`DECISIONS.md`, 2026-11-09, M3-Q7 (b) and M3-Q15 (c)).

/// The native stream's buffer size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeLatency {
    /// Ask for this many frames per callback; the host's default if the device refuses.
    Frames(u32),
    /// The host's default buffer, which "may be surprisingly large" (cpal's `BufferSize`).
    Default,
}

/// The web `AudioContext`'s `latencyHint`, which the browser may ignore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebLatency {
    Interactive,
    Balanced,
    Playback,
}

impl WebLatency {
    pub fn as_str(self) -> &'static str {
        match self {
            WebLatency::Interactive => "interactive",
            WebLatency::Balanced => "balanced",
            WebLatency::Playback => "playback",
        }
    }
}

/// `navigator.audioSession.type` on browsers that have it: the W3C Audio Session draft's
/// `AudioSessionType` values (https://w3c.github.io/audio-session/, opened Nov 9, 2026). On iOS,
/// `Auto` (an `AudioContext` counts as ambient) is muted by the silent switch; `Playback`
/// plays through it and stops other apps' audio (`docs/design/g-audio-a.md`, M3-Q15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionType {
    Auto,
    Playback,
    Transient,
    TransientSolo,
    Ambient,
    PlayAndRecord,
}

impl SessionType {
    pub const ALL: [SessionType; 6] = [
        SessionType::Auto,
        SessionType::Playback,
        SessionType::Transient,
        SessionType::TransientSolo,
        SessionType::Ambient,
        SessionType::PlayAndRecord,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SessionType::Auto => "auto",
            SessionType::Playback => "playback",
            SessionType::Transient => "transient",
            SessionType::TransientSolo => "transient-solo",
            SessionType::Ambient => "ambient",
            SessionType::PlayAndRecord => "play-and-record",
        }
    }
}

/// How the output is opened: latency per target and the iOS audio session type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputSettings {
    /// 256 frames by default.
    pub native_latency: NativeLatency,
    /// Interactive by default.
    pub web_latency: WebLatency,
    /// Auto by default.
    pub session: SessionType,
}

impl Default for OutputSettings {
    fn default() -> Self {
        OutputSettings {
            native_latency: NativeLatency::Frames(256),
            web_latency: WebLatency::Interactive,
            session: SessionType::Auto,
        }
    }
}
