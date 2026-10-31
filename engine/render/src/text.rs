//! MSDF text (`DECISIONS.md`, "Text, part a"): fonts baked offline by `cargo xtask bake-font`,
//! and text layout.
//!
//! A baked font is a metrics text file plus page PNGs of multi-channel signed distances. The
//! metrics file is line based:
//!
//! ```text
//! agentic-msdf 1
//! em-px 48                  texels per em
//! range-px 8                distance range in texels (the field reaches half of it)
//! ascender 1.069            em units, y up, as in the font
//! descender -0.293
//! line-gap 0
//! page <file> <w> <h>       one per page
//! glyph <code point | notdef> <advance> [<left> <top> <right> <bottom> <page> <x> <y> <w> <h>]
//! kern <code point> <code point> <adjustment>
//! ```
//!
//! Layout ([`layout`]) places glyphs on baselines in text units, where the text's size is
//! units per em: advances plus kerning, explicit newlines, greedy wrapping at spaces, and
//! alignment and an anchor within the text's box.

use crate::color::Color;
use std::collections::HashMap;

/// A font registered with the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u32);

/// Where a glyph's quad is: its plane rectangle in em units (left, top, right, bottom, y down,
/// from the pen on the baseline), and its page and atlas rectangle (x, y, width, height) in
/// texels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphQuad {
    pub plane: [f32; 4],
    pub page: u32,
    pub atlas: [u32; 4],
}

/// A glyph's advance in em units, and its quad unless it draws nothing (a space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub advance: f32,
    pub quad: Option<GlyphQuad>,
}

/// A baked MSDF font's metrics.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub em_px: f32,
    pub range_px: f32,
    pub ascender: f32,
    pub descender: f32,
    pub line_gap: f32,
    /// Each page's file name and size.
    pub pages: Vec<(String, u32, u32)>,
    glyphs: HashMap<char, Glyph>,
    notdef: Glyph,
    kerning: HashMap<(char, char), f32>,
}

fn number<T: std::str::FromStr>(field: Option<&str>) -> Result<T, String> {
    let field = field.ok_or("a field is missing")?;
    field
        .parse()
        .map_err(|_| format!("{field:?} isn't a number"))
}

fn code_point(field: Option<&str>) -> Result<char, String> {
    let n: u32 = number(field)?;
    char::from_u32(n).ok_or_else(|| format!("{n} isn't a character"))
}

