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

/// What the game tells its music director (3d step 10b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicEvent {
    /// The play scene began.
    Start,
    /// The player lost a life.
    Hit,
    /// The player won: a stinger on the next bar.
    Win,
}

/// The game's own id for the win stinger's sound, in [`Hit`](engine_audio::Hit)s.
pub const WIN_STINGER: u32 = 0;

/// Where danger is full and where it ends, in pixels from the nearest enemy (my tuning for
/// the 640-pixel level: 1.5 and 7 tiles, so the gap between its two enemies is calm).
pub const NEAR: f32 = 24.0;
pub const FAR: f32 = 112.0;

/// How dangerous a distance to the nearest enemy is: 1 at [`NEAR`] or closer, 0 at [`FAR`]
/// or further, linear between.
pub fn danger(distance: f32) -> f32 {
    (1.0 - (distance - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0)
}

/// The score playing: the rendered piece, a feeder and a reader for each of the two players,
/// and the music director (3d step 10b; Q2 and Q3).
pub struct Music {
    director: engine_audio::Director<MusicEvent>,
    players: [engine_audio::MusicId; 2],
    feeders: [engine_audio::MusicFeeder; 2],
    sources: [crate::music::PieceSource; 2],
}

/// Frames read from the piece a step at most, per player (my detail: well over a 60 Hz step's
/// worth, so the rings refill after a stall).
const PUMP_FRAMES: usize = 8_192;

impl Music {
    /// The score for a mixer of [`config`]'s layout at the device's `rate`.
    pub fn new(layout: &Layout, rate: u32, step_seconds: f32) -> Result<Music, String> {
        use crate::music::{Piece, STEMS, THREAT_STEM};
        use engine_audio::{
            Condition, Conductor, Director, Input, MusicFeeder, Quantize, StemCurve,
        };
        let named = |e: UnknownName| format!("{e:?}");
        let players = [
            layout.music("music-a").map_err(named)?,
            layout.music("music-b").map_err(named)?,
        ];
        let piece = Piece::render(rate)?;
        let conductor =
            Conductor::new(piece.score(), players, rate).map_err(|e| format!("{e:?}"))?;
        let mut director =
            Director::new(conductor, players, step_seconds).map_err(|e| format!("{e:?}"))?;
        let rule = |e: engine_audio::DirectorError| format!("{e:?}");
        director.on(MusicEvent::Start, "calm").map_err(rule)?;
        director.on(MusicEvent::Hit, "tense").map_err(rule)?;
        director
            .when("danger", Condition::Above(0.6), "tense")
            .map_err(rule)?;
        director
            .when("danger", Condition::Below(0.25), "calm")
            .map_err(rule)?;
        director.stinger(MusicEvent::Win, Quantize::Bar, WIN_STINGER);
        // The threat stem by the nearest enemy's distance, read as the listener's x.
        director
            .curve(StemCurve::new(
                THREAT_STEM,
                Input::X,
                vec![(NEAR, 1.0), (FAR, 0.15)],
            ))
            .map_err(rule)?;
        let feeder =
            |player| MusicFeeder::new(player, STEMS, layout.music_ring_frames(player, rate));
        Ok(Music {
            director,
            players,
            feeders: [feeder(players[0]), feeder(players[1])],
            sources: [piece.source(), piece.source()],
        })
    }

    pub fn players(&self) -> [engine_audio::MusicId; 2] {
        self.players
    }

    /// One step: the director's cue for `events` and the nearest enemy's `distance`, carried
    /// out through `sender` (a change's feed, then its commands and the stem gains), then the
    /// players fed. Returns the stingers due, for the game to play at their frames.
    pub fn step(
        &mut self,
        sender: &mut engine_audio::Sender,
        events: &[MusicEvent],
        distance: f32,
        clock: engine_audio::Clock,
    ) -> Vec<engine_audio::Hit> {
        let cue = self.director.step(
            events,
            &[("danger", danger(distance))],
            [distance, 0.0],
            clock,
        );
        if let Some(plan) = &cue.plan {
            let i = usize::from(plan.feed.player != self.players[0]);
            use engine_audio::MusicSource;
            self.sources[i].seek(u64::from(plan.feed.entry));
            self.feeders[i].start_at(sender, plan.feed.track, plan.feed.entry);
            for (command, at) in &plan.commands {
                sender.send(*command, *at);
            }
        }
        for (command, at) in &cue.commands {
            sender.send(*command, *at);
        }
        let feeding = self.director.conductor().feeding(clock);
        for i in (0..2).filter(|&i| feeding[i]) {
            self.feeders[i].pump(&mut self.sources[i], sender, clock.taken[i], PUMP_FRAMES);
        }
        cue.hits
    }

    /// The section playing or coming in.
    pub fn section(&self) -> Option<&str> {
        let id = self.director.conductor().section()?;
        Some(&self.director.conductor().score().sections[usize::from(id.0)].name)
    }
}
