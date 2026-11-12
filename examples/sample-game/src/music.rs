//! The sample game's score, made in code from the synth kit and rendered at load into PCM
//! through the engine's own graph (3d step 10b; `docs/design/3d-audio-rest.md`, "Step 10, the
//! gate, in parts"; `DECISIONS.md`, "3d's remaining parts, the design questions", Q9).
//!
//! One piece at 100 bpm in A minor, two sections of four bars (my composition):
//!
//! - **calm** (bars 0 to 3): pad chords Am, F, C, G, the bass on beats one and three, a lead in
//!   quarter notes;
//! - **tense** (bars 4 to 7): Am, Am, F, E, the bass in eighths, the lead an octave up.
//!
//! Each section has two stems on one playhead: stem 0, the band; stem 1, the threat layer (a
//! drone and hats under calm, drums under tense), which the music director fades by how close
//! the nearest enemy is. Each section is rendered on its own, so nothing rings over a loop seam.

use engine_audio::{
    AudioConfig, BusDesc, BusId, Command, Enter, Fade, Filter, FilterKind, Gain, Graph, Layer,
    MusicSource, Param, Patch, PatchId, Quantize, Score, Section, Source, Transition, VoiceId,
    Wave,
};
use std::sync::Arc;

pub const BPM: f64 = 100.0;
pub const BEATS_PER_BAR: u32 = 4;
pub const BARS_PER_SECTION: u32 = 4;
/// Stems on each music player: the band and the threat layer.
pub const STEMS: u32 = 2;
pub const THREAT_STEM: u8 = 1;

/// The base pitch every pitched patch is made at; a note plays it at `hz / BASE_HZ`.
const BASE_HZ: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Instrument {
    Pad,
    Bass,
    Lead,
    Drone,
    Kick,
    Snare,
    Hat,
}

const INSTRUMENTS: [Instrument; 7] = [
    Instrument::Pad,
    Instrument::Bass,
    Instrument::Lead,
    Instrument::Drone,
    Instrument::Kick,
    Instrument::Snare,
    Instrument::Hat,
];

fn filter(kind: FilterKind, hz: f32) -> Filter {
    Filter::new(kind, Param::constant(hz), Param::constant(0.7))
}

fn decay(peak: f32, seconds: f32) -> Param {
    Param::constant(peak).exponential_to(0.001, seconds)
}

/// A swell that holds for a bar and lets go before the next.
fn swell(level: f32) -> Param {
    Param::constant(0.0)
        .linear_to(level, 0.08)
        .set(2.1, level)
        .linear_to(0.0, 2.35)
}

fn patch(instrument: Instrument) -> Patch {
    let name = format!("{instrument:?}").to_lowercase();
    let base = Param::constant(BASE_HZ);
    match instrument {
        Instrument::Pad => Patch::new(&name)
            .layer(
                Layer::wave(Wave::Triangle, base.clone())
                    .filter(filter(FilterKind::Lowpass, 1_500.0))
                    .gain(swell(0.08)),
            )
            .layer(
                Layer::wave(Wave::Triangle, Param::constant(BASE_HZ * 1.003))
                    .filter(filter(FilterKind::Lowpass, 1_500.0))
                    .gain(swell(0.05)),
            )
            .seconds(2.36),
        Instrument::Bass => Patch::new(&name)
            .layer(
                Layer::wave(Wave::Saw, base)
                    .filter(filter(FilterKind::Lowpass, 500.0))
                    .gain(decay(0.25, 0.5)),
            )
            .seconds(0.52),
        Instrument::Lead => Patch::new(&name)
            .layer(
                Layer::wave(Wave::Square, base)
                    .filter(filter(FilterKind::Lowpass, 2_200.0))
                    .gain(decay(0.07, 0.45)),
            )
            .seconds(0.47),
        Instrument::Drone => Patch::new(&name)
            .layer(
                Layer::wave(Wave::Saw, base)
                    .filter(filter(FilterKind::Lowpass, 320.0))
                    .gain(swell(0.12)),
            )
            .seconds(2.36),
        Instrument::Kick => Patch::new(&name)
            .layer(
                Layer::wave(
                    Wave::Sine,
                    Param::constant(150.0).exponential_to(45.0, 0.12),
                )
                .gain(decay(0.5, 0.25)),
            )
            .seconds(0.27),
        Instrument::Snare => Patch::new(&name)
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Bandpass, 1_800.0))
                    .gain(decay(0.5, 0.16)),
            )
            .seconds(0.18),
        Instrument::Hat => Patch::new(&name)
            .layer(
                Layer::noise()
                    .filter(filter(FilterKind::Highpass, 7_000.0))
                    .gain(decay(0.12, 0.05)),
            )
            .seconds(0.06),
    }
}

