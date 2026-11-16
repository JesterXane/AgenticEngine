//! The bar test's sound (`docs/design/bar-test.md`, step 7; `DECISIONS.md`, 2026-11-16, "how its
//! sound is made"), on the sample game's pattern (`examples/sample-game/src/audio.rs`).
//!
//! - **The score**, generated with ACE-Step through M15 and picked by the builder: a calm and a
//!   tense section, both 84 bpm in D minor, each cut from the middle of its master on its bars
//!   (every take fades out at its end) and made to loop by crossfading its last beat with the
//!   beat before its start. They play as one piece of two sections through the music director:
//!   calm from the start, tense on a hit, near the beetle or while the giant wakes, calm again
//!   after; the giant's bow is a stinger on the next bar, and the score fades with the night.
//! - **The forest bed**, from ACE-Step too: thirty seconds of wind and crickets looped under
//!   everything on its own bus, its seam crossfaded the same way.
//! - **Everything else is synth patches made in code**: two footfalls on earth and leaf litter,
//!   the jump's cloth, the landing's thud and the lantern's clink, the beetle's clicks and its
//!   turn's scrape, the giant's breath and its waking groan, the hit, the loss, and the bow.
//!   Each plays at a rate and a gain varied by a hash of the step it happened on (so no two
//!   footfalls are alike and a replay sounds the same), panned by where it is on screen and
//!   quieter off it.

use crate::vignette::{Heard, STEP, Sound, VIEW};
use engine_audio::{
    AudioConfig, BusDesc, BusId, Clock, Command, Condition, Conductor, Director, Enter, Fade,
    Filter, FilterKind, Gain, Hit, Layer, Layout, MusicDesc, MusicFeeder, MusicId, MusicSource,
    Param, Patch, PatchId, PcmId, Quantize, Score, Section, Sender, SnapshotDesc, SnapshotId,
    Source, Transition, UnknownName, Wave,
};
use engine_audio_decode::wav::Sound as Recording;
use engine_core::ease::Ease;
use engine_core::math::{cos, sin};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

/// The score's tempo and bar, fixed in its ACE-Step template.
pub const BPM: f64 = 84.0;
const BEATS_PER_BAR: u8 = 4;
const BAR: f64 = 60.0 / BPM * BEATS_PER_BAR as f64;
const BEAT: f64 = 60.0 / BPM;

/// The masters, as kept (`art/masters/music`).
const CALM_FLAC: &[u8] = include_bytes!("../art/masters/music/bt-score-calm-1.flac");
const TENSE_FLAC: &[u8] = include_bytes!("../art/masters/music/bt-score-tense-strings-1.flac");
const BED_FLAC: &[u8] = include_bytes!("../art/masters/music/bt-forest-bed-1.flac");

/// A loop cut from a master: its start (seconds), its length, and the crossfade at its seam.
struct Cut {
    from: f64,
    seconds: f64,
    fade: f64,
}

/// The cuts, measured on each take's beat grid (the builder's picks, 2026-11-16): calm take 10's
/// bars fall at 0.293 s and every 2.857 s after, so twelve bars from its second; the strings-only
/// tense take 32's at 0.025 s, so ten bars from its third (the first tense pick's frame drum
/// ticked every two beats, which the owner heard as a metronome); the bed's steady stretch.
const CALM: Cut = Cut {
    from: 0.293 + BAR,
    seconds: 12.0 * BAR,
    fade: BEAT,
};
const TENSE: Cut = Cut {
    from: 0.025 + 2.0 * BAR,
    seconds: 10.0 * BAR,
    fade: BEAT,
};
const BED: Cut = Cut {
    from: 2.0,
    seconds: 30.0,
    fade: 2.0,
};

/// Each loop's loudness once cut (RMS, full scale 1): the tense a little over the calm, the bed
/// well under both; and the most any sample may reach.
const CALM_RMS: f64 = 0.10;
const TENSE_RMS: f64 = 0.12;
const BED_RMS: f64 = 0.08;
const PEAK: f64 = 0.97;

/// The bed's buffer in the PCM arena, and room for it at up to 96 kHz with space to spare.
const BED_BUFFER: PcmId = PcmId(0);
/// The most of the bed's samples sent a step: about half a second of it, so it is in within a
/// second or so and the score's feeders always find room in the queue (all at once, it filled
/// the queue for the first steps and the score's ring ran dry).
const BED_SHARE: usize = 49_152;
const PCM_ARENA_BYTES: usize = 16 << 20;

