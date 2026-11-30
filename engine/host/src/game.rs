//! What a game gives the host.

use crate::audio::{AudioInfo, AudioSetup};
use crate::gpu_choice::GraphicsPreference;
use crate::quality::{Quality, QualitySettings};
use crate::unsupported::UnsupportedText;
use engine_audio::{AudioState, Report, Sender};
use engine_platform::input::touch::TouchControls;
use engine_platform::input::{ActionMap, InputEvent, InputFrame, TextArea};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::Tier;
use engine_render::gpu::{Gpu, Target};
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;

/// How the host draws (`DECISIONS.md`, "Window surface").
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicsConfig {
    /// The quality tier (`crate::quality`): Auto picks High natively, Medium on WebGPU and Low
    /// on WebGL2.
    pub quality: Quality,
    /// MSAA samples, 1 or 4; `None` takes the tier's.
    pub samples: Option<u32>,
    /// The render scale's quality factor, 0.5 to 1 (`engine_render::scale`); `None` takes the
    /// tier's.
    pub render_scale: Option<f64>,
    /// Whether scenes' motion blur draws where the device has it; `None` takes the tier's.
    pub motion_blur: Option<bool>,
    /// A frame budget in milliseconds turns on dynamic resolution.
    pub dynamic_budget_ms: Option<f64>,
    pub vsync: bool,
    /// The color around the view when the window's aspect doesn't match (linear,
    /// premultiplied).
    pub bar_color: Color,
    /// Render in HDR where the device can (`engine_render::renderer::hdr_support`); 8-bit
    /// otherwise.
    pub hdr: bool,
    /// Output HDR to the display where it shows HDR and the surface offers scRGB or HDR10
    /// (`crate::hdr_output`); natively, with HDR rendering.
    pub hdr_output: bool,
    /// HDR output's paper white in nits: where the scene's and the UI's 1.0 lands. `None` takes
    /// the display's (Windows' SDR-white level; 100 nits assumed on macOS).
    pub paper_white_nits: Option<f64>,
    /// HDR output's peak in nits. `None` takes the display's reported peak or headroom.
    pub peak_nits: Option<f64>,
    /// Which HDR signal to send; `ENGINE_HDR_OUTPUT` overrides it natively
    /// (`crate::hdr_output::signal`).
    pub hdr_signal: HdrSignal,
    /// The web backend to try (`crate::gpu_choice`); the page's `?gpu=` query overrides it.
    pub preference: GraphicsPreference,
    /// The failure screen's wording (`crate::unsupported`).
    pub unsupported: UnsupportedText,
}

impl Default for GraphicsConfig {
    /// The Auto tier, no dynamic resolution, vsync, black bars, HDR rendering and output at the
    /// display's levels, WebGPU first.
    fn default() -> Self {
        GraphicsConfig {
            quality: Quality::Auto,
            samples: None,
            render_scale: None,
            motion_blur: None,
            dynamic_budget_ms: None,
            vsync: true,
            bar_color: Color::BLACK,
            hdr: true,
            hdr_output: true,
            paper_white_nits: None,
            peak_nits: None,
            hdr_signal: HdrSignal::Auto,
            preference: GraphicsPreference::Auto,
            unsupported: UnsupportedText::default(),
        }
    }
}

impl GraphicsConfig {
    /// The tier's settings for a device of `tier`, with the game's overrides.
    pub fn quality_settings(&self, tier: Tier) -> QualitySettings {
        let preset = self.quality.settings(tier);
        QualitySettings {
            samples: self.samples.unwrap_or(preset.samples),
            render_scale: self.render_scale.unwrap_or(preset.render_scale),
            motion_blur: self.motion_blur.unwrap_or(preset.motion_blur),
        }
    }
}

/// The HDR signal a game asks for (`DECISIONS.md`, "3b-P step 6, forcing the HDR signal").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HdrSignal {
    /// scRGB where the surface offers it, else HDR10.
    #[default]
    Auto,
    /// scRGB where offered, else as `Auto`.
    Scrgb,
    /// HDR10 where offered, else as `Auto`.
    Hdr10,
    /// SDR always.
    Sdr,
}

/// What a game may load into when the GPU is ready: its atlases, shapes and fonts, and the
/// overlay.
pub struct Graphics<'a> {
    pub gpu: &'a Gpu,
    pub renderer: &'a mut Renderer,
}

/// The game's host settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The window title.
    pub title: String,
    /// Simulation steps per second.
    pub rate_hz: u32,
    /// Longest frame counted, in nanoseconds; longer stalls drop the excess.
    pub max_frame_ns: u64,
    /// Most steps run in one frame.
    pub max_steps: u32,
    pub fit: Fit,
    /// Logical pixels per wheel line step, for wheels that report lines rather than pixels.
    pub wheel_line_px: f64,
    pub graphics: GraphicsConfig,
}

