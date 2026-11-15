//! Text input's window side (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"). A
//! game that wants text ([`crate::Game::text_input`], read every frame) has the window's input
//! method turned on, with the field's place in window pixels so the candidate box sits beside
//! it, moved when the field moves, and turned off when text is no longer wanted. Meanwhile the
//! translator gives typed keys as text ([`crate::translate::Translator::set_text_input`]).
//!
//! The logic is here, without a window, so it can be tested; the window host does what it says
//! (natively through winit's `Window::request_ime_update`).

use engine_platform::input::TextArea;
use engine_platform::viewport::Viewport;

/// A rectangle in the window's device pixels, top-left origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceArea {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the window should do with its input method.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextChange {
    /// Turn it on, the field here.
    Start(DeviceArea),
    /// The field moved.
    Move(DeviceArea),
    /// Turn it off.
    Stop,
}

/// Whether text is on, and where its field was last said to be.
#[derive(Clone, Debug)]
pub struct TextEntry {
    on: Option<DeviceArea>,
    surface_scale: f64,
}

impl Default for TextEntry {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEntry {
    /// Off, with the surface the window's size.
    pub fn new() -> Self {
        TextEntry {
            on: None,
            surface_scale: 1.0,
        }
    }

    /// The surface's size against the window's in device pixels (below 1 for a clamped web
    /// canvas), as the translator's.
    pub fn set_surface_scale(&mut self, scale: f64) {
        self.surface_scale = scale;
    }

    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    /// Each frame: what the game wants now (`None` for no text), and the viewport its area is
    /// in. Returns what changed, if anything.
    pub fn frame(&mut self, wanted: Option<TextArea>, viewport: &Viewport) -> Option<TextChange> {
        let Some(area) = wanted else {
            return self.on.take().map(|_| TextChange::Stop);
        };
        let device = self.to_device(area, viewport);
        match self.on.replace(device) {
            None => Some(TextChange::Start(device)),
            Some(before) if before != device => Some(TextChange::Move(device)),
            Some(_) => None,
        }
    }

    /// A logical area in the window's device pixels: through the viewport to the surface, then
    /// back from the surface's clamp. A coordinate that isn't finite counts as 0, and a size
    /// below 0 as 0.
    pub fn to_device(&self, area: TextArea, viewport: &Viewport) -> DeviceArea {
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (x, y) = (finite(area.x), finite(area.y));
        let (width, height) = (finite(area.width).max(0.0), finite(area.height).max(0.0));
        let (left, top) = (viewport.rect.x as f64, viewport.rect.y as f64);
        let scale = viewport.display_scale;
        let back = if self.surface_scale > 0.0 && self.surface_scale.is_finite() {
            1.0 / self.surface_scale
        } else {
            1.0
        };
        DeviceArea {
            x: (left + x * scale) * back,
            y: (top + y * scale) * back,
            width: width * scale * back,
            height: height * scale * back,
        }
    }
}