/// The patches, in [`Patch`] order.
const PATCHES: [&str; 12] = [
    "step-a", "step-b", "jump", "land", "lantern", "click", "scrape", "breath", "groan", "hurt",
    "lose", "bow",
];

fn filter(kind: FilterKind, hz: f32, q: f32) -> Filter {
    Filter::new(kind, Param::constant(hz), Param::constant(q))
}

/// A gain at `peak` falling exponentially to near silence by `seconds`.
fn decay(peak: f32, seconds: f32) -> Param {
    Param::constant(peak).exponential_to(0.001, seconds)
}

/// A gain silent until `at`, then plucked to `peak` and dying away over `ring` seconds.
fn pluck(at: f32, peak: f32, ring: f32) -> Param {
    Param::constant(0.0)
        .set(at, peak)
        .exponential_to(0.001, at + ring)
}

/// A gain rising over `attack` seconds to `peak`, then falling to near silence by `end` (a soft
/// onset: an instant one reads as a click).
fn swell(peak: f32, attack: f32, end: f32) -> Param {
    Param::constant(0.0)
        .linear_to(peak, attack)
        .exponential_to(0.001, end)
}

/// A footfall on soft earth and leaf litter: a low, soft thud of filtered noise, a little rustle of
/// litter lower and longer than a crunch, and a quiet falling sine for the weight; `low`, `litter`
/// and `thump` vary it. Every onset is a few milliseconds soft: the first footfalls' bright, instant
/// crunch, even at a walk's steady pace, read as a metronome (the owner heard one, 2026-11-16).
fn step(name: &str, low: f32, litter: f32, thump: f32) -> Patch {
    Patch::new(name)
        .layer(
            Layer::noise()
                .filter(filter(FilterKind::Lowpass, low, 0.7))
                .gain(swell(0.45, 0.006, 0.11)),
        )
        .layer(
            Layer::noise()
                .filter(filter(FilterKind::Bandpass, litter, 0.8))
                .gain(swell(0.05, 0.012, 0.09)),
        )
        .layer(
            Layer::wave(
                Wave::Sine,
                Param::constant(thump).exponential_to(thump * 0.66, 0.08),
            )
            .gain(swell(0.15, 0.006, 0.09)),
        )
        .seconds(0.13)
}

