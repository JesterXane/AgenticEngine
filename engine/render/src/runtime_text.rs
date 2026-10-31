//! Runtime text (`DECISIONS.md`, "Text, part b"; the `runtime-text` feature): fonts from TTF
//! or OTF bytes, shaped and laid out by cosmic-text (kerning, ligatures, marks, bidi, wrapping),
//! and glyphs rasterized by swash and turned into signed distance fields
//! ([`crate::glyphs`]), so they draw with the MSDF shader and its effects.
//!
//! Layout follows the MSDF path ([`crate::text::layout`]): text units with the size as units
//! per em, baselines a line advance apart from the named font's ascender, lines aligned in the
//! text's box, and the anchor placing the box. Fonts share one cosmic-text font system, so a
//! later font fills in characters the named one lacks.

use crate::glyphs::{distance_field, downsample, encode_field};
use crate::text::{Align, TextSpec, check_spec};
use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, SwashCache,
    SwashContent, Wrap, fontdb,
};
use std::sync::Arc;

/// How far a runtime glyph's field reaches past its edge, in em: the same as the default
/// MSDF bake (4 of 48 texels).
pub const REACH_EM: f32 = 1.0 / 12.0;

/// A glyph in a runtime font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font: fontdb::ID,
    pub glyph: u16,
}

/// A shaped glyph: the first character of its cluster, and its pen position on the baseline
/// in text units from the node's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub ch: char,
    pub key: GlyphKey,
    pub origin: (f32, f32),
}

/// A shaped text: its glyphs (whitespace left out), its box size and its line count.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedText {
    pub glyphs: Vec<ShapedGlyph>,
    pub size: (f32, f32),
    pub lines: usize,
}

/// A glyph's distance field at a size bucket: its plane rectangle in em (left, top, right,
/// bottom, y down, from the pen on the baseline), its size in texels, RGBA8 texels (the same
/// distance in red, green and blue), and its range in texels.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphField {
    pub plane: [f32; 4],
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
    pub range: f32,
}

pub struct RuntimeFonts {
    system: FontSystem,
    swash: SwashCache,
}

impl Default for RuntimeFonts {
    fn default() -> Self {
        RuntimeFonts::new()
    }
}

impl RuntimeFonts {
    /// No fonts, and no system fonts.
    pub fn new() -> Self {
        RuntimeFonts {
            system: FontSystem::new_with_locale_and_db("en-US".into(), fontdb::Database::new()),
            swash: SwashCache::new(),
        }
    }

    /// Adds a font and returns its family name.
    pub fn add(&mut self, data: Vec<u8>) -> Result<String, String> {
        let db = self.system.db_mut();
        let ids = db.load_font_source(fontdb::Source::Binary(Arc::new(data)));
        let face = ids
            .first()
            .and_then(|&id| db.face(id))
            .ok_or("the bytes aren't a font cosmic-text can read")?;
        face.families
            .first()
            .map(|(name, _)| name.clone())
            .ok_or_else(|| "the font has no family name".to_string())
    }

    fn face(&self, family: &str) -> Option<fontdb::ID> {
        self.system
            .db()
            .faces()
            .find(|f| f.families.iter().any(|(name, _)| name == family))
            .map(|f| f.id)
    }

    /// The named font's ascender and line advance (ascent plus descent plus line gap), in em.
    pub fn line_metrics(&mut self, family: &str) -> Option<(f32, f32)> {
        let id = self.face(family)?;
        let font = self.system.get_font(id, fontdb::Weight::NORMAL)?;
        let m = font.as_swash().metrics(&[]);
        let em = m.units_per_em as f32;
        Some((m.ascent / em, (m.ascent + m.descent.abs() + m.leading) / em))
    }

    /// The named font's glyph for `c` (0, its .notdef, if it has none).
    pub fn glyph_key(&mut self, family: &str, c: char) -> Option<GlyphKey> {
        let id = self.face(family)?;
        let font = self.system.get_font(id, fontdb::Weight::NORMAL)?;
        let glyph = font.as_swash().charmap().map(c);
        Some(GlyphKey { font: id, glyph })
    }

