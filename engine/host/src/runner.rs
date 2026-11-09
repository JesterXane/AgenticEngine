//! The loop's logic, without a window: clock, pacer, input, fit and focus.

use crate::game::{Config, Game};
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
    focused: bool,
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
            focused: true,
        }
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

    fn refit(&mut self) {
        let (w, h) = self.surface;
        self.viewport = fit(self.config.fit, w, h).with_safe_area(self.surface, self.safe_area);
    }

    pub fn handle(&mut self, event: InputEvent) {
        self.map.handle(event);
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
            self.map.handle(InputEvent::FocusLost);
        }
        self.game.focus_changed(focused);
    }

    pub fn wants_quit(&self) -> bool {
        self.game.wants_quit()
    }

    /// Runs the steps due since the last frame, then draws.
    pub fn frame(&mut self) -> Frame {
        let frame = self.pacer.frame(self.clock.now_ns());
        for _ in 0..frame.steps {
            let input = self.map.take_step();
            self.game.step(&input);
        }
        self.game.draw(frame.alpha, &self.viewport);
        frame
    }

    /// The frame was presented (or there's nothing to present it to yet): tells the game, so it
    /// can write the saves it marked ([`Game::after_present`]).
    pub fn after_present(&mut self) {
        self.game.after_present();
    }
}