/// The vignette's sound effects (my designs: soft, dry and close, like a storybook read aloud).
pub fn patches() -> Vec<Patch> {
    vec![
        step("step-a", 650.0, 1_900.0, 90.0),
        step("step-b", 480.0, 1_500.0, 80.0),
        // The cloak's whoosh: noise through a band sweeping up.
        Patch::new("jump")
            .layer(
                Layer::noise()
                    .filter(Filter::new(
                        FilterKind::Bandpass,
                        Param::constant(500.0).exponential_to(1_600.0, 0.16),
                        Param::constant(1.0),
                    ))
                    .gain(
                        Param::constant(0.0)
                            .linear_to(0.25, 0.05)
                            .exponential_to(0.001, 0.22),
                    ),
            )
            .seconds(0.24),
        // A landing: a deeper thud, a falling sine, the litter's crunch.
        Patch::new("land")
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Lowpass, 380.0, 0.7))
                    .gain(decay(0.7, 0.18)),
            )
            .layer(
                Layer::wave(Wave::Sine, Param::constant(70.0).exponential_to(42.0, 0.2))
                    .gain(decay(0.5, 0.22)),
            )
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Bandpass, 2_800.0, 1.2))
                    .gain(decay(0.15, 0.07)),
            )
            .seconds(0.26),
        // The lantern's glass and handle: three sines a little out of tune with each other.
        Patch::new("lantern")
            .layer(Layer::wave(Wave::Sine, Param::constant(2_349.0)).gain(decay(0.12, 0.6)))
            .layer(Layer::wave(Wave::Sine, Param::constant(3_520.0)).gain(decay(0.06, 0.35)))
            .layer(Layer::wave(Wave::Sine, Param::constant(1_181.0)).gain(decay(0.05, 0.5)))
            .seconds(0.65),
        // A beetle's foot on bark and leaves: a soft, woody tap of band-passed noise (a bright
        // tick over a tone read as a metronome, the owner heard).
        Patch::new("click")
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Bandpass, 1_900.0, 1.4))
                    .gain(decay(0.3, 0.035)),
            )
            .seconds(0.045),
        // The beetle turning: legs scraping, a narrow band of noise swelling and dying.
        Patch::new("scrape")
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Bandpass, 1_800.0, 2.0))
                    .gain(
                        Param::constant(0.0)
                            .linear_to(0.2, 0.05)
                            .exponential_to(0.001, 0.3),
                    ),
            )
            .seconds(0.32),
        // The giant's breath: a long inhale through a filter opening, a fuller exhale closing it,
        // and a low chest rumble under the exhale.
        Patch::new("breath")
            .layer(
                Layer::noise()
                    .filter(Filter::new(
                        FilterKind::Lowpass,
                        Param::constant(250.0)
                            .linear_to(600.0, 1.4)
                            .exponential_to(220.0, 3.6),
                        Param::constant(0.8),
                    ))
                    .gain(
                        Param::constant(0.0)
                            .linear_to(0.25, 1.4)
                            .linear_to(0.12, 1.8)
                            .linear_to(0.35, 2.2)
                            .exponential_to(0.001, 3.6),
                    ),
            )
            .layer(
                Layer::wave(Wave::Sine, Param::constant(48.0)).gain(
                    Param::constant(0.0)
                        .set(1.8, 0.0)
                        .linear_to(0.18, 2.2)
                        .exponential_to(0.001, 3.6),
                ),
            )
            .seconds(3.7),
        // Its waking: a low saw rising and settling under a dark filter, with breath in it.
        Patch::new("groan")
            .layer(
                Layer::wave(
                    Wave::Saw,
                    Param::constant(55.0)
                        .linear_to(73.0, 1.0)
                        .linear_to(62.0, 1.8),
                )
                .filter(filter(FilterKind::Lowpass, 260.0, 1.5))
                .gain(
                    Param::constant(0.0)
                        .linear_to(0.3, 0.4)
                        .linear_to(0.3, 1.3)
                        .exponential_to(0.001, 2.0),
                ),
            )
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Lowpass, 400.0, 0.7))
                    .gain(
                        Param::constant(0.0)
                            .linear_to(0.15, 0.5)
                            .exponential_to(0.001, 2.0),
                    ),
            )
            .seconds(2.1),
        // A hit: a thorn's crack, a thump, a falling note.
        Patch::new("hurt")
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Highpass, 2_000.0, 0.7))
                    .gain(decay(0.5, 0.06)),
            )
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Lowpass, 600.0, 0.7))
                    .gain(decay(0.6, 0.22)),
            )
            .layer(
                Layer::wave(
                    Wave::Triangle,
                    Param::constant(440.0).exponential_to(220.0, 0.25),
                )
                .gain(decay(0.2, 0.3)),
            )
            .seconds(0.32),
        // The last life lost: a slow fall of a fifth's two notes.
        Patch::new("lose")
            .layer(
                Layer::wave(Wave::Saw, Param::constant(196.0).exponential_to(98.0, 0.9))
                    .filter(filter(FilterKind::Lowpass, 900.0, 0.7))
                    .gain(decay(0.25, 1.0)),
            )
            .layer(
                Layer::wave(
                    Wave::Triangle,
                    Param::constant(294.0).exponential_to(147.0, 0.9),
                )
                .gain(decay(0.12, 0.9)),
            )
            .seconds(1.05),
        // The bow: a harp's D minor arpeggio up to the octave, in the score's key.
        {
            let notes = [(293.66, 0.0), (349.23, 0.18), (440.0, 0.36), (587.33, 0.54)];
            let mut bow = Patch::new("bow");
            for (hz, at) in notes {
                bow = bow
                    .layer(
                        Layer::wave(Wave::Triangle, Param::constant(hz))
                            .filter(filter(FilterKind::Lowpass, 2_500.0, 0.7))
                            .gain(pluck(at, 0.22, 1.6)),
                    )
                    .layer(
                        Layer::wave(Wave::Sine, Param::constant(hz * 2.0))
                            .gain(pluck(at, 0.05, 0.9)),
                    );
            }
            bow.seconds(2.3)
        },
    ]
}