/// A note: when it starts in its section (in beats), what plays it, its MIDI pitch (`None` for
/// an unpitched drum), how loud.
#[derive(Clone, Copy, Debug)]
struct Note {
    beat: f64,
    instrument: Instrument,
    midi: Option<u8>,
    gain: f32,
}

fn hz(midi: u8) -> f64 {
    440.0 * engine_core::math::exp2((f64::from(midi) - 69.0) / 12.0)
}

fn note(beat: f64, instrument: Instrument, midi: u8, gain: f32) -> Note {
    Note {
        beat,
        instrument,
        midi: Some(midi),
        gain,
    }
}

fn drum(beat: f64, instrument: Instrument, gain: f32) -> Note {
    Note {
        beat,
        instrument,
        midi: None,
        gain,
    }
}

// MIDI note numbers.
const A2: u8 = 45;
const C3: u8 = 48;
const E2: u8 = 40;
const F2: u8 = 41;
const G2: u8 = 43;

/// The band and the threat layer of one section.
fn section_notes(tense: bool) -> [Vec<Note>; 2] {
    use Instrument::*;
    // Each bar's chord (root, third, fifth, as MIDI) and the bass root.
    let calm_chords = [
        ([57, 60, 64], A2),
        ([53, 57, 60], F2),
        ([60, 64, 67], C3),
        ([55, 59, 62], G2),
    ];
    let tense_chords = [
        ([57, 60, 64], A2),
        ([57, 60, 64], A2),
        ([53, 57, 60], F2),
        ([52, 56, 59], E2),
    ];
    let calm_lead = [
        [76, 74, 72, 71],
        [72, 69, 72, 74],
        [76, 79, 76, 74],
        [74, 71, 67, 71],
    ];
    let tense_lead = [
        [81, 79, 76, 72],
        [81, 83, 84, 83],
        [77, 76, 72, 69],
        [80, 76, 71, 68],
    ];
    let (chords, lead) = if tense {
        (tense_chords, tense_lead)
    } else {
        (calm_chords, calm_lead)
    };
    let mut band = Vec::new();
    let mut threat = Vec::new();
    for bar in 0..BARS_PER_SECTION as usize {
        let at = (bar as u32 * BEATS_PER_BAR) as f64;
        let (chord, root) = chords[bar];
        for pitch in chord {
            band.push(note(at, Pad, pitch, 1.0));
        }
        let bass_beats: &[f64] = if tense {
            &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5]
        } else {
            &[0.0, 2.0]
        };
        for &b in bass_beats {
            band.push(note(at + b, Bass, root, 1.0));
        }
        for (k, &pitch) in lead[bar].iter().enumerate() {
            band.push(note(at + k as f64, Lead, pitch, 1.0));
        }
        if tense {
            for b in 0..4 {
                threat.push(drum(at + b as f64, Kick, 1.0));
            }
            threat.push(drum(at + 1.0, Snare, 1.0));
            threat.push(drum(at + 3.0, Snare, 1.0));
            for b in 0..8 {
                threat.push(drum(
                    at + b as f64 * 0.5,
                    Hat,
                    if b % 2 == 0 { 1.0 } else { 0.6 },
                ));
            }
        } else {
            threat.push(note(at, Drone, root, 1.0));
            for b in 0..4 {
                threat.push(drum(at + b as f64 + 0.5, Hat, 0.7));
            }
        }
    }
    [band, threat]
}

/// One section's frames at `rate`.
pub fn section_frames(rate: u32) -> u64 {
    let seconds = f64::from(BARS_PER_SECTION * BEATS_PER_BAR) * 60.0 / BPM;
    (seconds * f64::from(rate)).round() as u64
}