impl Font {
    /// Parses a baked font's metrics file. Errors name their line.
    pub fn parse(metrics: &str) -> Result<Font, String> {
        let mut font = Font {
            em_px: 0.0,
            range_px: 0.0,
            ascender: 0.0,
            descender: 0.0,
            line_gap: 0.0,
            pages: Vec::new(),
            glyphs: HashMap::new(),
            notdef: Glyph {
                advance: 0.0,
                quad: None,
            },
            kerning: HashMap::new(),
        };
        let mut has_notdef = false;
        for (i, line) in metrics.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", i + 1);
            if i == 0 {
                if line != "agentic-msdf 1" {
                    return Err(at(format!("expected \"agentic-msdf 1\", not {line:?}")));
                }
                continue;
            }
            let mut fields = line.split(' ');
            let key = fields.next().unwrap_or("");
            let mut parsed = || -> Result<(), String> {
                match key {
                    "em-px" => font.em_px = number(fields.next())?,
                    "range-px" => font.range_px = number(fields.next())?,
                    "ascender" => font.ascender = number(fields.next())?,
                    "descender" => font.descender = number(fields.next())?,
                    "line-gap" => font.line_gap = number(fields.next())?,
                    "page" => {
                        let name = fields.next().ok_or("a page needs a file")?.to_string();
                        font.pages
                            .push((name, number(fields.next())?, number(fields.next())?));
                    }
                    "glyph" => {
                        let id = fields.next().ok_or("a glyph needs a code point")?;
                        let advance = number(fields.next())?;
                        let rest: Vec<&str> = fields.by_ref().collect();
                        let quad = match rest.len() {
                            0 => None,
                            9 => {
                                let f = |k: usize| number::<f32>(Some(rest[k]));
                                let n = |k: usize| number::<u32>(Some(rest[k]));
                                let page = n(4)?;
                                let &(_, w, h) = font
                                    .pages
                                    .get(page as usize)
                                    .ok_or(format!("page {page} isn't listed"))?;
                                let atlas = [n(5)?, n(6)?, n(7)?, n(8)?];
                                if atlas[0] + atlas[2] > w || atlas[1] + atlas[3] > h {
                                    return Err(format!("{atlas:?} is off page {page}"));
                                }
                                Some(GlyphQuad {
                                    plane: [f(0)?, f(1)?, f(2)?, f(3)?],
                                    page,
                                    atlas,
                                })
                            }
                            n => return Err(format!("a glyph has 2 or 11 fields, not {}", n + 2)),
                        };
                        let glyph = Glyph { advance, quad };
                        if id == "notdef" {
                            font.notdef = glyph;
                            has_notdef = true;
                        } else {
                            font.glyphs.insert(code_point(Some(id))?, glyph);
                        }
                    }
                    "kern" => {
                        let pair = (code_point(fields.next())?, code_point(fields.next())?);
                        font.kerning.insert(pair, number(fields.next())?);
                    }
                    "" => {}
                    other => return Err(format!("unknown line {other:?}")),
                }
                Ok(())
            };
            parsed().map_err(at)?;
        }
        if metrics.is_empty() {
            return Err("line 1: the metrics are empty".into());
        }
        if !has_notdef {
            return Err("the font has no notdef glyph".into());
        }
        if !(font.em_px > 0.0 && font.range_px > 0.0) {
            return Err("em-px and range-px must be positive".into());
        }
        Ok(font)
    }

    /// The glyph for `c`, or [`Font::notdef`] if the font doesn't have it.
    pub fn glyph(&self, c: char) -> &Glyph {
        self.glyphs.get(&c).unwrap_or(&self.notdef)
    }

    pub fn notdef(&self) -> &Glyph {
        &self.notdef
    }

    /// The adjustment to `a`'s advance when `b` follows, in em units.
    pub fn kerning(&self, a: char, b: char) -> f32 {
        self.kerning.get(&(a, b)).copied().unwrap_or(0.0)
    }

    /// Baseline to baseline, in em units.
    pub fn line_advance(&self) -> f32 {
        self.ascender - self.descender + self.line_gap
    }

    /// How far past a glyph's edge the field reaches, in em units.
    pub fn reach(&self) -> f32 {
        self.range_px / 2.0 / self.em_px
    }

    /// A line's width in em units: advances plus kerning between its characters.
    fn width(&self, line: &[char]) -> f32 {
        let mut w = 0.0;
        for (i, &c) in line.iter().enumerate() {
            w += self.glyph(c).advance;
            if let Some(&next) = line.get(i + 1) {
                w += self.kerning(c, next);
            }
        }
        w
    }
}

/// Where each line sits in the text's box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// An outline `width` text units wide around the glyphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub width: f32,
    pub color: Color,
}

/// A copy of the glyphs (and outline) behind them, moved by `offset` and softened over `blur`
/// text units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset: (f32, f32),
    pub blur: f32,
    pub color: Color,
}

/// A text to lay out: `size` is text units per em; `max_width` wraps lines at spaces;
/// `line_height` scales the font's line advance; `anchor` (0 to 1 each way) is the point of
/// the text's box placed at the node's origin. Colors are linear and premultiplied.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpec {
    pub font: FontId,
    pub string: String,
    pub size: f32,
    pub color: Color,
    pub align: Align,
    pub max_width: Option<f32>,
    pub line_height: f32,
    pub anchor: (f32, f32),
    pub outline: Option<Outline>,
    pub shadow: Option<Shadow>,
}

impl TextSpec {
    /// White, left-aligned, unwrapped, line height 1, anchored at the top left, no effects.
    pub fn new(font: FontId, string: &str, size: f32) -> Self {
        TextSpec {
            font,
            string: string.into(),
            size,
            color: Color::WHITE,
            align: Align::Left,
            max_width: None,
            line_height: 1.0,
            anchor: (0.0, 0.0),
            outline: None,
            shadow: None,
        }
    }
}

/// A drawn glyph: its character, its quad (x, y, width, height) in text units from the
/// node's origin, its font page, and its page UVs (left, top, right, bottom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedGlyph {
    pub ch: char,
    pub rect: [f32; 4],
    pub page: u32,
    pub uv: [f32; 4],
}

/// A laid-out text: its drawn glyphs, its box size, its line count, and its style for the
/// shader. Outline width and shadow blur are in atlas texels (`texels_per_unit` per text
/// unit); the shadow offset is in text units; `range` is the font's distance range in texels.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    pub glyphs: Vec<PlacedGlyph>,
    pub size: (f32, f32),
    pub lines: usize,
    pub color: Color,
    pub outline: Option<(Color, f32)>,
    pub shadow: Option<(Color, (f32, f32), f32)>,
    pub texels_per_unit: f32,
    pub range: f32,
}

