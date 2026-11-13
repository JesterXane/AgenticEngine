//! The talking sign (3d step 10c; `docs/design/3d-audio-rest.md`, "Step 10, the gate, in
//! parts"; `DECISIONS.md`, "3d's remaining parts, the design questions", Q5 to Q8, and "3d step
//! 9, the sign's syllables approved").
//!
//! A wooden sign stands near the start. Walking up to it reveals its line from the game's line
//! table (`lines.txt`) in a dialogue box, letter by letter in simulation time
//! (`engine_ui::reveal`), and each syllable is spoken as its letter is drawn: one of the sign's
//! sampled syllables, never the same twice in a row, pitched by its voice and the phrase
//! (`engine_audio::VoiceDesc`), hashed from the line's id so the line always sounds the same.
//! Walking away skips the rest and hushes it; coming back speaks it again.
//!
//! The syllables are the owner's seven kept takes (`art/masters/voice/`), each sliced by its cut
//! list (`art/cuts/`) at load, resampled to the device's rate and streamed into the graph's PCM
//! arena a few a step ([`Syllables`]). Every text the box can show (each prefix of the line) is
//! registered at load, as the game's other texts are.

use crate::{Sim, TILE};
use engine_audio::{BusId, Mood, PcmId, Sender, Speaker, Tone, VoiceDesc, resample, sample_to_i16};
use engine_audio_decode::{cuts, wav::Sound};
use engine_render::color::Color;
use engine_render::renderer::Renderer;
use engine_render::scene::{NodeId, Pass, TextId, Visual};
use engine_render::text::{Outline, TextSpec};
use engine_render::transform::Transform;
use engine_ui::lines::{Line, LineTable};
use engine_ui::reveal::{Reveal, RevealStyle};

/// The game's line table.
pub const LINES: &str = include_str!("../lines.txt");
/// The sign's line in it.
pub const SIGN_LINE: &str = "sign.welcome";

/// The kept takes and their cut lists, in order.
const MASTERS: [&[u8]; 7] = [
    include_bytes!("../art/masters/voice/sign-voice-1.flac"),
    include_bytes!("../art/masters/voice/sign-voice-2.flac"),
    include_bytes!("../art/masters/voice/sign-voice-3.flac"),
    include_bytes!("../art/masters/voice/sign-voice-4.flac"),
    include_bytes!("../art/masters/voice/sign-voice-5.flac"),
    include_bytes!("../art/masters/voice/sign-voice-6.flac"),
    include_bytes!("../art/masters/voice/sign-voice-7.flac"),
];
const CUTS: [&str; 7] = [
    include_str!("../art/cuts/sign-voice-1.cuts"),
    include_str!("../art/cuts/sign-voice-2.cuts"),
    include_str!("../art/cuts/sign-voice-3.cuts"),
    include_str!("../art/cuts/sign-voice-4.cuts"),
    include_str!("../art/cuts/sign-voice-5.cuts"),
    include_str!("../art/cuts/sign-voice-6.cuts"),
    include_str!("../art/cuts/sign-voice-7.cuts"),
];

/// The fades each sliced syllable gets: in over 4 ms, out over 20 ms (as the owner heard them).
const FADE_IN_SECONDS: f64 = 0.004;
const FADE_OUT_SECONDS: f64 = 0.02;

/// The sign's foot, on the floor three tiles right of the start (my placement).
pub const SIGN_AT: (f64, f64) = (6.0 * TILE, 11.0 * TILE);
/// How near the player's centre must come to start the line, and how far to stop it.
pub const TALK_NEAR: f64 = 20.0;
pub const TALK_FAR: f64 = 44.0;

/// The dialogue texts' ids: `DIALOGUE_TEXT + n` shows the line's first `n` chars.
pub const DIALOGUE_TEXT: u32 = 1_000;

/// The sign's line from the table.
pub fn sign_line() -> Line {
    LineTable::parse(LINES)
        .expect("the line table parses")
        .get(SIGN_LINE)
        .expect("the sign has a line")
        .clone()
}

