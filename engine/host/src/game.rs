//! What a game gives the host.

use crate::gpu_choice::GraphicsPreference;
use crate::unsupported::UnsupportedText;
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;

/// How the host draws (`DECISIONS.md`, "Window surface").
#[derive(Clone, Debug, PartialEq)]
pub struct GraphicsConfig {
    /// MSAA samples: 1 or 4.
    pub samples: u32,
    /// The render scale's quality factor, 0.5 to 1 (`engine_render::scale`).
    pub quality: f64,
    /// A frame budget in milliseconds turns on dynamic resolution.
    pub dynamic_budget_ms: Option<f64>,
    pub vsync: bool,
    /// The color around the view when the window's aspect doesn't match (linear,
    /// premultiplied).
    pub bar_color: Color,
    /// Render in HDR where the device can (`engine_render::renderer::hdr_support`); 8-bit
    /// otherwise.
    pub hdr: bool,
    /// The web backend to try (`crate::gpu_choice`); the page's `?gpu=` query overrides it.
    pub preference: GraphicsPreference,
    /// The failure screen's wording (`crate::unsupported`).
    pub unsupported: UnsupportedText,
}

impl Default for GraphicsConfig {
    /// 4x MSAA, full quality, no dynamic resolution, vsync, black bars, HDR, WebGPU first.
    fn default() -> Self {
        GraphicsConfig {
            samples: 4,
            quality: 1.0,
            dynamic_budget_ms: None,
            vsync: true,
            bar_color: Color::BLACK,
            hdr: true,
            preference: GraphicsPreference::Auto,
            unsupported: UnsupportedText::default(),
        }
    }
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

    /// True to close the window (native) or stop the loop (web).
    fn wants_quit(&self) -> bool {
        false
    }
}
