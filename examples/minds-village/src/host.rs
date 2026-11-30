//! The showcase in a window or a page. It opens on the village's map: the arrow keys or WASD
//! walk the player, a click walks it or opens a villager's mind, E opens or shuts a door, Tab
//! shows the plan, and the buttons take a click or a tap.
//!
//! With a stage to stop at ([`VillageGame::scripted_on_map`], `?map_stage=<n>` in a page's
//! address) the game plays the map's script to that stage by itself, many steps a frame, and holds
//! there with live input ignored. The web stills are taken that way, so they show the moments
//! the native stills do.

use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Target;
use engine_render::scene::Scene;

use crate::gatherings_script::GATHERINGS_STAGES;
use crate::map_script::{self, MAP_STAGES, MapStage};
use crate::plan::VIEWPORT;
use crate::routines_script::ROUTINES_STAGES;
use crate::show::{Action, CLEAR, Showcase, Texts, bind_map_keys, load};
use crate::sim::STEP_HZ;

/// The seed the window's village starts from.
pub const SEED: u64 = 1;

/// How many of the script's steps a scripted game plays in one of its own.
const BURST: u64 = 240;

/// Where a scripted game is in the script.
struct Script {
    /// The script's stages: the map's, or the routines demo's.
    list: &'static [MapStage],
    /// How many stages it plays before it holds.
    stages: usize,
    /// The stage it is in, counting from 0.
    stage: usize,
    /// Whether that stage's acts are done.
    begun: bool,
    /// The steps of that stage still to play.
    left: u64,
    /// Whether the picture was settled once the script was done.
    settled: bool,
    /// The part of the stage it is in, and the keys it holds. (The plan's script was retired on
    /// Nov 18, `DECISIONS.md`, "routines build 2".)
    on_map: (usize, ActionMap<Action>),
}

/// The steps the page's game has run, for the driver that takes the web stills.
#[cfg(target_arch = "wasm32")]
static STEPS_RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct VillageGame {
    showcase: Showcase,
    script: Option<Script>,
    /// The texts each draw found new or changed, until the renderer is there to take them.
    waiting: Vec<Texts>,
}

impl VillageGame {
    /// The game a person plays: the village on its maps, walked by the player, the plan on Tab
    /// (the walkable village, map build 8).
    pub fn new(seed: u64) -> VillageGame {
        VillageGame {
            showcase: Showcase::on_maps(seed),
            script: None,
            waiting: Vec::new(),
        }
    }

    /// A game that plays the map's script (the walkable village, map build 8) to its stage
    /// `stages` on the village's maps and then holds: `scripted_on_map(seed, 3)` ends where the
    /// map's third still is taken. More stages than the script has is its last.
    pub fn scripted_on_map(seed: u64, stages: usize) -> VillageGame {
        VillageGame::scripted(seed, &MAP_STAGES, stages)
    }

    /// A game that plays the routines demo's script (`DECISIONS.md`, Nov 18, "A demo script of
    /// its own") to its stage `stages` and then holds, as [`scripted_on_map`] does the map's.
    ///
    /// [`scripted_on_map`]: VillageGame::scripted_on_map
    pub fn scripted_routines(seed: u64, stages: usize) -> VillageGame {
        VillageGame::scripted(seed, &ROUTINES_STAGES, stages)
    }

    /// A game that plays build 8's demo script (`DECISIONS.md`, Nov 19, "build 8's demo
    /// document") to its stage `stages` and then holds, as [`scripted_on_map`] does the map's.
    ///
    /// [`scripted_on_map`]: VillageGame::scripted_on_map
    pub fn scripted_gatherings(seed: u64, stages: usize) -> VillageGame {
        VillageGame::scripted(seed, &GATHERINGS_STAGES, stages)
    }

    fn scripted(seed: u64, list: &'static [MapStage], stages: usize) -> VillageGame {
        VillageGame {
            script: Some(Script {
                list,
                stages: stages.min(list.len()),
                stage: 0,
                begun: false,
                left: 0,
                settled: false,
                on_map: (0, map_script::keys()),
            }),
            showcase: Showcase::on_maps(seed),
            waiting: Vec::new(),
        }
    }

    /// How many stages a scripted game plays. Nothing for a game that isn't scripted.
    pub fn stage(&self) -> Option<usize> {
        self.script.as_ref().map(|script| script.stages)
    }

    /// Whether a scripted game has played its stages and stopped.
    pub fn held(&self) -> bool {
        self.script
            .as_ref()
            .is_some_and(|script| script.stage >= script.stages)
    }

