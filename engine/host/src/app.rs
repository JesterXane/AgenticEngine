//! The window host: winit's window (or browser canvas) and gilrs's gamepads around a
//! [`Runner`], and the [`Display`] that renders and presents the game's scene.

use crate::clock::HostClock;
use crate::display::{Display, Presented};
use crate::game::Game;
use crate::runner::Runner;
use crate::translate::{Translator, pad_event};
use engine_render::wgpu;
use gilrs::{Filter, Gilrs, GilrsBuilder};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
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
    window: Option<Arc<dyn Window>>,
    instance: Option<wgpu::Instance>,
    /// Filled once the GPU is ready: at once natively, asynchronously on the web.
    display: Rc<RefCell<Option<Display>>>,
    /// Whether the game has loaded into the current display.
    loaded: bool,
    /// On the web, a display is being created.
    creating: Rc<std::cell::Cell<bool>>,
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
            instance: None,
            display: Rc::new(RefCell::new(None)),
            loaded: false,
            creating: Rc::new(std::cell::Cell::new(false)),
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

    /// The wgpu instance: wgpu's primary native backends, or WebGL2 on the web.
    fn instance(&mut self) -> Option<wgpu::Instance> {
        let window = self.window.clone()?;
        Some(
            self.instance
                .get_or_insert_with(|| {
                    #[cfg(not(target_arch = "wasm32"))]
                    let descriptor = wgpu::InstanceDescriptor {
                        backends: wgpu::Backends::PRIMARY,
                        ..wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window))
                    };
                    #[cfg(target_arch = "wasm32")]
                    let descriptor = {
                        let _ = window;
                        wgpu::InstanceDescriptor {
                            backends: wgpu::Backends::GL,
                            ..wgpu::InstanceDescriptor::new_without_display_handle()
                        }
                    };
                    wgpu::Instance::new(descriptor)
                })
                .clone(),
        )
    }

    /// A surface on the window (natively) or its canvas (on the web).
    fn surface(&mut self) -> Option<wgpu::Surface<'static>> {
        let instance = self.instance()?;
        let window = self.window.clone()?;
        #[cfg(not(target_arch = "wasm32"))]
        let target = wgpu::SurfaceTarget::from(window);
        #[cfg(target_arch = "wasm32")]
        let target = {
            use winit::platform::web::WindowExtWeb;
            wgpu::SurfaceTarget::Canvas(window.canvas()?.clone())
        };
        match instance.create_surface(target) {
            Ok(surface) => Some(surface),
            Err(error) => {
                report(&format!("engine-host: no surface: {error}"));
                None
            }
        }
    }

    /// Creates the display: at once natively, in a spawned task on the web.
    fn create_display(&mut self) {
        let (Some(runner), Some(window)) = (&self.runner, &self.window) else {
            return;
        };
        if self.creating.get() {
            return;
        }
        let settings = runner.config().graphics.clone();
        let size = window.surface_size();
        let size = (size.width, size.height);
        let (Some(instance), Some(surface)) = (self.instance(), self.surface()) else {
            return;
        };
        let slot = self.display.clone();
        let creating = self.creating.clone();
        creating.set(true);
        let task = async move {
            let clock = Box::new(HostClock::new());
            match Display::new(&instance, surface, size, &settings, clock).await {
                Ok(display) => *slot.borrow_mut() = Some(display),
                Err(error) => report(&format!("engine-host: no GPU display: {error}")),
            }
            creating.set(false);
        };
        #[cfg(not(target_arch = "wasm32"))]
        crate::display::block_on(task);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
    }

    fn frame(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.poll_gamepads();
        let Some(runner) = &mut self.runner else {
            return;
        };
        let frame = runner.frame();
        if runner.wants_quit() {
            event_loop.exit();
        }
        let lost = self.display.borrow().as_ref().is_some_and(Display::is_lost);
        if lost {
            *self.display.borrow_mut() = None;
            self.loaded = false;
            self.create_display();
        }
        let display = self.display.clone();
        let mut slot = display.borrow_mut();
        let (Some(display), Some(runner)) = (slot.as_mut(), self.runner.as_mut()) else {
            return;
        };
        if !self.loaded {
            display.load(runner.game_mut());
            self.loaded = true;
        }
        let game = runner.game();
        let scene = game.scene();
        let presented = display.frame(scene, frame.alpha, runner.viewport(), game.clear_color());
        if presented == Presented::SurfaceLost {
            drop(slot);
            if let Some(surface) = self.surface()
                && let Some(display) = self.display.borrow_mut().as_mut()
            {
                display.replace_surface(surface);
            }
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
        self.window = Some(Arc::from(window));
        self.create_display();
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
                if let Some(display) = self.display.borrow_mut().as_mut() {
                    display.resize((size.width, size.height));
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
                // On the web each redraw is an animation frame; natively, presenting with vsync
                // paces frames once there is a display. Either way, ask for the next one.
                let next = cfg!(target_arch = "wasm32") || self.display.borrow().is_some();
                if let (true, Some(window)) = (next, &self.window) {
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

    /// Natively, until there is a display to present to (and pace by vsync), frames are paced
    /// at the step rate.
    #[cfg(not(target_arch = "wasm32"))]
    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        use std::time::{Duration, Instant};
        use winit::event_loop::ControlFlow;
        if self.display.borrow().is_some() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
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

/// Reports a host error: on stderr natively, in the console on the web.
fn report(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::error_1(&message.into());
}