    /// Shapes and lays out `spec` in the named font. Fails for an unknown family, or a spec
    /// that fails the MSDF path's checks.
    pub fn shape(&mut self, family: &str, spec: &TextSpec) -> Result<ShapedText, String> {
        check_spec(spec, REACH_EM)?;
        let (ascender, advance) = self
            .line_metrics(family)
            .ok_or_else(|| format!("no runtime font is named {family:?}"))?;
        let size = spec.size;
        let line_advance = advance * size * spec.line_height;
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(size, line_advance));
        buffer.set_wrap(if spec.max_width.is_some() {
            Wrap::Word
        } else {
            Wrap::None
        });
        buffer.set_size(spec.max_width, None);
        buffer.set_text(
            &spec.string,
            &Attrs::new().family(Family::Name(family)),
            Shaping::Advanced,
            Some(cosmic_text::Align::Left),
        );
        buffer.shape_until_scroll(&mut self.system, false);
        let runs: Vec<_> = buffer.layout_runs().collect();
        let widths: Vec<f32> = runs.iter().map(|r| r.line_w).collect();
        let box_width = spec
            .max_width
            .unwrap_or_else(|| widths.iter().copied().fold(0.0, f32::max));
        let box_height = line_advance * runs.len() as f32;
        let origin = (-spec.anchor.0 * box_width, -spec.anchor.1 * box_height);
        let mut glyphs = Vec::new();
        for (n, run) in runs.iter().enumerate() {
            let shift = match spec.align {
                Align::Left => 0.0,
                Align::Center => (box_width - run.line_w) / 2.0,
                Align::Right => box_width - run.line_w,
            };
            let baseline = origin.1 + ascender * size + n as f32 * line_advance;
            for g in run.glyphs {
                let ch = run.text[g.start..g.end].chars().next().unwrap_or(' ');
                if ch.is_whitespace() {
                    continue;
                }
                glyphs.push(ShapedGlyph {
                    ch,
                    key: GlyphKey {
                        font: g.font_id,
                        glyph: g.glyph_id,
                    },
                    origin: (
                        origin.0 + shift + g.x + g.font_size * g.x_offset,
                        baseline + g.y - g.font_size * g.y_offset,
                    ),
                });
            }
        }
        Ok(ShapedText {
            glyphs,
            size: (box_width, box_height),
            lines: runs.len(),
        })
    }

    /// A glyph's distance field at `bucket` pixels per em: swash rasterizes it unhinted at 4x,
    /// the coverage becomes signed distances, and those shrink back to the bucket. None for a
    /// glyph with no ink.
    pub fn rasterize(&mut self, key: GlyphKey, bucket: u32) -> Option<GlyphField> {
        const OVER: u32 = 4;
        let (cache_key, _, _) = CacheKey::new(
            key.font,
            key.glyph,
            (bucket * OVER) as f32,
            (0.0, 0.0),
            fontdb::Weight::NORMAL,
            CacheKeyFlags::DISABLE_HINTING,
        );
        let image = self.swash.get_image_uncached(&mut self.system, cache_key)?;
        let place = image.placement;
        if place.width == 0 || place.height == 0 {
            return None;
        }
        let coverage: Vec<u8> = match image.content {
            SwashContent::Mask => image.data,
            SwashContent::Color | SwashContent::SubpixelMask => {
                image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect()
            }
        };
        let range = bucket as f32 / 6.0;
        let pad = OVER * ((range / 2.0).ceil() as u32 + 1);
        let round = |v: u32| v.div_ceil(OVER) * OVER;
        let size = (round(place.width + 2 * pad), round(place.height + 2 * pad));
        let mut canvas = vec![0u8; (size.0 * size.1) as usize];
        for y in 0..place.height {
            let src = (y * place.width) as usize;
            let dst = ((y + pad) * size.0 + pad) as usize;
            canvas[dst..dst + place.width as usize]
                .copy_from_slice(&coverage[src..src + place.width as usize]);
        }
        let (field, small) = downsample(&distance_field(&canvas, size), size, OVER);
        let rgba = field
            .iter()
            .flat_map(|&d| {
                let v = encode_field(d, range);
                [v, v, v, 255]
            })
            .collect();
        let per_em = (bucket * OVER) as f32;
        let left = (place.left - pad as i32) as f32 / per_em;
        // swash's top is up from the baseline; planes are y down.
        let top = -((place.top + pad as i32) as f32) / per_em;
        let em = bucket as f32;
        Some(GlyphField {
            plane: [
                left,
                top,
                left + small.0 as f32 / em,
                top + small.1 as f32 / em,
            ],
            size: small,
            rgba,
            range,
        })
    }
}
