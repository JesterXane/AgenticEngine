//! Audio layer: the mixer graph, buses, compressor, snapshots and recording sink (track G, M3).
//!
//! Part A (`DECISIONS.md`, 2026-11-09, "Track G, M3 audio part A"; `docs/spec/audio.md`): a pure
//! graph with no device code. It renders 128-frame stereo blocks at the device's rate; the game
//! talks to it through fixed-size encoded commands. The outputs live in `engine-host`, and the
//! recording sink in `engine-testkit`.
//!
//! Parts C and E, and part B's music loops (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio
//! parts C and E, plus the music-loop slice of B"): stereo sources and playback rate, the PCM
//! arena (`pcm`), the synth kit (`synth`, `patch`), the load-time resampler (`resample`), music
//! streams and the music player (`music`), and positional audio (`spatial`, `spatializer`,
//! `lowpass`).

pub mod command;
pub mod compressor;
pub mod config;
pub mod director;
pub mod gain;
pub mod graph;
pub mod lifecycle;
pub mod lowpass;
pub mod music;
pub mod named;
pub mod pan;
pub mod patch;
pub mod pcm;
pub mod queue;
pub mod report;
pub mod resample;
pub mod sections;
pub mod sender;
pub mod settings;
pub mod source;
pub mod spatial;
pub mod spatializer;
pub mod speech;
pub mod synth;

pub use command::{COMMAND_BYTES, Command, CompressorParam, DecodeError, decode, encode};
pub use compressor::static_curve;
pub use config::{
    AudioConfig, BusDesc, BusId, CompressorDesc, ConfigError, Effect, Layout, SendDesc, SendId,
    SnapshotDesc, SnapshotId, SnapshotValue, UnknownName,
};
pub use director::{Condition, Cue, Director, DirectorError, Hit, Input, StemCurve};
pub use gain::Gain;
pub use graph::{BLOCK_FRAMES, CHANNELS, Graph, PENDING_CAPACITY, Stats};
pub use lifecycle::{Action, AudioState, DeviceState, Lifecycle};
pub use music::{
    FadeCurve, MOST_CUES, MOST_STEMS, MusicAction, MusicDesc, MusicFeeder, MusicId, MusicMeter,
    MusicSource, MusicTrack, MusicWhen,
};
pub use pan::{balance_matrix, pan_gains};
pub use patch::{Filter, Layer, LayerSource, Lfo, LfoTarget, Patch, PatchId};
pub use pcm::{PCM_CHUNK_SAMPLES, sample_from_i16, sample_to_i16};
pub use queue::{Consumer, Producer, command_queue};
pub use report::{ENDED_RING, ENDED_STAGED, Report, ReportReader, ReportWriter, report_channel};
pub use resample::{Resampler, resample, resample_i16, resampled_frames};
pub use sections::{
    Clock, Conductor, DEFAULT_LEAD_SECONDS, Enter, Fade, Feed, Plan, Quantize, Score, ScoreError,
    Section, SectionId, Transition,
};
pub use sender::Sender;
pub use settings::{NativeLatency, OutputSettings, SessionType, WebLatency};
pub use source::{PcmId, Source, VoiceId};
pub use spatial::{
    DistanceModel, Emitter, LOWPASS_OPEN, Listener, PlaneY, Spatial, SpatialSettings, azimuth,
    distance_gain, plane_point, spatialize,
};
pub use spatializer::{CommandSink, Spatializer};
pub use speech::{Delivery, Mood, SPEAKER_VOICES, Speaker, Syllable, Tone, VoiceDesc};
pub use synth::{
    FilterKind, Param, ParamEvent, Wave, biquad_coefficients, q_from_web_audio_db, wave_sample,
};