/// A game run by the host. The host owns the window, clock and loop.
pub trait Game: 'static {
    /// The game's own action enum.
    type Action: Copy + Ord;

    fn config(&self) -> Config;

    /// Binds the game's actions, once, before the first frame.
    fn bind(&self, map: &mut ActionMap<Self::Action>);

    /// One input event from the host, on its way to the action map. The default passes it
    /// straight on, as the host itself used to. A game with on-screen touch controls owns
    /// them and feeds the event through them here (`self.controls.feed(event, map)`), so they
    /// claim their fingers before the map hears of them (`DECISIONS.md`, 2026-11-11, "Track
    /// G, M2 on-screen controls as built"). Focus loss arrives here too, as
    /// `InputEvent::FocusLost`.
    fn input(&mut self, event: InputEvent, map: &mut ActionMap<Self::Action>) {
        map.handle(event);
    }

    /// The game's on-screen touch controls, if it has any (none by default). The host
    /// flushes them into the action map before each step's input is taken, so a release they
    /// made between events (a layout switch, the game turning them off) never waits for the
    /// next event.
    fn touch_controls(&mut self) -> Option<&mut TouchControls> {
        None
    }

    /// One fixed simulation step.
    fn step(&mut self, input: &InputFrame<Self::Action>);

    /// Called each frame `alpha` (in [0, 1)) of the way from the last step toward the next,
    /// before the host renders [`Game::scene`].
    fn draw(&mut self, alpha: f64, viewport: &Viewport);

    /// The scene the host renders each frame (none draws just the clear color).
    fn scene(&self) -> Option<&Scene> {
        None
    }

    /// Draws the frame itself into `target` (the host's offscreen target, at the render scale's
    /// size, presented afterwards like any frame) and returns true; or returns false, the
    /// default, for the host to render [`Game::scene`]. For frames made of several scenes or
    /// targets, such as a grid of panels (`DECISIONS.md`, "Host render hook"). Called after
    /// [`Game::draw`].
    fn render(&mut self, graphics: &mut Graphics, target: &Target) -> bool {
        let _ = (graphics, target);
        false
    }

    /// Whether the game asks for the debug overlay, as an agent's `debug.view` does (track D+Q step
    /// 6c; `DECISIONS.md`, 2026-11-30, "Track D+Q step 6, the agent tools and the rough report"): with
    /// the host's `debug-view` feature, the overlay shows when F3 has it on or the game asks. False,
    /// the default, leaves it to F3.
    fn debug_view(&self) -> bool {
        false
    }

    /// The color behind the scene (linear, premultiplied).
    fn clear_color(&self) -> Color {
        Color::BLACK
    }

    /// Loads the game's atlases, shapes and fonts into the renderer. Called once the GPU is
    /// ready, and again with a new renderer after the device is lost.
    fn load(&mut self, graphics: &mut Graphics) {
        let _ = graphics;
    }

    /// Focus was lost (blur, hidden page, minimize) or regained. While it is lost the host
    /// runs no steps but keeps drawing, so the game can show its pause screen.
    fn focus_changed(&mut self, focused: bool);

    /// Called at the end of every frame, after presenting (or, before there is a display,
    /// after the steps and draw): where the game writes saves it marked during its steps, such
    /// as `Slots::flush_pending`, so the fixed step stays pure (`DECISIONS.md`, "Track G, M1
    /// UI, M14 save slots ...": the game marks an auto-save, the host flushes after presenting).
    fn after_present(&mut self) {}

    /// The game's mixer and output settings (`crate::audio`); `None`, the default, plays no
    /// audio. Read once, before the first frame.
    fn audio(&self) -> Option<AudioSetup> {
        None
    }

    /// The output started: the sender for the game's audio commands, and what the output runs
    /// at. Called once, natively, if [`Game::audio`] gave a valid setup; if the device failed,
    /// the sender still works and its commands are dropped.
    fn audio_started(&mut self, sender: Sender, info: AudioInfo) {
        let _ = (sender, info);
    }

    /// The audio state changed (`Locked`, `Running`, `Interrupted`, `Failed`); also called
    /// with the first state once audio starts, and with `Failed` for an invalid setup.
    fn audio_state_changed(&mut self, state: AudioState) {
        let _ = state;
    }

    /// The report back from the audio thread, once a frame after the draw while the output
    /// runs (natively; `engine_audio::Report`): the graph's counters, each music player's frames
    /// taken (what a `MusicFeeder` needs), and the voices that have stopped playing since the
    /// last report (pass them to `Spatializer::forget_ended`). The report is the host's: copy
    /// what must outlive the call.
    fn audio_report(&mut self, report: &Report) {
        let _ = report;
    }

    /// True to close the window (native) or stop the loop (web).
    fn wants_quit(&self) -> bool {
        false
    }

    /// Whether the game wants mouse look (track G, M5; [`crate::mouse_look`]): the host locks
    /// the pointer on a mouse click and sends raw motion as `InputEvent::MouseMotion` while the
    /// lock holds. Read every frame; false (the default) lets the pointer go, so a game turns it
    /// off under its menus.
    fn mouse_look(&self) -> bool {
        false
    }

    /// Whether the game wants text, and where its text field is in logical pixels (track G;
    /// `DECISIONS.md`, 2026-11-15, "Track G, text input"; [`crate::text_entry`]): while it
    /// does, keys that type reach the map as `InputEvent::Text` and editing keys as
    /// `InputEvent::Edit` instead of key presses, and natively the window's input method is on,
    /// its candidate box beside the area. Read every frame; `None` (the default) wants no text.
    /// A game with an M1 text field passes `Ui::text_input()` on.
    fn text_input(&self) -> Option<TextArea> {
        None
    }

    /// Where a tap could start editing a text field, in logical pixels, ahead of time (none by
    /// default). Read every frame. On the web the canvas's own tap handler focuses the hidden
    /// input when a tap lands on one, inside the tap, which an iPhone needs before it opens its
    /// keyboard (`DECISIONS.md`, 2026-11-15, "Track G, text input as built, and the web
    /// keyboard", answer 2). A game with M1 text fields passes `Ui::text_field_areas()` on.
    fn text_field_areas(&self) -> Vec<TextArea> {
        Vec::new()
    }
}