/// The dialogue box's text for the first `n` chars: white, outlined, wrapped across the box.
fn dialogue(string: &str) -> TextSpec {
    let mut spec = TextSpec::new(crate::draw::FONT, string, 9.0);
    spec.max_width = Some(crate::VIEW.0 as f32 - 32.0);
    spec.outline = Some(Outline {
        width: 0.6,
        color: Color::srgb8(10, 10, 20, 255),
    });
    spec
}

/// Registers every text the box can show: each prefix of the sign's line.
pub fn load_texts(renderer: &mut Renderer) -> Result<(), String> {
    let line = sign_line();
    let chars: Vec<char> = line.text.chars().collect();
    for n in 0..=chars.len() {
        let prefix: String = chars[..n].iter().collect();
        renderer.set_text(TextId(DIALOGUE_TEXT + n as u32), dialogue(&prefix))?;
    }
    Ok(())
}

/// The sign's syllables, sliced at the masters' rate (mono, -1 to 1).
pub fn slices() -> Result<(u32, Vec<Vec<f32>>), String> {
    let mut rate = 0;
    let mut all = Vec::new();
    for (bytes, list) in MASTERS.iter().zip(CUTS) {
        let sound = Sound::from_flac(bytes)?;
        rate = sound.rate();
        let channels = sound.channels();
        let mono: Vec<f64> = (0..sound.frames())
            .map(|i| channels.iter().map(|c| c[i]).sum::<f64>() / channels.len() as f64)
            .collect();
        let fade_in = (FADE_IN_SECONDS * f64::from(rate)).round() as usize;
        let fade_out = (FADE_OUT_SECONDS * f64::from(rate)).round() as usize;
        all.extend(cuts::slice(&mono, &cuts::parse(list)?, fade_in, fade_out));
    }
    Ok((rate, all))
}

/// Streams the syllables into the graph's PCM arena, a few frames a step, then gives the
/// speaker.
pub struct Syllables {
    /// Each buffer's samples at the device's rate, and how many have been written.
    queue: Vec<(PcmId, Vec<i16>, usize, bool)>,
    bus: BusId,
}

/// Samples written a step at most (my detail: about a twentieth of a second of syllables at
/// 48 kHz, so loading never holds a step up).
const LOAD_BUDGET: usize = 2_400;

impl Syllables {
    /// The sign's syllables for a device at `rate`, as buffers `PcmId(first)` and up, for the
    /// voice bus `bus`.
    pub fn new(rate: u32, first: u32, bus: BusId) -> Result<Syllables, String> {
        let (from, slices) = slices()?;
        let queue = slices
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let at_rate = resample(s, 1, from, rate);
                let samples = at_rate.iter().map(|&x| sample_to_i16(x)).collect();
                (PcmId(first + i as u32), samples, 0, false)
            })
            .collect();
        Ok(Syllables { queue, bus })
    }

    /// One step's share of loading. Returns the speaker once every syllable is in.
    pub fn pump(&mut self, sender: &mut Sender) -> Option<Speaker> {
        let mut budget = LOAD_BUDGET;
        for (id, samples, written, reserved) in &mut self.queue {
            if *written == samples.len() && *reserved {
                continue;
            }
            if !*reserved {
                if !sender.pcm_reserve(*id, samples.len() as u32, 1) {
                    return None;
                }
                *reserved = true;
            }
            while *written < samples.len() && budget > 0 {
                let take = (samples.len() - *written).min(budget);
                let n = sender.pcm_write(*id, *written as u32, &samples[*written..*written + take]);
                if n == 0 {
                    return None;
                }
                *written += n;
                budget -= n;
            }
            if *written < samples.len() || !sender.pcm_ready(*id) {
                return None;
            }
        }
        Speaker::new(self.queue.iter().map(|q| q.0).collect(), self.bus)
    }
}

/// The sign's voice (my tuning: a little lower than the recordings, a narrow range, a little
/// emphasis).
pub fn voice() -> VoiceDesc {
    VoiceDesc {
        pitch: 0.95,
        range: 1.5,
        emphasis: 0.15,
        ..VoiceDesc::default()
    }
}

