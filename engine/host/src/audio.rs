//! What a game gives the host for audio, and what the host tells it back (`DECISIONS.md`,
//! 2026-11-09, "Track G wave 1, the builders' questions": audio hooks into `Game` and `run`, so
//! focus and update are automatic).
//!
//! A game returns an [`AudioSetup`] from `Game::audio`. Natively, `run` starts the output once,
//! before the first frame, and hands the game its `Sender` through `Game::audio_started`. The
//! runner then passes focus changes to the output and updates it every frame, and reports each
//! change of state through `Game::audio_state_changed`. On the web nothing starts yet: the
//! worklet output waits for research prototype 10.

use engine_audio::{AudioConfig, OutputSettings};

/// The game's mixer, its PCM buffers and how the output opens.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSetup {
    pub config: AudioConfig,
    /// Mono buffers, played as `PcmId(0)`, `PcmId(1)`, ... in this order.
    pub pcm: Vec<Vec<f32>>,
    pub settings: OutputSettings,
}

impl AudioSetup {
    /// A mixer with no PCM buffers and the default output settings.
    pub fn new(config: AudioConfig) -> AudioSetup {
        AudioSetup {
            config,
            pcm: Vec::new(),
            settings: OutputSettings::default(),
        }
    }
}

/// What the output runs at; `None` where it failed or the host chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioInfo {
    /// The device's rate: sample-frame times count at this rate.
    pub sample_rate: Option<u32>,
    /// The frames per callback asked for and accepted; `None` for the host's default.
    pub buffer_frames: Option<u32>,
}
