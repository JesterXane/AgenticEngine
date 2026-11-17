//! The window host: winit's window (or browser canvas) and gilrs's gamepads around a
//! [`Runner`], and the [`Display`] that renders and presents the game's scene.

use crate::clock::HostClock;
use crate::display::{Display, Presented};
use crate::game::Game;
use crate::mouse_look::{Grab, MouseLook};
use crate::runner::Runner;
use crate::text_entry::{TextChange, TextEntry};
use crate::translate::{Translator, pad_event};
#[cfg(target_arch = "wasm32")]
use crate::unsupported::{StartError, panel_lines};
use engine_render::wgpu;
use gilrs::{Filter, Gilrs, GilrsBuilder};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

/// The inline style the host gives the canvas it creates on the web: it fills its parent
/// (winit reports the size in device pixels), and the browser's own pan and zoom gestures are
/// off on it, so on-screen controls get every touch even on a page without the
/// `canvas { touch-action: none; }` rule (track G, M2; `DECISIONS.md`, 2026-11-11, "Track G,
/// the modules' second passes").
pub const CANVAS_STYLE: [(&str, &str); 4] = [
    ("display", "block"),
    ("width", "100%"),
    ("height", "100%"),
    ("touch-action", "none"),
];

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
    /// Frames since the display's refresh rate was last read.
    refresh_frames: u32,
    /// Moved into the runner once the window exists.
    game: Option<G>,
    runner: Option<Runner<G, HostClock>>,
    window: Option<Arc<dyn Window>>,
    /// Made at once natively; on the web by the first display task (WebGPU detection is
    /// asynchronous).
    instance: Rc<RefCell<Option<wgpu::Instance>>>,
    /// Filled once the GPU is ready: at once natively, asynchronously on the web.
    display: Rc<RefCell<Option<Display>>>,
    /// Whether the game has loaded into the current display.
    loaded: bool,
    /// On the web, a display is being created.
    creating: Rc<std::cell::Cell<bool>>,
    /// The native backends the instance is made for (`crate::hdr_output::native_backends`).
    #[cfg(not(target_arch = "wasm32"))]
    backends: wgpu::Backends,
    translator: Translator,
    /// Text input's input method (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input").
    text_entry: TextEntry,
    /// On the web, the hidden input over the field being edited (`crate::hidden_input`).
    #[cfg(target_arch = "wasm32")]
    web_input: Option<crate::web_input::WebInput>,
    /// Mouse look's pointer lock (track G, M5).
    mouse_look: MouseLook,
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
            instance: Rc::new(RefCell::new(None)),
            display: Rc::new(RefCell::new(None)),
            loaded: false,
            refresh_frames: 0,
            creating: Rc::new(std::cell::Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            backends: crate::hdr_output::native_backends(cfg!(windows))[0],
            translator: Translator::new(),
            text_entry: TextEntry::new(),
            #[cfg(target_arch = "wasm32")]
            web_input: None,
            mouse_look: MouseLook::new(),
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

    /// The wgpu instance: natively for the backends being tried, made at once; on the web, the
    /// one the first display task made, or none before it.
    fn instance(&mut self) -> Option<wgpu::Instance> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.instance.borrow().is_none() {
            let window = self.window.clone()?;
            let descriptor = wgpu::InstanceDescriptor {
                backends: self.backends,
                ..wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window))
            };
            *self.instance.borrow_mut() = Some(wgpu::Instance::new(descriptor));
        }
        self.instance.borrow().clone()
    }

    /// [`clamped_surface`] for a window `size`, with pointer positions scaled to match.
    fn surface_size(&mut self, size: (u32, u32)) -> (u32, u32) {
        let clamped = clamped_surface(size);
        if size.0 > 0 {
            let scale = clamped.0 as f64 / size.0 as f64;
            self.translator.set_surface_scale(scale);
            self.mouse_look.set_surface_scale(scale);
            self.text_entry.set_surface_scale(scale);
        }
        clamped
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

    /// Creates the display: at once natively, in a spawned task on the web, which first makes
    /// the instance: WebGPU where the browser has an adapter, else WebGL2, unless the game or the
    /// page's `?gpu=` query forces WebGL2 (`crate::gpu_choice`).
    fn create_display(&mut self) {
        let (Some(runner), Some(window)) = (&self.runner, &self.window) else {
            return;
        };
        if self.creating.get() {
            return;
        }
        let settings = runner.config().graphics.clone();
        let size = window.surface_size();
        let size = clamped_surface((size.width, size.height));
        let slot = self.display.clone();
        let creating = self.creating.clone();
        // Natively, each backend in turn: DX12 first on Windows, then the others
        // (`crate::hdr_output::native_backends`).
        #[cfg(not(target_arch = "wasm32"))]
        {
            let tries = crate::hdr_output::native_backends(cfg!(windows));
            creating.set(true);
            let mut failure = None;
            for (i, backends) in tries.iter().enumerate() {
                if self.backends != *backends {
                    self.backends = *backends;
                    *self.instance.borrow_mut() = None;
                }
                let (Some(instance), Some(surface)) = (self.instance(), self.surface()) else {
                    continue;
                };
                let clock = Box::new(HostClock::new());
                let made = Display::new(&instance, surface, size, &settings, clock);
                match crate::display::block_on(made) {
                    Ok(display) => {
                        inform(&display.started());
                        inform(&display.output_line());
                        *slot.borrow_mut() = Some(display);
                        failure = None;
                        break;
                    }
                    Err(error) if i + 1 < tries.len() => {
                        inform(&format!(
                            "engine-host: {backends:?} failed ({error}); trying the next"
                        ));
                    }
                    Err(error) => failure = Some(error),
                }
            }
            if let Some(error) = failure {
                report(&format!("engine-host: no GPU display: {error}"));
            }
            creating.set(false);
        }
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWeb;
            let Some(canvas) = window.canvas().map(|canvas| canvas.clone()) else {
                return;
            };
            let query = web_sys::window()
                .and_then(|w| w.location().search().ok())
                .unwrap_or_default();
            let chosen = crate::gpu_choice::preference(settings.preference, &query);
            let title = runner.config().title.clone();
            let made = self.instance.clone();
            creating.set(true);
            let task = async move {
                // WebGPU where the browser has an adapter (as
                // `wgpu::util::new_instance_with_webgpu_detection` does), else WebGL2 alone;
                // known here so a canvas refusing WebGL2 reads as no backend at all.
                let mut backends = crate::gpu_choice::web_backends(chosen);
                let webgpu = backends.contains(wgpu::Backends::BROWSER_WEBGPU)
                    && wgpu::util::is_browser_webgpu_supported().await;
                if !webgpu {
                    backends.remove(wgpu::Backends::BROWSER_WEBGPU);
                }
                let existing = made.borrow().clone();
                let instance = existing.unwrap_or_else(|| {
                    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                        backends,
                        ..wgpu::InstanceDescriptor::new_without_display_handle()
                    });
                    *made.borrow_mut() = Some(instance.clone());
                    instance
                });
                let target = wgpu::SurfaceTarget::Canvas(canvas.clone());
                let started = match instance.create_surface(target) {
                    Ok(surface) => {
                        let clock = Box::new(HostClock::new());
                        Display::new(&instance, surface, size, &settings, clock).await
                    }
                    Err(_) if !webgpu => Err(StartError::NoBackend),
                    Err(error) => Err(StartError::Failed(format!("no surface: {error}"))),
                };
                match started {
                    Ok(display) => {
                        inform(&display.started());
                        *slot.borrow_mut() = Some(display);
                    }
                    Err(error) => {
                        report(&format!("engine-host: no GPU display: {error}"));
                        let lines = panel_lines(&title, &settings.unsupported, &error);
                        crate::unsupported::show_panel(&canvas, &lines);
                    }
                }
                creating.set(false);
            };
            wasm_bindgen_futures::spawn_local(task);
        }
    }

    /// Each frame, mouse look's lock follows the game's wish, the window's focus and, on the
    /// web, whether the page still has it (Escape ends it there without telling winit).
    fn update_mouse_look(&mut self) {
        let (Some(runner), Some(window)) = (&self.runner, &self.window) else {
            return;
        };
        let wanted = runner.game().mouse_look();
        let focused = self.has_focus && !self.occluded;
        if let Some(change) = self.mouse_look.frame(wanted, focused, page_has_lock()) {
            grab(window.as_ref(), change);
        }
    }

    /// Each frame, text input follows the game's wish (`Game::text_input`): the translator
    /// gives typed keys as text while it is on, and natively the window's input method is on
    /// with its candidate box beside the field. A composition still open when text stops is
    /// cleared from the map.
    fn update_text_entry(&mut self) {
        let (Some(runner), Some(window)) = (&mut self.runner, &self.window) else {
            return;
        };
        let wanted = runner.game().text_input();
        // On the web, the hidden input: where taps start editing, what it heard since the last
        // frame, and whether the player took focus from it.
        #[cfg(target_arch = "wasm32")]
        if let Some(web) = &self.web_input {
            let (scale, at) = (window.scale_factor(), web.canvas_at());
            let viewport = *runner.viewport();
            let areas = runner
                .game()
                .text_field_areas()
                .into_iter()
                .map(|a| {
                    let device = self.text_entry.to_device(a, &viewport);
                    crate::hidden_input::css_area(device, scale, at)
                })
                .collect();
            web.set_areas(areas);
            web.frame(wanted.is_some());
            for event in web.drain() {
                runner.handle(event);
            }
            if web.take_refocused() {
                self.has_focus = true;
            }
            if web.take_blurred() {
                // A keyboard dismissed, or the canvas tapped: keys go back to the canvas. Off the
                // page: the game pauses, as for the canvas's own blur.
                let page = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.has_focus().ok());
                if page == Some(true) {
                    web.release();
                } else {
                    self.has_focus = false;
                }
            }
        }
        if let Some(change) = self.text_entry.frame(wanted, runner.viewport()) {
            let mut out = Vec::new();
            self.translator
                .set_text_input_into(self.text_entry.is_on(), &mut out);
            for event in out {
                runner.handle(event);
            }
            #[cfg(target_arch = "wasm32")]
            if let Some(web) = &self.web_input {
                let (scale, at) = (window.scale_factor(), web.canvas_at());
                let css = |a| crate::hidden_input::css_area(a, scale, at);
                match change {
                    TextChange::Start(area) => {
                        web.place(css(area));
                        web.focus();
                    }
                    TextChange::Move(area) => web.place(css(area)),
                    TextChange::Stop => web.release(),
                }
            }
            input_method(window.as_ref(), change);
        }
        self.update_focus();
    }

    /// One frame, then [`Game::after_present`] (saves the game marked), whether or not there
    /// was a display to present to.
    fn frame(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.update_mouse_look();
        self.update_text_entry();
        self.update_safe_area();
        self.draw_frame(event_loop);
        if let Some(runner) = &mut self.runner {
            runner.after_present();
        }
    }

    /// Reads the window's safe area each frame (winit sends no event when it changes; on the
    /// web it comes from `env(safe-area-inset-*)`) and gives it to the runner, scaled like
    /// the surface ([`clamped_surface`]). The window's scale factor goes with it (track G,
    /// M2: on-screen controls are sized in points).
    fn update_safe_area(&mut self) {
        let (Some(window), Some(runner)) = (self.window.as_ref(), self.runner.as_mut()) else {
            return;
        };
        let size = window.surface_size();
        let clamped = clamped_surface((size.width, size.height));
        let scale = if size.width > 0 {
            clamped.0 as f64 / size.width as f64
        } else {
            1.0
        };
        let insets = window.safe_area();
        let scaled = |v: u32| (v as f64 * scale).round() as u32;
        let area = engine_platform::viewport::SafeArea {
            top: scaled(insets.top),
            right: scaled(insets.right),
            bottom: scaled(insets.bottom),
            left: scaled(insets.left),
        };
        if area != runner.safe_area() {
            runner.set_safe_area(area);
        }
        // The scale factor too (device pixels per point), in the surface's pixels, so a point
        // is the same size on screen when the canvas is clamped.
        let scale_factor = window.scale_factor() * scale;
        if runner.scale_factor() != Some(scale_factor) {
            runner.set_scale_factor(scale_factor);
        }
    }

    fn draw_frame(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.poll_gamepads();
        let Some(runner) = &mut self.runner else {
            return;
        };
        let frame = runner.frame();
        #[cfg(target_arch = "wasm32")]
        if let Some(web) = &self.web_input {
            web.stepped(frame.steps);
        }
        if runner.wants_quit() {
            event_loop.exit();
        }
        let lost = self.display.borrow().as_ref().is_some_and(Display::is_lost);
        if lost {
            *self.display.borrow_mut() = None;
            self.loaded = false;
            self.create_display();
        }
        let window_size = self.window.as_ref().map(|w| w.surface_size());
        let display = self.display.clone();
        let mut slot = display.borrow_mut();
        let (Some(display), Some(runner)) = (slot.as_mut(), self.runner.as_mut()) else {
            return;
        };
        // GI's automatic quality fills up to the display's refresh rate.
        self.refresh_frames = self.refresh_frames.wrapping_add(1);
        if self.refresh_frames % 120 == 1
            && let Some(hz) = refresh_hz(self.window.as_deref())
        {
            display.set_frame_period_ms(1000.0 / hz);
        }
        // On the web the display starts asynchronously, and a resize that lands meanwhile
        // finds no display: keep its size with the window's every frame.
        if let Some(size) = window_size {
            let wanted = clamped_surface((size.width, size.height));
            if wanted.0 > 0 && wanted.1 > 0 && display.size() != wanted {
                display.resize(wanted);
            }
        }
        if !self.loaded {
            display.load(runner.game_mut());
            self.loaded = true;
        }
        let viewport = *runner.viewport();
        // F3's debug overlay flag, caught by the runner (track A).
        #[cfg(feature = "debug-view")]
        display.set_debug_shown(runner.debug_shown());
        let presented = display.frame(runner.game_mut(), frame.alpha, &viewport);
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
                for (property, value) in CANVAS_STYLE {
                    let _ = canvas.style().set_property(property, value);
                }
                self.web_input = crate::web_input::WebInput::new(canvas.clone());
            }
        }
        let size = window.surface_size();
        let (width, height) = self.surface_size((size.width, size.height));
        self.runner = Some(Runner::new(game, HostClock::new(), width, height));
        // The game's audio, on the default output device (`crate::audio`).
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(runner) = &mut self.runner {
            runner.start_audio_with(crate::audio_native::CpalBackend::default());
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if crate::hdr_output::display_may_have_changed(&event)
            && let Some(display) = self.display.borrow_mut().as_mut()
            && let Some(line) = display.refresh_output()
        {
            inform(&line);
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::SurfaceResized(size) => {
                let (width, height) = self.surface_size((size.width, size.height));
                if let Some(runner) = &mut self.runner {
                    runner.resize(width, height);
                }
                if let Some(display) = self.display.borrow_mut().as_mut() {
                    display.resize((width, height));
                }
            }
            WindowEvent::Focused(focused) => {
                // On the web, the canvas blurs when the hidden input takes focus for text: the
                // game keeps running.
                #[cfg(target_arch = "wasm32")]
                if !focused && self.web_input.as_ref().is_some_and(|w| w.owns_focus()) {
                    return;
                }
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
                    let mut inputs = Vec::new();
                    self.translator
                        .window_events(&event, runner.viewport(), line_px, &mut inputs);
                    for input in inputs {
                        // A click asks for mouse look's lock, and that click (press and release)
                        // is kept from the game.
                        let wanted = runner.game().mouse_look();
                        if self.mouse_look.pressed(&input, wanted) == Some(Grab::Lock)
                            && let Some(window) = &self.window
                        {
                            self.mouse_look
                                .lock_result(grab(window.as_ref(), Grab::Lock));
                        }
                        if !self.mouse_look.swallows(&input) {
                            runner.handle(input);
                        }
                    }
                }
            }
        }
    }

    /// Raw pointer motion becomes mouse look's `MouseMotion` while the lock holds (track G, M5).
    fn device_event(
        &mut self,
        _event_loop: &dyn ActiveEventLoop,
        _device_id: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::PointerMotion { delta } = event
            && let Some(runner) = &mut self.runner
            && let Some(input) = self.mouse_look.motion(delta, runner.viewport())
        {
            runner.handle(input);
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

/// Does what mouse look asks of the window: locks the pointer (natively, confined where it can't
/// be locked, and hidden; on the web the page's lock hides it) or lets it go and shows it. True
/// when the window took the request.
fn grab(window: &dyn Window, change: Grab) -> bool {
    use winit::window::CursorGrabMode;
    match change {
        Grab::Lock => {
            let ok = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
                .is_ok();
            if ok && !cfg!(target_arch = "wasm32") {
                window.set_cursor_visible(false);
            }
            ok
        }
        Grab::Release => {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            true
        }
    }
}

/// Does what text input asks of the window's input method (natively; winit-web has none, and
/// the web's hidden input is not built yet): on with its candidate box beside the field (the
/// hint and purpose "normal" text), moved with the field, or off. A platform without an input
/// method refuses, and keys still type through the translator.
fn input_method(window: &dyn Window, change: TextChange) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (window, change);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use winit::dpi::{PhysicalPosition, PhysicalSize};
        use winit::window::{
            ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
        };
        let cursor = |data: ImeRequestData, area: crate::text_entry::DeviceArea| {
            data.with_cursor_area(
                PhysicalPosition::new(area.x, area.y).into(),
                PhysicalSize::new(area.width, area.height).into(),
            )
        };
        let request = match change {
            TextChange::Start(area) => {
                let capabilities = ImeCapabilities::new()
                    .with_hint_and_purpose()
                    .with_cursor_area();
                let data = ImeRequestData::default()
                    .with_hint_and_purpose(ImeHint::NONE, ImePurpose::Normal);
                let Some(enable) = ImeEnableRequest::new(capabilities, cursor(data, area)) else {
                    return;
                };
                ImeRequest::Enable(enable)
            }
            TextChange::Move(area) => ImeRequest::Update(cursor(ImeRequestData::default(), area)),
            TextChange::Stop => ImeRequest::Disable,
        };
        if let Err(error) = window.request_ime_update(request) {
            inform(&format!("engine-host: no input method: {error}"));
        }
    }
}