    /// How many steps the village has run.
    pub fn steps_run(&self) -> u64 {
        self.showcase.village().steps()
    }

    /// Plays up to [`BURST`] of the script's steps.
    fn play(&mut self) {
        let Some(script) = &mut self.script else {
            return;
        };
        let mut budget = BURST;
        // The map's script: each stage's parts in turn, each its acts and then its steps, with
        // the keys it holds.
        {
            let (part, keys) = &mut script.on_map;
            while budget > 0 && script.stage < script.stages {
                let parts = script.list[script.stage].parts;
                let Some(now) = parts.get(*part) else {
                    script.stage += 1;
                    *part = 0;
                    continue;
                };
                if !script.begun {
                    for &act in now.acts {
                        map_script::perform(&mut self.showcase, keys, act);
                    }
                    script.begun = true;
                    script.left = now.steps;
                }
                let run = budget.min(script.left);
                for _ in 0..run {
                    self.showcase.step(&keys.take_step());
                }
                script.left -= run;
                budget -= run;
                if script.left == 0 {
                    *part += 1;
                    script.begun = false;
                }
            }
        }
        // Held from here on: draw every figure where it is, not part of the way through the
        // last step.
        if script.stage >= script.stages && !script.settled {
            script.settled = true;
            self.showcase.settle_picture();
        }
    }

    pub fn showcase(&self) -> &Showcase {
        &self.showcase
    }
}

impl Default for VillageGame {
    fn default() -> VillageGame {
        VillageGame::new(SEED)
    }
}

impl Game for VillageGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "AgenticEngine: Living Minds Phase 0, Fear at the mill".into(),
            rate_hz: STEP_HZ,
            max_frame_ns: 250_000_000,
            max_steps: 2,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 2.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        if self.script.is_none() {
            bind_map_keys(map);
            return;
        }
        for (action, key) in [
            (Action::Up, Key::ArrowUp),
            (Action::Down, Key::ArrowDown),
            (Action::Left, Key::ArrowLeft),
            (Action::Right, Key::ArrowRight),
            (Action::Confirm, Key::Enter),
            (Action::Confirm, Key::Space),
            (Action::Back, Key::Escape),
        ] {
            map.bind_button(action, Button::Key(key));
        }
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        if self.script.is_some() {
            // The script is the only hand on a scripted game.
            self.play();
        } else {
            self.showcase.step(input);
        }
        #[cfg(target_arch = "wasm32")]
        STEPS_RUN.store(self.steps_run(), std::sync::atomic::Ordering::Relaxed);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        let texts = self.showcase.sync();
        if !texts.set.is_empty() || !texts.removed.is_empty() {
            self.waiting.push(texts);
        }
        // A held game steps no more, so nothing would finish a move the sync just made.
        if self.held() {
            self.showcase.rest();
        }
    }

    fn scene(&self) -> Option<&Scene> {
        Some(self.showcase.scene())
    }

    fn clear_color(&self) -> Color {
        CLEAR
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("minds-village: could not load: {error}");
        }
    }

    fn render(&mut self, graphics: &mut Graphics, _target: &Target) -> bool {
        // In the order they were found, so a text set and later removed ends up removed.
        for texts in self.waiting.drain(..) {
            if let Err(error) = texts.apply(graphics.renderer) {
                eprintln!("minds-village: {error}");
            }
        }
        false
    }

    fn focus_changed(&mut self, _focused: bool) {}
}

/// The web build's entry point: runs the showcase in a canvas appended to the page. With
/// `?map_stage=<n>` in the page's address it plays the map's script's first `n` stages and holds
/// there, for the web stills.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    engine_host::web_threads::install();
    let query = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    let number = |key: &str| {
        query
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix(key))
            .and_then(|number| number.parse::<usize>().ok())
    };
    // The map's script with `?map_stage=<n>` (map build 8), the routines demo's with
    // `?routines_stage=<n>`, and build 8's demo's with `?gatherings_stage=<n>`.
    let game = match (
        number("map_stage="),
        number("routines_stage="),
        number("gatherings_stage="),
    ) {
        (Some(stages), _, _) => VillageGame::scripted_on_map(SEED, stages),
        (None, Some(stages), _) => VillageGame::scripted_routines(SEED, stages),
        (None, None, Some(stages)) => VillageGame::scripted_gatherings(SEED, stages),
        (None, None, None) => VillageGame::default(),
    };
    if let Err(error) = engine_host::run(game) {
        web_sys::console::error_1(&error.into());
    }
}

/// How many steps the page's village has run.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn steps_run() -> f64 {
    STEPS_RUN.load(std::sync::atomic::Ordering::Relaxed) as f64
}
