//! The talking sign (3d step 10c; `docs/design/3d-audio-rest.md`, "Step 10, the gate, in
//! parts"; `DECISIONS.md`, "3d's remaining parts, the design questions", Q6 to Q8, and the Nov 13
//! rows "3d part D redesigned: natural voiced lines" and "3d part D, the voice model chosen").
//!
//! A wooden sign stands near the start. Walking up to it opens a dialogue box and reveals its
//! line from the game's line table (`lines.txt`) letter by letter in simulation time
//! (`engine_ui::reveal`). Walking away skips the rest and silences it; coming back speaks it
//! again. How the sign speaks is its [`Delivery`], a design choice:
//!
//! - **[`Delivery::Lines`]** (the sign's): the line's own recording, named by its audio id in the
//!   line table and kept by the owner (`art/masters/voice/`, voiced by Ming-3.0-tts through
//!   audio.cpp; the kept takes in turn, one a visit), plays as the box opens, and the text is paced to it (`Reveal::fitted`) so the
//!   last word appears as it is spoken.
//! - **[`Delivery::Gibberish`]**: babble, a sampled syllable as each syllable is drawn, never the
//!   same twice in a row, pitched by the voice and the phrase and hashed from the line's id; the
//!   syllables are the owner's seven kept sung strips sliced by their cut lists.
//!
//! Sounds are resampled to the device's rate at load and streamed into the graph's PCM arena a
//! few frames a step ([`PcmLoad`]). Every text the box can show (each prefix of the line) is
//! registered at load, as the game's other texts are.

use crate::{Sim, TILE};
use engine_audio::{
    BusId, Command, Delivery, Gain, Mood, PcmId, Sender, Source, Speaker, Tone, VoiceDesc, VoiceId,
    resample, sample_to_i16,
};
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

/// How the sign speaks: its line's recording. `Delivery::Gibberish(voice())` makes it babble.
pub fn sign_delivery() -> Delivery {
    Delivery::Lines
}

/// The kept sung strips and their cut lists, for gibberish.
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

/// The kept recordings of each line with an audio id, by that id: the takes the owner kept on
/// the line's contact sheet, played in turn, one a time the line is spoken (DECISIONS.md,
/// 2026-11-13, "3d part D, the sign's line kept").
const RECORDINGS: &[(&str, &[&[u8]])] = &[(
    "sign-welcome",
    &[
        include_bytes!("../art/masters/voice/sign-welcome-1.wav"),
        include_bytes!("../art/masters/voice/sign-welcome-2.wav"),
        include_bytes!("../art/masters/voice/sign-welcome-3.wav"),
        include_bytes!("../art/masters/voice/sign-welcome-4.wav"),
    ],
)];

/// The kept recordings of the line with audio id `audio`; none if none has been kept.
pub fn recording(audio: &str) -> Option<&'static [&'static [u8]]> {
    RECORDINGS
        .iter()
        .find(|(id, _)| *id == audio)
        .map(|(_, bytes)| *bytes)
}

/// The fades each sliced syllable gets: in over 4 ms, out over 20 ms (as the owner heard them).
const FADE_IN_SECONDS: f64 = 0.004;
const FADE_OUT_SECONDS: f64 = 0.02;

/// The sign's foot, on the floor three tiles right of the start (my placement).
pub const SIGN_AT: (f64, f64) = (6.0 * TILE, 11.0 * TILE);
/// How near the player's centre must come to start the line, and how far to stop it.
pub const TALK_NEAR: f64 = 20.0;
pub const TALK_FAR: f64 = 44.0;

/// The dialogue box's margin from the view's edge, and its text's inset in the box.
const BOX_MARGIN: f64 = 8.0;
/// Where the box's top sits when it is at the top of the view: under the HUD (its 10 px text at
/// y 4).
const BOX_TOP: f64 = 22.0;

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

/// A sound's channels mixed to mono.
fn mono(sound: &Sound) -> Vec<f64> {
    let channels = sound.channels();
    (0..sound.frames())
        .map(|i| channels.iter().map(|c| c[i]).sum::<f64>() / channels.len() as f64)
        .collect()
}

/// A FLAC or WAV file, read.
fn read(bytes: &[u8]) -> Result<Sound, String> {
    if bytes.starts_with(b"fLaC") {
        Sound::from_flac(bytes)
    } else {
        Sound::from_wav(bytes)
    }
}