/// Whether the page has the pointer lock (`document.pointerLockElement`), on the web.
#[cfg(target_arch = "wasm32")]
fn page_has_lock() -> Option<bool> {
    let document = web_sys::window()?.document()?;
    Some(document.pointer_lock_element().is_some())
}

/// Natively there is no page: the window's answer to the request stands.
#[cfg(not(target_arch = "wasm32"))]
fn page_has_lock() -> Option<bool> {
    None
}

/// Reports a host error: on stderr natively, in the console on the web.
/// The refresh rate of the display the window is on, if it says.
fn refresh_hz(window: Option<&dyn winit::window::Window>) -> Option<f64> {
    let mode = window?.current_monitor()?.current_video_mode()?;
    Some(mode.refresh_rate_millihertz()?.get() as f64 / 1000.0)
}

/// The surface's size for a window `size` in device pixels: on the web clamped so the canvas
/// stays at most 4096 on its longer side (`engine_render::scale::clamp_side`), natively the
/// window's own (the display clamps its render target instead; `DECISIONS.md`, "3b-P step 4").
fn clamped_surface(size: (u32, u32)) -> (u32, u32) {
    #[cfg(target_arch = "wasm32")]
    return engine_render::scale::clamp_side(size);
    #[cfg(not(target_arch = "wasm32"))]
    size
}

fn report(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::error_1(&message.into());
}

/// Logs what isn't an error, such as the GPU the host started on.
fn inform(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&message.into());
}