/// The talking sign's state (see the module's notes).
pub struct Talk {
    line: Line,
    voice: VoiceDesc,
    reveal: Option<Reveal>,
    speaker: Option<Speaker>,
    /// The sign, the box behind the text and the text, once made.
    nodes: Option<[NodeId; 3]>,
}

impl Default for Talk {
    fn default() -> Talk {
        Talk::new()
    }
}

impl Talk {
    pub fn new() -> Talk {
        Talk {
            line: sign_line(),
            voice: voice(),
            reveal: None,
            speaker: None,
            nodes: None,
        }
    }

    /// Gives the sign its voice, once the syllables are loaded.
    pub fn set_speaker(&mut self, speaker: Speaker) {
        self.speaker = Some(speaker);
    }

    /// Whether the line is showing.
    pub fn talking(&self) -> bool {
        self.reveal.is_some()
    }

    /// One step `step` of `dt` seconds: starts, reveals, speaks (through `sender`, if audio
    /// runs) and draws the line.
    pub fn step(&mut self, sim: &mut Sim, step: u64, dt: f64, mut sender: Option<&mut Sender>) {
        let player = sim.player();
        let centre = (
            player.pos.0 + player.size.0 / 2.0,
            player.pos.1 + player.size.1 / 2.0,
        );
        let sign = (SIGN_AT.0 + TILE / 2.0, SIGN_AT.1 - TILE / 2.0);
        let (dx, dy) = (centre.0 - sign.0, centre.1 - sign.1);
        let distance = (dx * dx + dy * dy).sqrt();
        let now = step as f64 * dt;
        if self.reveal.is_none() && distance <= TALK_NEAR {
            self.reveal = Some(Reveal::new(&self.line.text, RevealStyle::default(), now));
            if let Some(speaker) = &mut self.speaker {
                speaker.begin_line();
            }
        } else if self.reveal.is_some() && distance >= TALK_FAR {
            self.reveal = None;
            if let (Some(speaker), Some(sender)) = (&mut self.speaker, sender.as_deref_mut()) {
                speaker.hush(sender);
            }
        }
        if let (Some(reveal), Some(speaker), Some(sender)) =
            (&self.reveal, &mut self.speaker, sender)
        {
            for mark in reveal.in_step(step, dt) {
                let tone = Tone::of(mark.before_pause, mark.question);
                let syllable =
                    self.voice
                        .syllable(speaker, self.line.key(), mark.index, tone, Mood::CALM);
                let voice = sender.next_voice();
                speaker.say(sender, voice, syllable, None);
            }
        }
        self.draw(sim, now);
    }

    fn draw(&mut self, sim: &mut Sim, now: f64) {
        let scene = &mut sim.render_mut().scene;
        let [_, panel, text] = *self.nodes.get_or_insert_with(|| {
            let sign = scene.add(
                Pass::World,
                None,
                crate::draw::SPARKS,
                crate::draw::mesh(crate::draw::SIGN_MESH),
                Transform::at(SIGN_AT.0, SIGN_AT.1 - crate::draw::SIGN_SIZE.1),
            );
            let panel = scene.add(
                Pass::Screen,
                None,
                2,
                crate::draw::mesh(crate::draw::PANEL_MESH),
                Transform::at(8.0, crate::VIEW.1 - crate::draw::PANEL_SIZE.1 - 8.0),
            );
            let text = scene.add(
                Pass::Screen,
                None,
                3,
                Visual::Text {
                    text: TextId(DIALOGUE_TEXT),
                    tint: Color::WHITE,
                },
                Transform::at(16.0, crate::VIEW.1 - crate::draw::PANEL_SIZE.1),
            );
            [sign, panel, text]
        });
        let shown = self.reveal.as_ref().map(|r| r.shown(now));
        scene.set_visible(panel, shown.is_some());
        scene.set_visible(text, shown.is_some());
        if let Some(n) = shown {
            scene.set_visual(
                text,
                Visual::Text {
                    text: TextId(DIALOGUE_TEXT + n as u32),
                    tint: Color::WHITE,
                },
            );
        }
    }
}