/// Renders `notes` for one section through a graph of its own; stereo, interleaved.
fn render(notes: &[Note], rate: u32) -> Result<Vec<f32>, String> {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.patches = INSTRUMENTS.iter().map(|&i| patch(i)).collect();
    let mut graph = Graph::new(&config, rate).map_err(|e| format!("{e:?}"))?;
    let frames = section_frames(rate) as usize;
    let beat_frames = 60.0 / BPM * f64::from(rate);
    let mut timed: Vec<(u64, Note)> = notes
        .iter()
        .map(|n| ((n.beat * beat_frames).round() as u64, *n))
        .collect();
    timed.sort_by_key(|(at, _)| *at);
    let mut out = vec![0.0f32; frames * 2];
    let mut next = 0;
    let mut voice = 1u32;
    let block = engine_audio::BLOCK_FRAMES;
    for start in (0..frames).step_by(block) {
        let end = (start + block).min(frames);
        while next < timed.len() && timed[next].0 < end as u64 {
            let (at, n) = timed[next];
            let index = INSTRUMENTS
                .iter()
                .position(|&i| i == n.instrument)
                .expect("every instrument has a patch");
            let id = VoiceId(voice);
            voice += 1;
            graph.send(
                Command::Play {
                    voice: id,
                    source: Source::Patch {
                        patch: PatchId(index as u16),
                        seed: u64::from(voice),
                    },
                    bus: BusId(0),
                    gain: Gain::linear(n.gain),
                    pan: 0.0,
                },
                Some(at),
            );
            if let Some(midi) = n.midi {
                let rate = (hz(midi) / f64::from(BASE_HZ)) as f32;
                graph.send(Command::VoiceRate { voice: id, rate }, Some(at));
            }
            next += 1;
        }
        graph.render(&mut out[start * 2..end * 2]);
    }
    if graph.stats().invalid > 0 || graph.stats().dropped > 0 {
        return Err(format!(
            "the score's render refused commands: {:?}",
            graph.stats()
        ));
    }
    Ok(out)
}

/// The rendered piece: calm then tense, each frame the two stems' left and right as i16.
#[derive(Clone, Debug)]
pub struct Piece {
    pub frames: Arc<[i16]>,
    pub rate: u32,
}

impl Piece {
    /// Renders the whole piece at `rate` (the device's).
    pub fn render(rate: u32) -> Result<Piece, String> {
        let mut out = Vec::new();
        for tense in [false, true] {
            let [band, threat] = section_notes(tense);
            let (band, threat) = (render(&band, rate)?, render(&threat, rate)?);
            let to_i16 = |s: f32| (s.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
            for f in 0..band.len() / 2 {
                out.extend([
                    to_i16(band[2 * f]),
                    to_i16(band[2 * f + 1]),
                    to_i16(threat[2 * f]),
                    to_i16(threat[2 * f + 1]),
                ]);
            }
        }
        Ok(Piece {
            frames: out.into(),
            rate,
        })
    }

    /// Frames in the piece.
    pub fn len(&self) -> u64 {
        (self.frames.len() / (2 * STEMS as usize)) as u64
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The score: its two sections and the rule each way (the full matrix, Q1): into tense on
    /// the next bar with a short crossfade, back to calm on the next bar with a long one, both
    /// entering at the same place in the bar.
    pub fn score(&self) -> Score {
        let len = section_frames(self.rate) as u32;
        Score::new(
            vec![
                Section::new("calm", 0, len),
                Section::new("tense", len, 2 * len),
            ],
            BPM as f32,
            BEATS_PER_BAR as u8,
            0,
        )
        .rule(
            "calm",
            "tense",
            Transition::new(Quantize::Bar, Fade::Cross(0.6)).enter(Enter::Same),
        )
        .rule(
            "tense",
            "calm",
            Transition::new(Quantize::Bar, Fade::Cross(2.4)).enter(Enter::Same),
        )
    }

    /// A reader of the piece for one player's feeder.
    pub fn source(&self) -> PieceSource {
        PieceSource {
            frames: self.frames.clone(),
            at: 0,
        }
    }
}

/// A [`MusicSource`] over a [`Piece`].
#[derive(Clone, Debug)]
pub struct PieceSource {
    frames: Arc<[i16]>,
    at: u64,
}

impl MusicSource for PieceSource {
    fn read(&mut self, out: &mut [i16]) -> usize {
        let frame = 2 * STEMS as usize;
        let start = (self.at as usize * frame).min(self.frames.len());
        let n = (out.len() / frame).min((self.frames.len() - start) / frame);
        out[..n * frame].copy_from_slice(&self.frames[start..start + n * frame]);
        self.at += n as u64;
        n
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}