/// The sign's syllables, sliced at the strips' rate (mono, -1 to 1).
pub fn slices() -> Result<(u32, Vec<Vec<f32>>), String> {
    let mut rate = 0;
    let mut all = Vec::new();
    for (bytes, list) in MASTERS.iter().zip(CUTS) {
        let sound = Sound::from_flac(bytes)?;
        rate = sound.rate();
        let fade_in = (FADE_IN_SECONDS * f64::from(rate)).round() as usize;
        let fade_out = (FADE_OUT_SECONDS * f64::from(rate)).round() as usize;
        all.extend(cuts::slice(
            &mono(&sound),
            &cuts::parse(list)?,
            fade_in,
            fade_out,
        ));
    }
    Ok((rate, all))
}

/// Samples written a step at most (my detail: half a second at 48 kHz, about 750 queue records,
/// so the sign's four takes load in under a second and loading never holds a step up).
const LOAD_BUDGET: usize = 24_000;

/// Mono buffers streamed into the graph's PCM arena a few frames a step.
pub struct PcmLoad {
    /// Each buffer's samples at the device's rate, how many are written, and whether reserved.
    queue: Vec<(PcmId, Vec<i16>, usize, bool)>,
}

impl PcmLoad {
    /// `buffers` (mono, -1 to 1, at `from` Hz) as `PcmId(first)` and up, at the device's `rate`.
    pub fn new(buffers: &[Vec<f32>], from: u32, rate: u32, first: u32) -> PcmLoad {
        let queue = buffers
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let at_rate = resample(s, 1, from, rate);
                let samples = at_rate.iter().map(|&x| sample_to_i16(x)).collect();
                (PcmId(first + i as u32), samples, 0, false)
            })
            .collect();
        PcmLoad { queue }
    }

    pub fn ids(&self) -> Vec<PcmId> {
        self.queue.iter().map(|q| q.0).collect()
    }

    /// Each buffer's length in frames at the device's rate.
    pub fn frames(&self) -> Vec<usize> {
        self.queue.iter().map(|q| q.1.len()).collect()
    }

    /// One step's share of loading. True once every buffer is in.
    pub fn pump(&mut self, sender: &mut Sender) -> bool {
        let mut budget = LOAD_BUDGET;
        for (id, samples, written, reserved) in &mut self.queue {
            if *written == samples.len() && *reserved {
                continue;
            }
            if !*reserved {
                if !sender.pcm_reserve(*id, samples.len() as u32, 1) {
                    return false;
                }
                *reserved = true;
            }
            while *written < samples.len() && budget > 0 {
                let take = (samples.len() - *written).min(budget);
                let n = sender.pcm_write(*id, *written as u32, &samples[*written..*written + take]);
                if n == 0 {
                    return false;
                }
                *written += n;
                budget -= n;
            }
            if *written < samples.len() || !sender.pcm_ready(*id) {
                return false;
            }
        }
        true
    }
}

/// The sounds a delivery needs, loading.
pub enum Loading {
    /// The line's recording.
    Line(PcmLoad),
    /// The syllables.
    Syllables(PcmLoad),
}

impl Loading {
    /// What `delivery` needs for `line` at the device's `rate`, as buffers from `PcmId(0)`;
    /// `None` for a line with no kept recording.
    pub fn new(delivery: Delivery, line: &Line, rate: u32) -> Result<Option<Loading>, String> {
        match delivery {
            Delivery::Lines => {
                let Some(takes) = line.audio.as_deref().and_then(recording) else {
                    return Ok(None);
                };
                // Every take at the first one's rate (they come from one model).
                let mut from = 0;
                let mut buffers = Vec::new();
                for bytes in takes {
                    let sound = read(bytes)?;
                    from = sound.rate();
                    buffers.push(mono(&sound).iter().map(|&s| s as f32).collect());
                }
                Ok(Some(Loading::Line(PcmLoad::new(&buffers, from, rate, 0))))
            }
            Delivery::Gibberish(_) => {
                let (from, slices) = slices()?;
                Ok(Some(Loading::Syllables(PcmLoad::new(
                    &slices, from, rate, 0,
                ))))
            }
        }
    }
}

