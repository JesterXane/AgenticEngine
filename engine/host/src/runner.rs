//! The loop's logic, without a window: clock, pacer, input, fit and focus.

use crate::game::{Config, Game};
use engine_audio::AudioState;
#[cfg(not(target_arch = "wasm32"))]
use engine_audio::Report;
use engine_platform::input::{ActionMap, InputEvent};
use engine_platform::timing::{Clock, FixedStep, Frame, Pacer};
use engine_platform::viewport::{SafeArea, Viewport, fit};

/// Runs a game: each frame reads the clock, runs the due steps with the game's input, then
/// draws. The window hosts feed it events, sizes and focus.
pub struct Runner<G: Game, C: Clock> {
    game: G,
    clock: C,
    config: Config,
    map: ActionMap<G::Action>,
    pacer: Pacer,
    viewport: Viewport,
    surface: (u32, u32),
    safe_area: SafeArea,
    /// The window's scale factor (device pixels per point), once the host has reported it.
    scale_factor: Option<f64>,
    focused: bool,
    /// The game's audio output, once started (native only, for now).
    #[cfg(not(target_arch = "wasm32"))]
    audio: Option<crate::audio_native::NativeOutput>,
    /// Whether audio was started (or refused), so it starts once.
    #[cfg(not(target_arch = "wasm32"))]
    audio_tried: bool,
    /// The last audio state reported to the game.
    audio_state: Option<AudioState>,
    /// The report back from the audio thread, kept so reading it each frame doesn't allocate.
    #[cfg(not(target_arch = "wasm32"))]
    audio_report: Report,
    /// The debug keys (track A): F3's overlay, F4's pause, F5's steps and F6's speed.
    #[cfg(feature = "debug-view")]
    debug: crate::debug_keys::DebugKeys,
}

impl<G: Game, C: Clock> Runner<G, C> {
    pub fn new(game: G, clock: C, surface_width: u32, surface_height: u32) -> Self {
        let config = game.config();
        let mut map = ActionMap::new();
        game.bind(&mut map);
        let pacer = Pacer::new(FixedStep::new(
            config.rate_hz,
            config.max_frame_ns,
            config.max_steps,
        ));
        let viewport = fit(config.fit, surface_width, surface_height);
        Runner {
            game,
            clock,
            config,
            map,
            pacer,
            viewport,
            surface: (surface_width, surface_height),
            safe_area: SafeArea::ZERO,
            scale_factor: None,
            focused: true,
            #[cfg(not(target_arch = "wasm32"))]
            audio: None,
            #[cfg(not(target_arch = "wasm32"))]
            audio_tried: false,
            audio_state: None,
            #[cfg(not(target_arch = "wasm32"))]
            audio_report: Report::default(),
            #[cfg(feature = "debug-view")]
            debug: crate::debug_keys::DebugKeys::new(),
        }
    }

    /// Whether the debug overlay is shown: F3 flips it (`DECISIONS.md`, 2026-11-17, "Track A:
    /// the host catches F3"), or the game asks for it ([`Game::debug_view`], track D+Q step 6c);
    /// the window host hands it to the renderer each frame.
    #[cfg(feature = "debug-view")]
    pub fn debug_shown(&self) -> bool {
        self.debug.shown || self.game.debug_view()
    }

    /// Whether F7 has the arc preview shown (track C step 5): the game draws its controllers' arcs
    /// with the overlay while it is.
    #[cfg(feature = "debug-view")]
    pub fn debug_arcs(&self) -> bool {
        self.debug.arcs
    }

    /// Whether F4 has the simulation paused (track A step 4).
    #[cfg(feature = "debug-view")]
    pub fn debug_paused(&self) -> bool {
        self.debug.paused
    }

    /// What F6 divides real time by: 1, 2, 4 or 8 (track A step 4).
    #[cfg(feature = "debug-view")]
    pub fn debug_speed(&self) -> u32 {
        self.debug.speed
    }

    pub fn game(&self) -> &G {
        &self.game
    }

