//! The sample game's sound (3d step 10a; `docs/design/3d-audio-rest.md`, "Step 10, the gate, in
//! parts"; `DECISIONS.md`, "3d's remaining parts, the design questions", Q9).
//!
//! Four buses: `music`, `sfx` and `voice` into `master`. The music bus is ducked by a compressor
//! keyed on the voice bus, so the talking sign is heard over the score (checklist trait 29). Each
//! of the game's [`Sound`] events is a synth patch, made in code as the game's art is, played on
//! the sfx bus from the outbox. Two music players of two stems each are declared for the score
//! (10b).

use crate::Sound;
use engine_audio::{
    AudioConfig, BusDesc, BusId, CompressorDesc, Filter, FilterKind, Gain, Layer, Layout,
    MusicDesc, Param, Patch, PatchId, Source, UnknownName, Wave,
};

/// Every sound event, in the order of [`PATCHES`].
pub const SOUNDS: [Sound; 7] = [
    Sound::Jump,
    Sound::Spark,
    Sound::Hit,
    Sound::Pause,
    Sound::Unpause,
    Sound::Win,
    Sound::Over,
];

/// The patch names, one a sound event.
pub const PATCHES: [&str; 7] = ["jump", "spark", "hit", "pause", "unpause", "win", "over"];

/// The PCM arena: room for the sign's syllables (10c), about 1.6 MB, with space to spare.
pub const PCM_ARENA_BYTES: usize = 4 << 20;

fn lowpass(hz: f32) -> Filter {
    Filter::new(
        FilterKind::Lowpass,
        Param::constant(hz),
        Param::constant(0.7),
    )
}

/// A gain that starts at `peak` and falls exponentially to near silence by `seconds`.
fn decay(peak: f32, seconds: f32) -> Param {
    Param::constant(peak).exponential_to(0.001, seconds)
}

/// The sound events' patches (my designs: short, bright and dry, like the game's flat art).
pub fn patches() -> Vec<Patch> {
    vec![
        // A square blip sweeping up an octave and a half.
        Patch::new("jump")
            .layer(
                Layer::wave(
                    Wave::Square,
                    Param::constant(220.0).exponential_to(660.0, 0.12),
                )
                .filter(lowpass(3_000.0))
                .gain(decay(0.25, 0.15)),
            )
            .seconds(0.16),
        // Two bell-like notes, a fourth apart.
        Patch::new("spark")
            .layer(
                Layer::wave(Wave::Sine, Param::constant(1_320.0).set(0.06, 1_760.0))
                    .gain(decay(0.35, 0.3)),
            )
            .layer(
                Layer::wave(Wave::Sine, Param::constant(2_640.0).set(0.06, 3_520.0))
                    .gain(decay(0.08, 0.2)),
            )
            .seconds(0.32),
        // A thump of filtered noise over a falling saw.
        Patch::new("hit")
            .layer(Layer::noise().filter(lowpass(900.0)).gain(decay(0.6, 0.25)))
            .layer(
                Layer::wave(Wave::Saw, Param::constant(110.0).exponential_to(55.0, 0.25))
                    .filter(lowpass(600.0))
                    .gain(decay(0.3, 0.3)),
            )
            .seconds(0.32),
        Patch::new("pause")
            .layer(Layer::wave(Wave::Triangle, Param::constant(880.0)).gain(decay(0.3, 0.08)))
            .seconds(0.1),
        Patch::new("unpause")
            .layer(Layer::wave(Wave::Triangle, Param::constant(1_320.0)).gain(decay(0.3, 0.08)))
            .seconds(0.1),
        // C, E, G and the octave, a tenth of a second each.
        Patch::new("win")
            .layer(
                Layer::wave(
                    Wave::Triangle,
                    Param::constant(523.25)
                        .set(0.1, 659.25)
                        .set(0.2, 783.99)
                        .set(0.3, 1_046.5),
                )
                .gain(
                    Param::constant(0.3)
                        .set(0.4, 0.3)
                        .exponential_to(0.001, 0.7),
                ),
            )
            .seconds(0.72),
        // A slow fall of a filtered saw.
        Patch::new("over")
            .layer(
                Layer::wave(Wave::Saw, Param::constant(220.0).exponential_to(98.0, 0.8))
                    .filter(lowpass(1_200.0))
                    .gain(decay(0.3, 0.9)),
            )
            .seconds(0.92),
    ]
}

/// The sample game's mixer.
pub fn config() -> AudioConfig {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master")
            .gain(Gain::linear(0.6))
            .compressor(CompressorDesc::new(-36.0, 4.0, 6.0, 0.01, 0.3, 0.0).keyed_by("voice")),
        BusDesc::child("sfx", "master"),
        BusDesc::child("voice", "master"),
    ]);
    config.patches = patches();
    config.music = vec![
        MusicDesc::new("music-a", "music").stems(2),
        MusicDesc::new("music-b", "music").stems(2),
    ];
    config.pcm_arena_bytes = PCM_ARENA_BYTES;
    config
}

/// The sound events' patches and bus, looked up once in the mixer's layout.
#[derive(Clone, Debug)]
pub struct Sfx {
    bus: BusId,
    patches: [PatchId; 7],
}

impl Sfx {
    pub fn new(layout: &Layout) -> Result<Sfx, UnknownName> {
        let mut patches = [PatchId(0); 7];
        for (slot, name) in patches.iter_mut().zip(PATCHES) {
            *slot = layout.patch(name)?;
        }
        Ok(Sfx {
            bus: layout.bus("sfx")?,
            patches,
        })
    }

    pub fn bus(&self) -> BusId {
        self.bus
    }

    /// What plays for `sound`: its patch, its noise seeded by `seed` (the step it happened on,
    /// so a replay sounds the same).
    pub fn source(&self, sound: Sound, seed: u64) -> Source {
        let index = SOUNDS
            .iter()
            .position(|&s| s == sound)
            .expect("every sound event has a patch");
        Source::Patch {
            patch: self.patches[index],
            seed,
        }
    }
}