/// The sign's babble voice (my tuning: a little lower than the strips, a narrow range, a little
/// emphasis), for [`Delivery::Gibberish`].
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
    delivery: Delivery,
    reveal: Option<Reveal>,
    /// The voice bus, once audio runs.
    bus: Option<BusId>,
    /// For lines: each kept take's buffer and length in seconds, once loaded, the take to play
    /// next, and the voice playing one.
    recordings: Vec<(PcmId, f64)>,
    next_take: usize,
    playing: Option<VoiceId>,
    /// For gibberish: the speaker, once the syllables are loaded.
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
    /// The sign, speaking as [`sign_delivery`] says.
    pub fn new() -> Talk {
        Talk::with(sign_delivery())
    }

    pub fn with(delivery: Delivery) -> Talk {
        Talk {
            line: sign_line(),
            delivery,
            reveal: None,
            bus: None,
            recordings: Vec::new(),
            next_take: 0,
            playing: None,
            speaker: None,
            nodes: None,
        }
    }

    pub fn line(&self) -> &Line {
        &self.line
    }

    pub fn delivery(&self) -> Delivery {
        self.delivery
    }

    /// Takes what finished loading: the recording (at `rate`) or the syllables, for `bus`.
    pub fn loaded(&mut self, loading: &Loading, rate: u32, bus: BusId) {
        self.bus = Some(bus);
        match loading {
            Loading::Line(load) => {
                self.recordings = load
                    .ids()
                    .into_iter()
                    .zip(load.frames())
                    .map(|(id, frames)| (id, frames as f64 / f64::from(rate)))
                    .collect();
            }
            Loading::Syllables(load) => self.speaker = Speaker::new(load.ids(), bus),
        }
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
            self.start(now, sender.as_deref_mut());
        } else if self.reveal.is_some() && distance >= TALK_FAR {
            self.stop(sender.as_deref_mut());
        }
        if let (Delivery::Gibberish(voice), Some(reveal), Some(speaker), Some(sender)) =
            (self.delivery, &self.reveal, &mut self.speaker, sender)
        {
            for mark in reveal.in_step(step, dt) {
                let tone = Tone::of(mark.before_pause, mark.question);
                let syllable =
                    voice.syllable(speaker, self.line.key(), mark.index, tone, Mood::CALM);
                let id = sender.next_voice();
                speaker.say(sender, id, syllable, None);
            }
        }
        self.draw(sim, now);
    }

    /// Opens the box: the line paced to its recording, which starts playing; or, babbling or
    /// with nothing loaded yet, revealed at the usual rate.
    fn start(&mut self, now: f64, sender: Option<&mut Sender>) {
        let style = RevealStyle::default();
        let take = (!self.recordings.is_empty())
            .then(|| self.recordings[self.next_take % self.recordings.len()]);
        match (self.delivery, take, self.bus, sender) {
            (Delivery::Lines, Some((buffer, seconds)), Some(bus), Some(sender)) => {
                // The kept takes in turn, so repeat visits don't sound the same.
                self.next_take += 1;
                self.reveal = Some(Reveal::fitted(&self.line.text, style, now, seconds));
                let voice = sender.play(Source::Pcm { buffer }, bus, Gain::linear(1.0), None);
                self.playing = Some(voice);
            }
            _ => {
                self.reveal = Some(Reveal::new(&self.line.text, style, now));
                if let Some(speaker) = &mut self.speaker {
                    speaker.begin_line();
                }
            }
        }
    }

    /// Closes the box and silences what it was saying.
    fn stop(&mut self, sender: Option<&mut Sender>) {
        self.reveal = None;
        let Some(sender) = sender else {
            self.playing = None;
            return;
        };
        if let Some(voice) = self.playing.take() {
            sender.send(Command::Stop { voice }, None);
        }
        if let Some(speaker) = &mut self.speaker {
            speaker.hush(sender);
        }
    }

    fn draw(&mut self, sim: &mut Sim, now: f64) {
        // The box goes where it can't cover the speaker: at the top while the player is in the
        // lower half of the view, else at the bottom (`DECISIONS.md`, "3d signed off").
        let player = sim.player();
        let low = player.pos.1 + player.size.1 / 2.0 >= sim.camera().view_center().1;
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
        let panel_y = if low {
            BOX_TOP
        } else {
            crate::VIEW.1 - crate::draw::PANEL_SIZE.1 - BOX_MARGIN
        };
        scene.teleport(panel, Transform::at(BOX_MARGIN, panel_y));
        scene.teleport(text, Transform::at(2.0 * BOX_MARGIN, panel_y + BOX_MARGIN));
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