    pub fn game_mut(&mut self) -> &mut G {
        &mut self.game
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The simulation step in seconds.
    pub fn dt(&self) -> f64 {
        self.pacer.dt()
    }

    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    /// The surface's new size in device pixels.
    pub fn resize(&mut self, surface_width: u32, surface_height: u32) {
        self.surface = (surface_width, surface_height);
        self.refit();
    }

    /// The surface's safe area (notches, rounded corners), in device pixels from its edges;
    /// it stays through resizes until the host reports another.
    pub fn set_safe_area(&mut self, area: SafeArea) {
        self.safe_area = area;
        self.refit();
    }

    pub fn safe_area(&self) -> SafeArea {
        self.safe_area
    }

    /// The window's scale factor: how many of the surface's device pixels a point is (the
    /// browser's `devicePixelRatio`, winit's scale factor). It stays through resizes until
    /// the host reports another, and sets [`Viewport::point`], which sizes on-screen controls
    /// (track G, M2). Until it is reported, a point is one logical pixel.
    pub fn set_scale_factor(&mut self, scale_factor: f64) {
        self.scale_factor = Some(scale_factor);
        self.refit();
    }

    pub fn scale_factor(&self) -> Option<f64> {
        self.scale_factor
    }

    fn refit(&mut self) {
        let (w, h) = self.surface;
        let fitted = fit(self.config.fit, w, h).with_safe_area(self.surface, self.safe_area);
        self.viewport = match self.scale_factor {
            Some(scale_factor) => fitted.with_scale_factor(scale_factor),
            None => fitted,
        };
    }

    /// One input event: the game passes it to the action map, through its on-screen controls
    /// if it has any ([`Game::input`]).
    /// With `debug-view`, F3 to F7 are the host's ([`crate::debug_keys`]): a press (not a
    /// repeat) acts, and the game hears none of their presses, repeats or releases.
    pub fn handle(&mut self, event: InputEvent) {
        #[cfg(feature = "debug-view")]
        match self.debug.handle(&event) {
            crate::debug_keys::Used::No => {}
            crate::debug_keys::Used::Yes => return,
            crate::debug_keys::Used::PauseChanged => {
                self.audio_follow();
                return;
            }
        }
        self.game.input(event, &mut self.map);
    }

    /// The game's audio plays while focused and, with `debug-view`, not paused by F4.
    #[cfg(feature = "debug-view")]
    fn audio_follow(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(audio) = &mut self.audio {
            audio.set_focused(self.focused && !self.debug.paused);
        }
        self.report_audio();
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Focus lost: release all input, stop stepping and tell the game. Regained: restart the
    /// clock without catching up and tell the game. Repeats are ignored.
    pub fn set_focused(&mut self, focused: bool) {
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        if focused {
            self.pacer.resume();
        } else {
            self.pacer.pause();
            self.game.input(InputEvent::FocusLost, &mut self.map);
        }
        self.game.focus_changed(focused);
        // F4's pause keeps the audio paused through a focus change.
        #[cfg(all(feature = "debug-view", not(target_arch = "wasm32")))]
        let focused = focused && !self.debug.paused;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(audio) = &mut self.audio {
            audio.set_focused(focused);
        }
        self.report_audio();
    }

    pub fn wants_quit(&self) -> bool {
        self.game.wants_quit()
    }

    /// Runs the steps due since the last frame, then draws.
    pub fn frame(&mut self) -> Frame {
        // With `debug-view`, the pacer reads F6's slowed clock (standing still while F4 has it
        // paused) and F5's steps are added.
        #[cfg(feature = "debug-view")]
        let frame = {
            let now = self.debug.time(self.clock.now_ns());
            let mut frame = self.pacer.frame(now);
            frame.steps += self.debug.take_steps();
            frame
        };
        #[cfg(not(feature = "debug-view"))]
        let frame = self.pacer.frame(self.clock.now_ns());
        for _ in 0..frame.steps {
            // Whatever the game's on-screen controls released since the last event.
            if let Some(controls) = self.game.touch_controls() {
                controls.flush_into(&mut self.map);
            }
            let input = self.map.take_step();
            self.game.step(&input);
        }
        self.game.draw(frame.alpha, &self.viewport);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(audio) = &mut self.audio {
            audio.update();
            if audio.read_report(&mut self.audio_report) {
                self.game.audio_report(&self.audio_report);
            }
        }
        self.report_audio();
        frame
    }

    /// Starts the game's audio on `backend` if [`Game::audio`] asks for it: `run` passes
    /// cpal's default device. Only the first call does anything. An invalid setup is reported
    /// to the game as `Failed` and printed; a failed device gives a silent output.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start_audio_with<B: crate::audio_native::Backend>(&mut self, backend: B) {
        if self.audio_tried {
            return;
        }
        self.audio_tried = true;
        let Some(setup) = self.game.audio() else {
            return;
        };
        use crate::audio_native::NativeOutput;
        match NativeOutput::start_with(backend, &setup.config, setup.pcm, &setup.settings) {
            Ok((mut output, sender)) => {
                if !self.focused {
                    output.set_focused(false);
                }
                let info = crate::audio::AudioInfo {
                    sample_rate: output.sample_rate(),
                    buffer_frames: output.buffer_frames(),
                };
                if let Some(error) = output.error() {
                    eprintln!("engine-host: audio output: {}", error.0);
                }
                self.audio = Some(output);
                self.game.audio_started(sender, info);
            }
            Err(error) => {
                eprintln!("engine-host: audio setup refused: {error}");
                self.audio_state = Some(AudioState::Failed);
                self.game.audio_state_changed(AudioState::Failed);
            }
        }
        self.report_audio();
    }

    /// The audio state last reported to the game; `None` before audio starts or without it.
    pub fn audio_state(&self) -> Option<AudioState> {
        self.audio_state
    }

    /// Tells the game when its audio state changes.
    fn report_audio(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(audio) = &self.audio {
            let state = audio.state();
            if self.audio_state != Some(state) {
                self.audio_state = Some(state);
                self.game.audio_state_changed(state);
            }
        }
    }

    /// The frame was presented (or there's nothing to present it to yet): tells the game, so it
    /// can write the saves it marked ([`Game::after_present`]).
    pub fn after_present(&mut self) {
        self.game.after_present();
    }
}
