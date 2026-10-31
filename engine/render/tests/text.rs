//! MSDF fonts and text layout: parsing the baked metrics, glyph lookup with .notdef, kerning,
//! lines, wrapping, alignment, anchors and effect limits.

use engine_render::color::Color;
use engine_render::text::{Align, Font, FontId, Outline, Shadow, TextLayout, TextSpec, layout};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");

fn font() -> Font {
    Font::parse(METRICS).unwrap_or_else(|e| panic!("{e}"))
}

fn spec(string: &str, size: f32) -> TextSpec {
    TextSpec::new(FontId(0), string, size)
}

fn laid_out(spec: &TextSpec) -> TextLayout {
    layout(&font(), spec).unwrap_or_else(|e| panic!("{e}"))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

// Parsing.

#[test]
fn the_baked_noto_sans_parses() {
    let f = font();
    assert_eq!(f.em_px, 48.0);
    assert_eq!(f.range_px, 8.0);
    assert_eq!((f.ascender, f.descender, f.line_gap), (1.069, -0.293, 0.0));
    assert_eq!(f.pages, [("noto-sans-0.msdf.png".to_string(), 1013, 313)]);
    assert!(close(f.line_advance(), 1.362));
}

#[test]
fn glyphs_have_advances_and_quads_and_missing_ones_fall_back_to_notdef() {
    let f = font();
    let a = f.glyph('A');
    assert!(a.advance > 0.5 && a.quad.is_some());
    let space = f.glyph(' ');
    assert_eq!(space.advance, 0.26);
    assert!(space.quad.is_none());
    assert_eq!(f.glyph('\u{2603}'), f.notdef());
    assert!(f.notdef().quad.is_some());
}

#[test]
fn kerning_is_looked_up_by_pair() {
    let f = font();
    assert_eq!(f.kerning('A', 'V'), -0.04);
    assert_eq!(f.kerning('I', 'I'), 0.0);
}

#[test]
fn bad_metrics_are_errors_with_their_line() {
    assert!(Font::parse("msdf 2\n").unwrap_err().contains("line 1"));
    let broken = METRICS.replacen("em-px 48", "em-px forty", 1);
    assert!(Font::parse(&broken).unwrap_err().contains("line 2"));
    let no_notdef: String = METRICS
        .lines()
        .filter(|l| !l.starts_with("glyph notdef"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(Font::parse(&no_notdef).unwrap_err().contains("notdef"));
    let bad_page = METRICS.replacen(" 0 496 208 29 43", " 3 496 208 29 43", 1);
    assert!(Font::parse(&bad_page).unwrap_err().contains("page"));
}

// Layout.

#[test]
fn glyphs_sit_on_the_baseline_and_advance_with_kerning() {
    let f = font();
    let t = laid_out(&spec("AV", 10.0));
    assert_eq!(t.glyphs.len(), 2);
    let a = f.glyph('A').quad.unwrap();
    let v = f.glyph('V').quad.unwrap();
    let baseline = 1.069 * 10.0;
    assert!(close(t.glyphs[0].rect[0], a.plane[0] * 10.0));
    assert!(close(t.glyphs[0].rect[1], baseline + a.plane[1] * 10.0));
    assert!(close(t.glyphs[0].rect[2], (a.plane[2] - a.plane[0]) * 10.0));
    let pen = (f.glyph('A').advance - 0.04) * 10.0;
    assert!(close(t.glyphs[1].rect[0], pen + v.plane[0] * 10.0));
    assert!(close(t.size.0, pen + f.glyph('V').advance * 10.0));
    assert!(close(t.size.1, 1.362 * 10.0));
    assert_eq!(t.lines, 1);
}

#[test]
fn glyph_uvs_are_their_atlas_rectangles_on_the_page() {
    let f = font();
    let t = laid_out(&spec("A", 10.0));
    let [x, y, w, h] = f.glyph('A').quad.unwrap().atlas.map(|v| v as f32);
    assert_eq!(
        t.glyphs[0].uv,
        [x / 1013.0, y / 313.0, (x + w) / 1013.0, (y + h) / 313.0]
    );
    assert_eq!(t.glyphs[0].page, 0);
}

#[test]
fn spaces_advance_without_drawing() {
    let t = laid_out(&spec("I I", 10.0));
    assert_eq!(t.glyphs.len(), 2);
    let gap = t.glyphs[1].rect[0] - t.glyphs[0].rect[0];
    let f = font();
    assert!(close(gap, (f.glyph('I').advance + 0.26) * 10.0));
}

#[test]
fn newlines_start_lines_one_line_advance_apart() {
    let mut s = spec("I\nI", 10.0);
    s.line_height = 1.5;
    let t = laid_out(&s);
    assert_eq!(t.lines, 2);
    assert!(close(
        t.glyphs[1].rect[1] - t.glyphs[0].rect[1],
        1.362 * 10.0 * 1.5
    ));
    assert!(close(t.size.1, 1.362 * 10.0 * 1.5 * 2.0));
}

#[test]
fn wrapping_breaks_at_spaces_and_lets_long_words_overflow() {
    let f = font();
    let width = |s: &str| {
        let chars: Vec<char> = s.chars().collect();
        let mut w = 0.0;
        for (i, &c) in chars.iter().enumerate() {
            w += f.glyph(c).advance;
            if let Some(&n) = chars.get(i + 1) {
                w += f.kerning(c, n);
            }
        }
        w * 10.0
    };
    let mut s = spec("aa bb cc", 10.0);
    s.max_width = Some(width("aa bb") + 0.01);
    let t = laid_out(&s);
    assert_eq!(t.lines, 2, "\"aa bb\" then \"cc\"");
    assert!(
        close(t.size.0, width("aa bb") + 0.01),
        "the box is the wrap width"
    );
    s.max_width = Some(1.0);
    let t = laid_out(&s);
    assert_eq!(t.lines, 3, "each word overflows on its own line");
}

#[test]
fn alignment_places_each_line_in_the_box() {
    let f = font();
    let mut s = spec("II\nI", 10.0);
    let left = laid_out(&s);
    s.align = Align::Right;
    let right = laid_out(&s);
    s.align = Align::Center;
    let center = laid_out(&s);
    let i = f.glyph('I').advance * 10.0;
    // The second line is one I narrower than the box.
    assert!(close(right.glyphs[2].rect[0] - left.glyphs[2].rect[0], i));
    assert!(close(
        center.glyphs[2].rect[0] - left.glyphs[2].rect[0],
        i / 2.0
    ));
    assert!(
        close(right.glyphs[0].rect[0], left.glyphs[0].rect[0]),
        "the widest line"
    );
}

#[test]
fn the_anchor_moves_the_box_around_the_origin() {
    let mut s = spec("I", 10.0);
    let plain = laid_out(&s);
    s.anchor = (0.5, 1.0);
    let anchored = laid_out(&s);
    let (w, h) = plain.size;
    assert!(close(
        anchored.glyphs[0].rect[0],
        plain.glyphs[0].rect[0] - w / 2.0
    ));
    assert!(close(
        anchored.glyphs[0].rect[1],
        plain.glyphs[0].rect[1] - h
    ));
}

#[test]
fn missing_characters_draw_notdef() {
    let f = font();
    let t = laid_out(&spec("\u{2603}", 10.0));
    let n = f.notdef().quad.unwrap();
    assert!(close(t.glyphs[0].rect[2], (n.plane[2] - n.plane[0]) * 10.0));
    assert_eq!(t.glyphs[0].ch, '\u{2603}');
}

#[test]
fn styles_are_carried_in_atlas_texels() {
    let mut s = spec("I", 24.0);
    s.color = Color::linear(1.0, 0.5, 0.0, 1.0);
    s.outline = Some(Outline {
        width: 1.0,
        color: Color::BLACK,
    });
    s.shadow = Some(Shadow {
        offset: (2.0, 3.0),
        blur: 0.5,
        color: Color::linear(0.0, 0.0, 0.0, 0.5),
    });
    let t = laid_out(&s);
    // 48 texels per em over 24 units per em.
    assert_eq!(t.texels_per_unit, 2.0);
    assert_eq!(t.range, 8.0);
    assert_eq!(t.color, s.color);
    assert_eq!(t.outline, Some((Color::BLACK, 2.0)));
    assert_eq!(t.shadow, Some((s.shadow.unwrap().color, (2.0, 3.0), 1.0)));
}

#[test]
fn sizes_line_heights_and_effects_are_checked() {
    let f = font();
    for (size, line_height) in [(0.0, 1.0), (-1.0, 1.0), (10.0, 0.0), (f32::NAN, 1.0)] {
        let mut s = spec("I", size);
        s.line_height = line_height;
        assert!(layout(&f, &s).is_err(), "{size} {line_height}");
    }
    // The field reaches 4 texels past an edge: 4 / 48 em, so 2 units at size 24.
    let mut s = spec("I", 24.0);
    s.outline = Some(Outline {
        width: 2.0,
        color: Color::BLACK,
    });
    assert!(layout(&f, &s).is_ok());
    s.outline = Some(Outline {
        width: 2.01,
        color: Color::BLACK,
    });
    assert!(layout(&f, &s).unwrap_err().contains("range"));
    s.outline = Some(Outline {
        width: 1.5,
        color: Color::BLACK,
    });
    s.shadow = Some(Shadow {
        offset: (0.0, 0.0),
        blur: 0.6,
        color: Color::BLACK,
    });
    assert!(
        layout(&f, &s).unwrap_err().contains("range"),
        "outline and blur together"
    );
}
