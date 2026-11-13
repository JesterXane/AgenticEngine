//! Text measured headless with the same layout the renderer draws (`engine_render::text::layout`),
//! so layouts are exact without a GPU.

use crate::style::TextStyle;
use engine_render::text::{Align, Font, FontId, TextSpec, layout};
use std::collections::HashMap;

/// The baked fonts the UI's texts use, by the ids the game added them to the renderer with.
#[derive(Clone, Debug, Default)]
pub struct Fonts {
    fonts: HashMap<FontId, Font>,
}

/// A measured text: its box, and how far its glyphs' advances reach right (past the box when
/// a word is longer than the wrap width).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub width: f64,
    pub height: f64,
    pub ink_right: f64,
}

impl Fonts {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, id: FontId, font: Font) {
        self.fonts.insert(id, font);
    }

    pub fn get(&self, id: FontId) -> Option<&Font> {
        self.fonts.get(&id)
    }

    /// The spec the renderer is given for `string` in `style` at `scale` (UI scale times text
    /// size), wrapped at `max_width` if set.
    pub fn spec(
        style: &TextStyle,
        string: &str,
        scale: f64,
        align: Align,
        max_width: Option<f64>,
    ) -> TextSpec {
        let mut spec = TextSpec::new(style.font, string, style.size * scale as f32);
        spec.color = style.color;
        spec.align = align;
        spec.max_width = max_width.map(|w| w.max(0.0) as f32);
        spec.line_height = style.line_height;
        spec.outline = style.outline;
        spec.shadow = style.shadow;
        spec
    }

    /// The size `spec` lays out at; zero for a font that isn't added or a spec that can't lay
    /// out (a UI never fails to build over a text).
    pub fn measure(&self, spec: &TextSpec) -> Measured {
        let Some(font) = self.fonts.get(&spec.font) else {
            return Measured::default();
        };
        match layout(font, spec) {
            Ok(laid) => {
                // Each glyph reaches to its pen position plus its advance, the same measure
                // as the box's width, so a fitted box holds its text. Not the quad's right
                // edge: that carries the distance field's margin (half the font's range) and
                // a glyph's normal overhang, which a fitted box was never sized for.
                let ink_right = laid
                    .glyphs
                    .iter()
                    .map(|g| {
                        let glyph = font.glyph(g.ch);
                        let left = glyph.quad.map_or(0.0, |q| q.plane[0]);
                        (g.rect[0] + (glyph.advance - left) * spec.size) as f64
                    })
                    .fold(laid.size.0 as f64, f64::max);
                Measured {
                    width: laid.size.0 as f64,
                    height: laid.size.1 as f64,
                    ink_right,
                }
            }
            Err(_) => Measured::default(),
        }
    }
}
