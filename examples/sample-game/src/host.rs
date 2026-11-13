//! The sample game in the window host: natively and in the browser, drawn by [`crate::draw`].
//! Sounds and scene changes are logged (stdout natively, the console on the web), and each
//! sound plays its patch once the host's audio has started (3d step 10a, [`crate::audio`]).
//! Losing focus during play pauses it, as Meat Grinder does.

use crate::audio::{self, Music, MusicEvent, Sfx};
use crate::talk::{Loading, Talk};
use crate::{Action, Sc, Sim, Sound, VIEW, bind};
use engine_audio::{Clock, Gain, Report, Sender};
use engine_host::{AudioInfo, AudioSetup, Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use std::sync::atomic::{AtomicU64, Ordering};

/// Steps the game has run, for a page's driver to wait on.
pub static STEPS_RUN: AtomicU64 = AtomicU64::new(0);

pub struct SampleGame {
    sim: Sim,
    echo: bool,
    log: Vec<String>,
    last_scene: Option<Sc>,
    /// The scripted playthrough and the step to hold at, for the web stills (ECS Phase 6's
    /// showcase); `None` plays from live input.
    script: Option<(Vec<InputFrame<Action>>, usize)>,
    /// Steps this game has run; the script is indexed by it.
    steps: usize,
    /// The audio commands' sender and the sound events' patches, once audio has started.
    audio: Option<(Sender, Sfx)>,
    /// The score and its director, once audio has started (3d step 10b).
    music: Option<Music>,
    /// The audio clock from the last report.
    clock: Clock,
    /// Whether the director has been told play began; a scene that began before the audio
    /// started is told when the music is ready.
    told_start: bool,
    /// The talking sign (3d step 10c), and its voice while it loads (with the device's rate
    /// and the voice bus).
    talk: Talk,
    loading: Option<(Loading, u32, engine_audio::BusId)>,
}

impl SampleGame {
    /// The game, printing its log.
    pub fn new() -> Self {
        SampleGame {
            echo: true,
            ..Self::quiet()
        }
    }

    /// The game, only keeping its log (for tests).
    pub fn quiet() -> Self {
        SampleGame {
            sim: Sim::new(),
            echo: false,
            log: Vec::new(),
            last_scene: None,
            script: None,
            steps: 0,
            audio: None,
            music: None,
            clock: Clock {
                now: 0,
                taken: [0, 0],
            },
            told_start: false,
            talk: Talk::new(),
            loading: None,
        }
    }

    /// The talking sign's step: its voice loading, then the line revealed and spoken.
    fn step_talk(&mut self) {
        if let (Some((loading, rate, bus)), Some((sender, _))) =
            (&mut self.loading, &mut self.audio)
        {
            let done = match loading {
                Loading::Line(load) | Loading::Syllables(load) => load.pump(sender),
            };
            if done {
                self.talk.loaded(loading, *rate, *bus);
                self.loading = None;
                self.say("audio: the sign's voice is loaded".into());
            }
        }
        let dt = 1.0 / f64::from(self.config().rate_hz);
        let sender = self.audio.as_mut().map(|(sender, _)| sender);
        let was = self.talk.talking();
        self.talk.step(&mut self.sim, self.steps as u64, dt, sender);
        if self.talk.talking() != was {
            let said = if was { "stops" } else { "starts" };
            self.say(format!("sign {said} talking"));
        }
    }

    /// The music director's step: `cues` from this step, and the nearest enemy's distance.
    fn step_music(&mut self, mut cues: Vec<MusicEvent>) {
        if self.music.is_some() {
            if cues.contains(&MusicEvent::Start) {
                self.told_start = true;
            } else if !self.told_start && self.sim.top_scene() == Some(Sc::Play) {
                cues.push(MusicEvent::Start);
                self.told_start = true;
            }
        }
        let (Some(music), Some((sender, _))) = (&mut self.music, &mut self.audio) else {
            return;
        };
        let player = self.sim.player().pos;
        let distance = self
            .sim
            .enemies()
            .iter()
            .map(|(_, (x, y))| {
                let (dx, dy) = (x - player.0, y - player.1);
                (dx * dx + dy * dy).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        let distance = if distance.is_finite() {
            distance as f32
        } else {
            audio::FAR
        };
        let before = music.section().map(str::to_string);
        let hits = music.step(sender, &cues, distance, self.clock);
        let after = music.section().map(str::to_string);
        if after != before {
            let at = self.clock.now;
            self.say(format!(
                "music {} (asked at frame {at})",
                after.unwrap_or_default()
            ));
        }
        let Some((sender, sfx)) = &mut self.audio else {
            return;
        };
        for hit in hits {
            if hit.sound == audio::WIN_STINGER {
                let source = sfx.source(Sound::Win, self.steps as u64);
                sender.play(source, sfx.bus(), Gain::linear(1.0), Some(hit.at));
            }
        }
    }

    /// The scripted playthrough, held at step `stop`, live input ignored.
    pub fn scripted(stop: usize) -> Self {
        SampleGame {
            script: Some((Sim::scripted_frames(), stop)),
            ..Self::quiet()
        }
    }

    /// Steps this game has run.
    pub fn steps(&self) -> usize {
        self.steps
    }

    pub fn sim(&self) -> &Sim {
        &self.sim
    }

    pub fn log(&self) -> &[String] {
        &self.log
    }

    fn say(&mut self, line: String) {
        if self.echo {
            #[cfg(not(target_arch = "wasm32"))]
            println!("{line}");
            #[cfg(target_arch = "wasm32")]
            web_sys::console::log_1(&line.as_str().into());
        }
        self.log.push(line);
    }
}

impl Default for SampleGame {
    fn default() -> Self {
        Self::new()
    }
}

impl Game for SampleGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine sample game".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: VIEW.0,
                height: VIEW.1,
                max_scale: 6.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        bind(map);
    }

    fn audio(&self) -> Option<AudioSetup> {
        Some(AudioSetup::new(audio::config()))
    }

    fn audio_started(&mut self, sender: Sender, info: AudioInfo) {
        let layout = match audio::config().layout() {
            Ok(layout) => layout,
            Err(e) => {
                self.say(format!("audio: no mixer ({e:?})"));
                return;
            }
        };
        match Sfx::new(&layout) {
            Ok(sfx) => self.audio = Some((sender, sfx)),
            Err(e) => self.say(format!("audio: no sound effects ({e:?})")),
        }
        // The score renders at the device's rate (48 kHz if the host didn't say).
        let rate = info.sample_rate.unwrap_or(48_000);
        let step = 1.0 / self.config().rate_hz as f32;
        match Music::new(&layout, rate, step) {
            Ok(music) => self.music = Some(music),
            Err(e) => self.say(format!("audio: no music ({e})")),
        }
        let voice_bus = layout.bus("voice").map_err(|e| format!("{e:?}"));
        let loading = voice_bus.and_then(|bus| {
            Loading::new(self.talk.delivery(), self.talk.line(), rate).map(|l| (l, bus))
        });
        match loading {
            Ok((Some(loading), bus)) => self.loading = Some((loading, rate, bus)),
            Ok((None, _)) => self.say("audio: the sign's line has no kept recording yet".into()),
            Err(e) => self.say(format!("audio: the sign has no voice ({e})")),
        }
    }

    fn audio_report(&mut self, report: &Report) {
        if let Some(music) = &self.music {
            let [a, b] = music.players();
            self.clock = Clock {
                now: report.frame,
                taken: [report.taken(a), report.taken(b)],
            };
        }
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        match &self.script {
            Some((frames, stop)) => {
                let hold = (*stop).min(frames.len());
                if self.steps >= hold {
                    return;
                }
                self.sim.step(&frames[self.steps]);
                if self.steps + 1 == hold {
                    // Held from here, the page draws at whatever alpha its clock gives: settle
                    // so each draws this step, as the native stills do (alpha 1).
                    self.sim.settle_render();
                }
            }
            None => self.sim.step(input),
        }
        self.steps += 1;
        STEPS_RUN.fetch_add(1, Ordering::Relaxed);
        let mut cues = Vec::new();
        for sound in self.sim.drain_sounds() {
            match sound {
                Sound::Hit => cues.push(MusicEvent::Hit),
                Sound::Win => cues.push(MusicEvent::Win),
                _ => {}
            }
            // With the score playing, the win jingle is its stinger, on the next bar.
            let stinger = sound == Sound::Win && self.music.is_some();
            if let Some((sender, sfx)) = &mut self.audio
                && !stinger
            {
                // Seeded by the step, so a replay makes the same noise.
                let source = sfx.source(sound, self.steps as u64);
                sender.play(source, sfx.bus(), Gain::linear(1.0), None);
            }
            self.say(format!("sound {sound:?}"));
        }
        let scene = self.sim.top_scene();
        if scene != self.last_scene {
            if scene == Some(Sc::Play) && self.last_scene != Some(Sc::Paused) {
                cues.push(MusicEvent::Start);
            }
            self.last_scene = scene;
            self.say(format!("scene {scene:?}"));
        }
        self.step_music(cues);
        self.step_talk();
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&engine_render::scene::Scene> {
        Some(&self.sim.render().scene)
    }

    fn clear_color(&self) -> engine_render::color::Color {
        crate::draw::CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = crate::draw::load(graphics.gpu, graphics.renderer) {
            self.say(format!("could not load the game's graphics: {error}"));
        }
    }

    fn focus_changed(&mut self, focused: bool) {
        if !focused && self.script.is_none() && self.sim.top_scene() == Some(Sc::Play) {
            self.sim.push_scene(Sc::Paused);
            self.say("paused: focus lost".into());
        }
    }
}

/// The web build's entry point: runs the game in a canvas appended to the page. With `?stop=<step>`
/// in the page's address it plays the scripted playthrough to that step and holds there, for the
/// web stills.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    engine_host::web_threads::install();
    let stop = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|query| {
            query
                .trim_start_matches('?')
                .split('&')
                .find_map(|pair| pair.strip_prefix("stop="))
                .and_then(|n| n.parse::<usize>().ok())
        });
    let game = match stop {
        Some(stop) => SampleGame::scripted(stop),
        None => SampleGame::new(),
    };
    if let Err(error) = engine_host::run(game) {
        web_sys::console::error_1(&error.into());
    }
}

/// How many steps the game has run.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(Ordering::Relaxed) as f64
}
