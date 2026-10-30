//! The window host: winit's window (or browser canvas) and gilrs's gamepads around a
//! [`Runner`].

use crate::clock::HostClock;
use crate::game::Game;
use crate::runner::Runner;
use crate::translate::{Translator, pad_event};
use gilrs::{Filter, Gilrs, GilrsBuilder};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

/// Runs `game` in a native window, or in a canvas appended to the page on the web.
/// Natively this returns when the window closes or the game quits; on the web it returns at
/// once and the browser drives the frames.
pub fn run<G: Game>(game: G) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    event_loop
        .run_app(App::new(game))
        .map_err(|e| e.to_string())
}

struct App<G: Game> {
    /// Moved into the runner once the window exists.
    game: Option<G>,
    runner: Option<Runner<G, HostClock>>,
    window: Option<Box<dyn Window>>,
    translator: Translator,
    gamepads: Option<Gilrs>,
    has_focus: bool,
    occluded: bool,
    #[cfg(not(target_arch = "wasm32"))]
    next_frame: std::time::Instant,
}

impl<G: Game> App<G> {
    fn new(game: G) -> Self {
        // gilrs's own dead zone filter is left out: the engine applies its dead zone per
        // binding (`ActionMap`). With custom filters, gilrs's docs say to update its state by
        // hand after filtering.
        let gamepads = GilrsBuilder::new()
            .with_default_filters(false)
            .set_update_state(false)
            .build()
            .ok();
        App {
            game: Some(game),
            runner: None,
            window: None,
            translator: Translator::new(),
            gamepads,
            has_focus: true,
            occluded: false,
            #[cfg(not(target_arch = "wasm32"))]
            next_frame: std::time::Instant::now(),
        }
    }

    fn update_focus(&mut self) {
        let focused = self.has_focus && !self.occluded;
        if let Some(runner) = &mut self.runner {
            runner.set_focused(focused);
        }
    }

    /// Feeds gilrs's events (d-pad axes turned into buttons, jitter dropped) to the runner.
    fn poll_gamepads(&mut self) {
        let (Some(gilrs), Some(runner)) = (&mut self.gamepads, &mut self.runner) else {
            return;
        };
        let jitter = gilrs::ev::filter::Jitter::new();
        while let Some(event) = gilrs.next_event() {
            let Some(event) = Some(event)
                .filter_ev(&gilrs::ev::filter::axis_dpad_to_button, gilrs)
                .filter_ev(&jitter, gilrs)
            else {
                continue;
            };
            if event.is_dropped() {
                continue;
            }
            gilrs.update(&event);
            let pad = usize::from(event.id) as u32;
            if let Some(input) = pad_event(pad, &event.event) {
                runner.handle(input);
            }
        }
    }

    fn frame(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.poll_gamepads();
        let Some(runner) = &mut self.runner else {
            return;
        };
        runner.frame();
        if runner.wants_quit() {
            event_loop.exit();
        }
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let Some(game) = self.game.take() else {
            return;
        };
        let attributes = WindowAttributes::default().with_title(game.config().title);
        #[cfg(target_arch = "wasm32")]
        let attributes = attributes.with_platform_attributes(Box::new(
            winit::platform::web::WindowAttributesWeb::default().with_append(true),
        ));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("engine-host: could not create the window: {error}");
                event_loop.exit();
                return;
            }
        };
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWeb;
            if let Some(canvas) = window.canvas() {
                // Fill the parent; winit reports the size in device pixels.
                let _ = canvas.style().set_property("display", "block");
                let _ = canvas.style().set_property("width", "100%");
                let _ = canvas.style().set_property("height", "100%");
            }
        }
        let size = window.surface_size();
        self.runner = Some(Runner::new(game, HostClock::new(), size.width, size.height));
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::SurfaceResized(size) => {
                if let Some(runner) = &mut self.runner {
                    runner.resize(size.width, size.height);
                }
            }
            WindowEvent::Focused(focused) => {
                self.has_focus = focused;
                self.update_focus();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                self.update_focus();
            }
            WindowEvent::RedrawRequested => {
                self.frame(event_loop);
                // On the web each redraw is an animation frame; ask for the next one.
                #[cfg(target_arch = "wasm32")]
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            event => {
                if let Some(runner) = &mut self.runner {
                    let line_px = runner.config().wheel_line_px;
                    if let Some(input) =
                        self.translator
                            .window_event(&event, runner.viewport(), line_px)
                    {
                        runner.handle(input);
                    }
                }
            }
        }
    }

    /// Natively, with nothing presented yet to wait on, frames are paced at the step rate.
    /// The renderer's swap chain takes this over in Phase 3.
    #[cfg(not(target_arch = "wasm32"))]
    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        use std::time::{Duration, Instant};
        use winit::event_loop::ControlFlow;
        let (Some(window), Some(runner)) = (&self.window, &self.runner) else {
            return;
        };
        let now = Instant::now();
        if now >= self.next_frame {
            window.request_redraw();
            let interval = Duration::from_secs_f64(runner.dt());
            self.next_frame = (self.next_frame + interval).max(now);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}