/// Checks a spec's size and line height, and that its outline plus shadow blur stay within
/// `reach` em of the glyph edges (how far the font's field extends).
pub(crate) fn check_spec(spec: &TextSpec, reach: f32) -> Result<(), String> {
    let size = spec.size;
    if !(size.is_finite() && size > 0.0) {
        return Err(format!("the text size must be positive, not {size}"));
    }
    if !(spec.line_height.is_finite() && spec.line_height > 0.0) {
        return Err(format!(
            "the line height must be positive, not {}",
            spec.line_height
        ));
    }
    let outline = spec.outline.map_or(0.0, |o| o.width);
    let blur = spec.shadow.map_or(0.0, |s| s.blur);
    let reach = reach * size;
    if outline < 0.0 || blur < 0.0 || outline + blur > reach + 1e-6 {
        return Err(format!(
            "an outline of {outline} and shadow blur of {blur} exceed the font's range: at \
             most {reach} together at size {size}"
        ));
    }
    Ok(())
}

/// Splits a paragraph into lines no wider than `max` em units, breaking at spaces. A word
/// wider than `max` gets a line of its own.
fn wrap(font: &Font, paragraph: &str, max: Option<f32>) -> Vec<Vec<char>> {
    let Some(max) = max else {
        return vec![paragraph.chars().collect()];
    };
    let mut lines = Vec::new();
    let mut line: Vec<char> = Vec::new();
    for word in paragraph.split(' ') {
        let mut candidate = line.clone();
        if !candidate.is_empty() {
            candidate.push(' ');
        }
        candidate.extend(word.chars());
        if !line.is_empty() && font.width(&candidate) > max {
            lines.push(std::mem::take(&mut line));
            line.extend(word.chars());
        } else {
            line = candidate;
        }
    }
    lines.push(line);
    lines
}

/// Lays `spec` out in `font`. Fails for a non-positive size or line height, or an outline
/// and shadow blur wider than the font's field reaches ([`Font::reach`]).
pub fn layout(font: &Font, spec: &TextSpec) -> Result<TextLayout, String> {
    check_spec(spec, font.reach())?;
    let size = spec.size;
    let max = spec.max_width.map(|w| w / size);
    let lines: Vec<Vec<char>> = spec
        .string
        .split('\n')
        .flat_map(|paragraph| wrap(font, paragraph, max))
        .collect();
    let widths: Vec<f32> = lines.iter().map(|l| font.width(l) * size).collect();
    let box_width = spec
        .max_width
        .unwrap_or_else(|| widths.iter().copied().fold(0.0, f32::max));
    let line_advance = font.line_advance() * size * spec.line_height;
    let box_height = line_advance * lines.len() as f32;
    let origin = (-spec.anchor.0 * box_width, -spec.anchor.1 * box_height);
    let mut glyphs = Vec::new();
    for (n, (line, &width)) in lines.iter().zip(&widths).enumerate() {
        let shift = match spec.align {
            Align::Left => 0.0,
            Align::Center => (box_width - width) / 2.0,
            Align::Right => box_width - width,
        };
        let baseline = origin.1 + font.ascender * size + n as f32 * line_advance;
        let mut pen = origin.0 + shift;
        for (i, &c) in line.iter().enumerate() {
            let glyph = font.glyph(c);
            if let Some(q) = glyph.quad {
                let (_, pw, ph) = font.pages[q.page as usize];
                let [x, y, w, h] = q.atlas.map(|v| v as f32);
                let (pw, ph) = (pw as f32, ph as f32);
                let [l, t, r, b] = q.plane;
                glyphs.push(PlacedGlyph {
                    ch: c,
                    rect: [
                        pen + l * size,
                        baseline + t * size,
                        (r - l) * size,
                        (b - t) * size,
                    ],
                    page: q.page,
                    uv: [x / pw, y / ph, (x + w) / pw, (y + h) / ph],
                });
            }
            pen += glyph.advance * size;
            if let Some(&next) = line.get(i + 1) {
                pen += font.kerning(c, next) * size;
            }
        }
    }
    let texels_per_unit = font.em_px / size;
    Ok(TextLayout {
        glyphs,
        size: (box_width, box_height),
        lines: lines.len(),
        color: spec.color,
        outline: spec.outline.map(|o| (o.color, o.width * texels_per_unit)),
        shadow: spec
            .shadow
            .map(|s| (s.color, s.offset, s.blur * texels_per_unit)),
        texels_per_unit,
        range: font.range_px,
    })
}
