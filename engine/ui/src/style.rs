//! Rectangles, settings and the look, all passed in by the game in code (`DECISIONS.md`, "Track
//! G, M1 UI ...": styled in code now, from data once M15 lands).

use engine_platform::viewport::Insets;
use engine_render::color::Color;
use engine_render::scene::{Rect as Source, TextureId};
use engine_render::text::{FontId, Outline, Shadow};

/// A rectangle in logical viewport pixels, top-left origin, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// Whether `(x, y)` is inside: left and top edges in, right and bottom out.
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Smaller by `insets` on each side, never below zero size.
    pub fn inset(&self, insets: Insets) -> Rect {
        Rect {
            x: self.x + insets.left,
            y: self.y + insets.top,
            width: (self.width - insets.left - insets.right).max(0.0),
            height: (self.height - insets.top - insets.bottom).max(0.0),
        }
    }

    /// Bigger by `by` on every side.
    pub fn outset(&self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    /// Whether `other` lies wholly inside, within a hair for rounding.
    pub fn encloses(&self, other: &Rect) -> bool {
        const HAIR: f64 = 1e-6;
        other.x >= self.x - HAIR
            && other.y >= self.y - HAIR
            && other.right() <= self.right() + HAIR
            && other.bottom() <= self.bottom() + HAIR
    }
}

/// The player's UI scale and text size (`DECISIONS.md`: text size 0.75 to 2.0 and UI scale
/// 0.75 to 1.5, passed in and saved by the game). UI scale grows everything; text size grows
/// text only, and layouts reflow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiSettings {
    ui_scale: f64,
    text_size: f64,
}

impl UiSettings {
    pub const UI_SCALE: (f64, f64) = (0.75, 1.5);
    pub const TEXT_SIZE: (f64, f64) = (0.75, 2.0);

    /// Both at 1.
    pub const DEFAULT: UiSettings = UiSettings {
        ui_scale: 1.0,
        text_size: 1.0,
    };

    /// The settings, each clamped to its range (a value that isn't finite becomes 1).
    pub fn new(ui_scale: f64, text_size: f64) -> UiSettings {
        let clamp =
            |v: f64, (lo, hi): (f64, f64)| if v.is_finite() { v.clamp(lo, hi) } else { 1.0 };
        UiSettings {
            ui_scale: clamp(ui_scale, Self::UI_SCALE),
            text_size: clamp(text_size, Self::TEXT_SIZE),
        }
    }

    pub fn ui_scale(&self) -> f64 {
        self.ui_scale
    }

    pub fn text_size(&self) -> f64 {
        self.text_size
    }

    /// The bytes a game saves under its settings key: `"<ui scale> <text size>"`.
    pub fn to_bytes(&self) -> Vec<u8> {
        format!("{} {}", self.ui_scale, self.text_size).into_bytes()
    }

    /// Settings saved by [`UiSettings::to_bytes`]; `None` for anything else. Values out of
    /// range are clamped, as by [`UiSettings::new`].
    pub fn from_bytes(bytes: &[u8]) -> Option<UiSettings> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut fields = text.split(' ');
        let ui_scale: f64 = fields.next()?.parse().ok()?;
        let text_size: f64 = fields.next()?.parse().ok()?;
        if fields.next().is_some() || !ui_scale.is_finite() || !text_size.is_finite() {
            return None;
        }
        Some(UiSettings::new(ui_scale, text_size))
    }
}

impl Default for UiSettings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A sprite from an atlas: its texture, source rectangle in texels, and tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteStyle {
    pub texture: TextureId,
    pub source: Source,
    pub tint: Color,
}

/// A nine-slice panel drawn from nine sprites of one source rectangle: corners keep their size,
/// edges stretch one way, the middle both. `border` is in texels; `scale` is logical pixels per
/// texel at UI scale 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NineSlice {
    pub texture: TextureId,
    pub source: Source,
    pub border: Insets,
    pub scale: f64,
    pub tint: Color,
}