/// The share of the beetle's steps left unheard, so its clicks keep no beat.
const CLICKS_SKIPPED: f64 = 0.35;
/// How far past the screen's edge (world pixels) a distant sound fades to its floor, and the floor.
const FAR_FALLOFF: f64 = 700.0;
const FAR_FLOOR: f64 = 0.05;

/// The buses' gains while playing; the score's and the bed's at night (the ending's fade).
const MUSIC_GAIN: f32 = 0.55;
const AMBIENT_GAIN: f32 = 0.5;
const NIGHT_AMBIENT: f32 = 0.15;
/// How long the score takes to fade into the night, from the bow.
const NIGHT_SECONDS: f32 = 4.0;

/// The vignette's mixer: the score, the bed and the effects into the master; two music players of
/// one stereo stem each; the snapshots for playing and for the night.
pub fn config() -> AudioConfig {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master").gain(Gain::linear(MUSIC_GAIN)),
        BusDesc::child("ambient", "master").gain(Gain::linear(AMBIENT_GAIN)),
        BusDesc::child("sfx", "master"),
    ]);
    config.patches = patches();
    config.music = vec![
        MusicDesc::new("score-a", "music").stems(1),
        MusicDesc::new("score-b", "music").stems(1),
    ];
    config.snapshots = vec![
        SnapshotDesc::new("play")
            .bus_gain("music", Gain::linear(MUSIC_GAIN))
            .bus_gain("ambient", Gain::linear(AMBIENT_GAIN)),
        SnapshotDesc::new("night")
            .bus_gain("music", Gain::SILENT)
            .bus_gain("ambient", Gain::linear(NIGHT_AMBIENT)),
    ];
    config.pcm_arena_bytes = PCM_ARENA_BYTES;
    config
}

/// The master `bytes` (a FLAC) cut to `cut` as interleaved stereo at its own rate, its last
/// `cut.fade` crossfaded (equal power) with what came just before its start, so after its last
/// frame its first follows as the master had it; then brought to `rms`, below [`PEAK`].
fn cut_loop(bytes: &[u8], cut: &Cut, rms: f64) -> Result<(Vec<f32>, u32), String> {
    let recording = Recording::from_flac(bytes)?;
    let rate = recording.rate();
    let channels = recording.channels();
    let left = &channels[0];
    let right = channels.get(1).unwrap_or(left);
    let at = |s: f64| (s * f64::from(rate)).round() as usize;
    let (from, frames, fade) = (at(cut.from), at(cut.seconds), at(cut.fade));
    if fade > from || from + frames > left.len() || fade > frames {
        return Err(format!(
            "a cut from {} s for {} s doesn't fit a master of {} s",
            cut.from,
            cut.seconds,
            recording.seconds()
        ));
    }
    let mut out = Vec::with_capacity(2 * frames);
    for i in 0..frames {
        let mut frame = [left[from + i], right[from + i]];
        if i >= frames - fade {
            let k = i - (frames - fade);
            let t = (k as f64 + 0.5) / fade as f64 * FRAC_PI_2;
            let before = from - fade + k;
            frame = [
                frame[0] * cos(t) + left[before] * sin(t),
                frame[1] * cos(t) + right[before] * sin(t),
            ];
        }
        out.extend(frame);
    }
    let power = out.iter().map(|s| s * s).sum::<f64>() / out.len() as f64;
    let peak = out.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let scale = (rms / power.sqrt().max(1e-9)).min(PEAK / peak.max(1e-9));
    Ok((out.into_iter().map(|s| (s * scale) as f32).collect(), rate))
}

/// A loop at the graph's `rate`, as i16 frames of left and right.
fn at_rate(samples: &[f32], from: u32, rate: u32) -> Vec<i16> {
    engine_audio::resample(samples, 2, from, rate)
        .into_iter()
        .map(engine_audio::sample_to_i16)
        .collect()
}

/// What the game tells the score's director.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MusicEvent {
    /// The vignette began, or began again.
    Start,
    /// The wanderer was hurt.
    Hit,
    /// The giant bows: the stinger on the next bar.
    Bow,
}

/// The bow's id in the director's [`Hit`]s.
const BOW_STINGER: u32 = 0;

/// The score: the cut sections as one piece (a stereo frame a sample pair), a reader and a feeder
/// for each player, and the director.
struct Music {
    director: Director<MusicEvent>,
    players: [MusicId; 2],
    feeders: [MusicFeeder; 2],
    sources: [PieceSource; 2],
}

/// Frames read from the piece a step at most, per player (the sample game's).
const PUMP_FRAMES: usize = 8_192;

impl Music {
    fn new(layout: &Layout, rate: u32) -> Result<Music, String> {
        let named = |e: UnknownName| format!("{e:?}");
        let players = [
            layout.music("score-a").map_err(named)?,
            layout.music("score-b").map_err(named)?,
        ];
        let (calm, from) = cut_loop(CALM_FLAC, &CALM, CALM_RMS)?;
        let calm = at_rate(&calm, from, rate);
        let (tense, from) = cut_loop(TENSE_FLAC, &TENSE, TENSE_RMS)?;
        let tense = at_rate(&tense, from, rate);
        let (calm_end, tense_end) = (calm.len() / 2, (calm.len() + tense.len()) / 2);
        let frames: Arc<[i16]> = calm.into_iter().chain(tense).collect();
        // Into tense on the next bar with a short crossfade, back to calm on the next bar with a
        // long one, both entering as far into the bar as the old one was (the sample game's).
        let score = Score::new(
            vec![
                Section::new("calm", 0, calm_end as u32),
                Section::new("tense", calm_end as u32, tense_end as u32),
            ],
            BPM as f32,
            BEATS_PER_BAR,
            0,
        )
        .rule(
            "calm",
            "tense",
            Transition::new(Quantize::Bar, Fade::Cross(0.8)).enter(Enter::Same),
        )
        .rule(
            "tense",
            "calm",
            Transition::new(Quantize::Bar, Fade::Cross(2.5)).enter(Enter::Same),
        );
        let conductor = Conductor::new(score, players, rate).map_err(|e| format!("{e:?}"))?;
        let mut director =
            Director::new(conductor, players, STEP as f32).map_err(|e| format!("{e:?}"))?;
        let rule = |e: engine_audio::DirectorError| format!("{e:?}");
        director.on(MusicEvent::Start, "calm").map_err(rule)?;
        director.on(MusicEvent::Hit, "tense").map_err(rule)?;
        director
            .when("danger", Condition::Above(0.6), "tense")
            .map_err(rule)?;
        director
            .when("danger", Condition::Below(0.2), "calm")
            .map_err(rule)?;
        director.stinger(MusicEvent::Bow, Quantize::Bar, BOW_STINGER);
        let feeder = |player| MusicFeeder::new(player, 1, layout.music_ring_frames(player, rate));
        let source = PieceSource { frames, at: 0 };
        Ok(Music {
            director,
            players,
            feeders: [feeder(players[0]), feeder(players[1])],
            sources: [source.clone(), source],
        })
    }