/// How a text looks: its baked font, size (logical pixels per em at UI scale and text size 1),
/// color (linear, premultiplied), line height and effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font: FontId,
    pub size: f32,
    pub color: Color,
    pub line_height: f32,
    pub outline: Option<Outline>,
    pub shadow: Option<Shadow>,
}

impl TextStyle {
    pub fn new(font: FontId, size: f32, color: Color) -> TextStyle {
        TextStyle {
            font,
            size,
            color,
            line_height: 1.0,
            outline: None,
            shadow: None,
        }
    }
}

/// A button's panel in each state, and its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonLook {
    pub normal: NineSlice,
    pub hover: NineSlice,
    pub pressed: NineSlice,
    pub disabled: NineSlice,
    pub text: TextStyle,
    pub disabled_text: Color,
    /// Between the panel's edge and the text, in logical pixels at UI scale 1.
    pub padding: Insets,
}

/// A toggle: a box (off or on) and its text beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToggleLook {
    pub off: SpriteStyle,
    pub on: SpriteStyle,
    pub box_size: f64,
    pub gap: f64,
    pub text: TextStyle,
}

/// A slider: a track, the filled part up to the value, and a knob.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderLook {
    pub track: NineSlice,
    pub fill: NineSlice,
    pub knob: SpriteStyle,
    pub width: f64,
    pub height: f64,
    pub knob_size: f64,
}

/// A choice: left and right arrows around the current option's text, which is as wide as the
/// widest option.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChoiceLook {
    pub left: SpriteStyle,
    pub right: SpriteStyle,
    pub arrow_size: f64,
    pub gap: f64,
    pub text: TextStyle,
}

/// A text field's look, given with the field itself ([`crate::Spec::text_field`]) so the
/// [`Theme`] games already build stays as it is: its text's style, and the caret, a sprite
/// stretched to `caret_width` (logical pixels at UI scale 1) by the text's line height, and the
/// underline under text an input method is composing, a sprite stretched along it
/// `underline_height` tall at the line's bottom. The field's panel is its
/// [`crate::Spec::background`], like any widget's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFieldLook {
    pub text: TextStyle,
    pub caret: SpriteStyle,
    pub caret_width: f64,
    pub underline: SpriteStyle,
    pub underline_height: f64,
}

/// The whole look, passed in by the game. Lengths are logical pixels at UI scale 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub label: TextStyle,
    pub button: ButtonLook,
    pub toggle: ToggleLook,
    pub slider: SliderLook,
    pub choice: ChoiceLook,
    /// Drawn around the focused widget while the player navigates with keys or a pad.
    pub focus_ring: NineSlice,
    /// How far the ring sits outside the widget.
    pub ring_margin: f64,
    /// Fixed steps the ring takes to glide to a newly focused widget (0 jumps).
    pub ring_steps: u32,
    /// How far a press may move before it no longer counts as a tap (it cancels, or drags a
    /// scroll list).
    pub drag_cancel: f64,
}

impl Theme {
    /// Every sub-rectangle the theme draws from, each nine-slice as its whole source (its nine
    /// pieces are meant to meet), for the gutter lint
    /// (`engine_render::atlas::AtlasBuilder::gutter_lints`): the button's four panels, the
    /// toggle's two boxes, the slider's track, fill and knob, the choice's arrows and the focus
    /// ring.
    pub fn sources(&self) -> Vec<(TextureId, Source)> {
        let b = &self.button;
        let nine = [b.normal, b.hover, b.pressed, b.disabled].map(|n| (n.texture, n.source));
        let (t, s, c) = (&self.toggle, &self.slider, &self.choice);
        let mut sources = nine.to_vec();
        sources.extend([
            (t.off.texture, t.off.source),
            (t.on.texture, t.on.source),
            (s.track.texture, s.track.source),
            (s.fill.texture, s.fill.source),
            (s.knob.texture, s.knob.source),
            (c.left.texture, c.left.source),
            (c.right.texture, c.right.source),
            (self.focus_ring.texture, self.focus_ring.source),
        ]);
        sources
    }
}