    /// One step of the director, carried out through `sender`, the players fed; the stingers due.
    fn step(
        &mut self,
        sender: &mut Sender,
        events: &[MusicEvent],
        danger: f32,
        clock: Clock,
    ) -> Vec<Hit> {
        let cue = self
            .director
            .step(events, &[("danger", danger)], [0.0, 0.0], clock);
        if let Some(plan) = &cue.plan {
            let i = usize::from(plan.feed.player != self.players[0]);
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
}

/// A reader of the score's piece for one player's feeder.
#[derive(Clone, Debug)]
struct PieceSource {
    frames: Arc<[i16]>,
    at: u64,
}

impl MusicSource for PieceSource {
    fn read(&mut self, out: &mut [i16]) -> usize {
        let start = (self.at as usize * 2).min(self.frames.len());
        let n = (out.len() / 2).min((self.frames.len() - start) / 2);
        out[..n * 2].copy_from_slice(&self.frames[start..start + n * 2]);
        self.at += n as u64;
        n
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}

/// The bed on its way into the arena, a share a step, then looping.
enum Bed {
    Loading { samples: Vec<i16>, sent: usize },
    Playing,
}

/// A hash of a step and a salt to 0..1 (splitmix64), for each sound's variation.
fn vary(step: u64, salt: u64) -> f64 {
    let mut z = step
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(salt.wrapping_mul(0xbf58_476d_1ce4_e5b9));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// How a heard sound plays: its patch, gain, how far its rate may stray either way, and whether
/// it is heard less off screen (the beetle's and the giant's are; the wanderer is always near).
fn voicing(sound: Sound) -> (&'static str, f32, f64, bool) {
    match sound {
        Sound::Step => ("step-a", 0.5, 0.15, false),
        Sound::Jump => ("jump", 0.9, 0.06, false),
        Sound::Land => ("land", 1.0, 0.06, false),
        Sound::Click => ("click", 0.3, 0.2, true),
        Sound::Scrape => ("scrape", 0.7, 0.1, true),
        Sound::Breath => ("breath", 0.9, 0.05, true),
        Sound::Groan => ("groan", 1.0, 0.03, true),
        Sound::Hurt => ("hurt", 1.0, 0.05, false),
        Sound::Lose => ("lose", 0.9, 0.0, false),
        Sound::Bow => ("bow", 0.8, 0.0, false),
        Sound::Restart => ("", 0.0, 0.0, false),
    }
}

/// The vignette's sound: the mixer's handle, the effects' patches, the score, the bed.
pub struct Audio {
    sender: Sender,
    rate: u32,
    sfx: BusId,
    ambient: BusId,
    patches: [PatchId; 12],
    snapshots: [SnapshotId; 2],
    music: Option<Music>,
    bed: Option<Bed>,
    clock: Clock,
    started: bool,
}

impl Audio {
    /// The sound for a mixer of [`config`] at the device's `rate`: the effects' patches looked up,
    /// the score cut and readied, the bed cut and its room reserved. What fails is said and left
    /// out; the rest plays.
    pub fn new(mut sender: Sender, rate: u32) -> Result<Audio, String> {
        let layout = config().layout().map_err(|e| format!("{e:?}"))?;
        let named = |e: UnknownName| format!("{e:?}");
        let mut patches = [PatchId(0); 12];
        for (slot, name) in patches.iter_mut().zip(PATCHES) {
            *slot = layout.patch(name).map_err(named)?;
        }
        let music = Music::new(&layout, rate)
            .map_err(|e| eprintln!("bar-test: no score ({e})"))
            .ok();
        let bed = cut_loop(BED_FLAC, &BED, BED_RMS)
            .map(|(samples, from)| at_rate(&samples, from, rate))
            .map_err(|e| eprintln!("bar-test: no forest bed ({e})"))
            .ok()
            .filter(|samples| sender.pcm_reserve(BED_BUFFER, (samples.len() / 2) as u32, 2))
            .map(|samples| Bed::Loading { samples, sent: 0 });
        Ok(Audio {
            sender,
            rate,
            sfx: layout.bus("sfx").map_err(named)?,
            ambient: layout.bus("ambient").map_err(named)?,
            patches,
            snapshots: [
                layout.snapshot("play").map_err(named)?,
                layout.snapshot("night").map_err(named)?,
            ],
            music,
            bed,
            clock: Clock {
                now: 0,
                taken: [0, 0],
            },
            started: false,
        })
    }

    /// The music players, for the report's frames taken.
    pub fn players(&self) -> Option<[MusicId; 2]> {
        self.music.as_ref().map(|m| m.players)
    }

    /// The score's section playing or coming in.
    pub fn section(&self) -> Option<&str> {
        let conductor = self.music.as_ref()?.director.conductor();
        let id = conductor.section()?;
        Some(&conductor.score().sections[usize::from(id.0)].name)
    }

    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// One step: what the vignette heard on step `step`, `camera_x` the view's centre, `danger`
    /// how near the wanderer is to harm (0 to 1).
    pub fn step(&mut self, heard: &[Heard], step: u64, camera_x: f64, danger: f32) {
        self.pump_bed();
        let mut events = Vec::new();
        if !self.started {
            events.push(MusicEvent::Start);
            self.started = true;
        }
        for (n, h) in heard.iter().enumerate() {
            let salt = n as u64 * 31 + h.sound as u64;
            // A third of the beetle's steps go unheard, so its feet keep no even beat.
            if h.sound == Sound::Click && vary(step, salt + 5) < CLICKS_SKIPPED {
                continue;
            }
            match h.sound {
                Sound::Restart => {
                    events.push(MusicEvent::Start);
                    self.snapshot(0, 0.5);
                    continue;
                }
                Sound::Hurt => events.push(MusicEvent::Hit),
                Sound::Bow => {
                    events.push(MusicEvent::Bow);
                    self.snapshot(1, NIGHT_SECONDS);
                    // With the score playing the bow is its stinger, on the next bar.
                    if self.music.is_some() {
                        continue;
                    }
                }
                _ => {}
            }
            self.play(h, step, salt, camera_x, None);
            // A landing shakes the lantern.
            if h.sound == Sound::Land {
                self.play_patch(4, 0.6 * h.strength as f32, h, step, salt + 7, camera_x);
            }
        }
        let clock = self.clock;
        let hits = match &mut self.music {
            Some(music) => music.step(&mut self.sender, &events, danger, clock),
            None => Vec::new(),
        };
        for hit in hits {
            if hit.sound == BOW_STINGER {
                let bow = Heard {
                    sound: Sound::Bow,
                    x: camera_x,
                    strength: 1.0,
                };
                self.play(&bow, step, 11, camera_x, Some(hit.at));
            }
        }
    }

    fn snapshot(&mut self, which: usize, seconds: f32) {
        self.sender.send(
            Command::Snapshot {
                snapshot: self.snapshots[which],
                seconds,
                curve: Ease::Smoothstep,
            },
            None,
        );
    }

    /// Sends what is left of the bed as the queue has room, then readies and loops it.
    fn pump_bed(&mut self) {
        let Some(Bed::Loading { samples, sent }) = &mut self.bed else {
            return;
        };
        if *sent < samples.len() {
            let end = (*sent + BED_SHARE).min(samples.len());
            *sent +=
                self.sender
                    .pcm_write_leaving_room(BED_BUFFER, *sent as u32, &samples[*sent..end]);
        }
        if *sent == samples.len() && self.sender.pcm_ready(BED_BUFFER) {
            self.sender.play(
                Source::PcmLoop { buffer: BED_BUFFER },
                self.ambient,
                Gain::UNITY,
                None,
            );
            self.bed = Some(Bed::Playing);
        }
    }

    /// Plays a heard sound by its voicing, at `at` (a frame) or now.
    fn play(&mut self, h: &Heard, step: u64, salt: u64, camera_x: f64, at: Option<u64>) {
        let (name, gain, _, _) = voicing(h.sound);
        // The footfalls alternate their two patches, by the step's hash.
        let index = if h.sound == Sound::Step && vary(step, salt + 3) < 0.5 {
            1
        } else {
            PATCHES.iter().position(|&p| p == name).unwrap_or(0)
        };
        let gain = gain * h.strength as f32;
        if at.is_some() {
            let source = Source::Patch {
                patch: self.patches[index],
                seed: step,
            };
            self.sender.play(source, self.sfx, Gain::linear(gain), at);
            return;
        }
        self.play_patch(index, gain, h, step, salt, camera_x);
    }

    /// Plays patch `index` for `h`: its rate and gain varied by the step's hash, panned by where it
    /// is on screen, and quieter off screen if its voicing says so.
    fn play_patch(
        &mut self,
        index: usize,
        gain: f32,
        h: &Heard,
        step: u64,
        salt: u64,
        camera_x: f64,
    ) {
        let (_, _, stray, distant) = voicing(h.sound);
        let half = VIEW.0 * 0.5;
        let off = h.x - camera_x;
        let pan = (off / half).clamp(-1.0, 1.0) * 0.6;
        let far = if distant {
            (1.0 - (off.abs() - half).max(0.0) / FAR_FALLOFF).clamp(FAR_FLOOR, 1.0)
        } else {
            1.0
        };
        let gain = gain * far as f32 * (0.85 + 0.3 * vary(step, salt) as f32);
        let source = Source::Patch {
            patch: self.patches[index],
            seed: step.wrapping_mul(16).wrapping_add(salt),
        };
        let voice = self
            .sender
            .play_panned(source, self.sfx, Gain::linear(gain), pan as f32, None);
        if stray > 0.0 {
            let rate = 1.0 + stray * (2.0 * vary(step, salt + 1) - 1.0);
            self.sender.send(
                Command::VoiceRate {
                    voice,
                    rate: rate as f32,
                },
                None,
            );
        }
    }
}
