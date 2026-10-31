//! Runtime text (`runtime-text` feature): fonts from TTF bytes, shaping and layout with
//! cosmic-text (kerning, ligatures, marks, wrapping, alignment, fallback), and glyph fields
//! rasterized by swash and turned into signed distances.

#![cfg(feature = "runtime-text")]

use engine_render::color::Color;
use engine_render::runtime_text::{RuntimeFonts, ShapedText};
use engine_render::text::{Align, Font, FontId, Outline, TextSpec};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const NOTO: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
const RUNIC: &[u8] = include_bytes!("../../../assets/fonts/runic/NotoSansRunic-Regular.ttf");
const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");

fn fonts() -> RuntimeFonts {
    let mut fonts = RuntimeFonts::new();
    assert_eq!(fonts.add(NOTO.to_vec()).unwrap(), "Noto Sans");
    fonts
}

fn shape(fonts: &mut RuntimeFonts, spec: &TextSpec) -> ShapedText {
    fonts
        .shape("Noto Sans", spec)
        .unwrap_or_else(|e| panic!("{e}"))
}

fn spec(string: &str, size: f32) -> TextSpec {
    TextSpec::new(FontId(0), string, size)
}

fn baked() -> Font {
    Font::parse(METRICS).unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn bad_font_bytes_and_unknown_families_are_errors() {
    let mut fonts = RuntimeFonts::new();
    assert!(fonts.add(b"not a font".to_vec()).is_err());
    let err = fonts.shape("Noto Sans", &spec("hi", 10.0)).unwrap_err();
    assert!(err.contains("Noto Sans"), "{err}");
}

#[test]
fn line_metrics_match_the_baked_font() {
    let mut fonts = fonts();
    let (ascender, advance) = fonts.line_metrics("Noto Sans").unwrap();
    let b = baked();
    assert!(close(ascender, b.ascender));
    assert!(close(advance, b.line_advance()));
}

#[test]
fn shaping_applies_kerning() {
    let mut fonts = fonts();
    let t = shape(&mut fonts, &spec("AV", 10.0));
    assert_eq!(t.glyphs.len(), 2);
    let b = baked();
    let first_baseline = b.ascender * 10.0;
    assert!(close(t.glyphs[0].origin.0, 0.0));
    assert!(close(t.glyphs[0].origin.1, first_baseline));
    let kerned = (b.glyph('A').advance + b.kerning('A', 'V')) * 10.0;
    assert!(close(t.glyphs[1].origin.0, kerned), "{:?}", t.glyphs[1]);
    assert!(close(t.size.0, kerned + b.glyph('V').advance * 10.0));
    assert!(close(t.size.1, b.line_advance() * 10.0));
}

#[test]
fn f_and_i_form_a_ligature() {
    let mut fonts = fonts();
    let t = shape(&mut fonts, &spec("fi", 10.0));
    assert_eq!(t.glyphs.len(), 1, "{:?}", t.glyphs);
    assert_eq!(t.glyphs[0].ch, 'f');
}

#[test]
fn a_combining_accent_sits_over_its_letter() {
    let mut fonts = fonts();
    let t = shape(&mut fonts, &spec("e\u{301}", 10.0));
    let e_advance = baked().glyph('e').advance * 10.0;
    match t.glyphs.as_slice() {
        // A precomposed é is fine too.
        [single] => assert_eq!(single.ch, 'e'),
        [e, accent] => {
            assert_ne!(e.key, accent.key);
            assert!(accent.origin.0 >= e.origin.0 - 1e-3);
            assert!(accent.origin.0 <= e.origin.0 + e_advance, "{accent:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn newlines_and_line_height_space_the_baselines() {
    let mut fonts = fonts();
    let mut s = spec("I\nI", 10.0);
    s.line_height = 1.5;
    let t = shape(&mut fonts, &s);
    assert_eq!(t.lines, 2);
    let gap = t.glyphs[1].origin.1 - t.glyphs[0].origin.1;
    assert!(close(gap, baked().line_advance() * 10.0 * 1.5));
}

#[test]
fn wrapping_breaks_at_spaces_and_long_words_overflow() {
    let mut fonts = fonts();
    let one_line = shape(&mut fonts, &spec("aa bb", 10.0)).size.0;
    let mut s = spec("aa bb cc", 10.0);
    s.max_width = Some(one_line + 0.01);
    let t = shape(&mut fonts, &s);
    assert_eq!(t.lines, 2);
    assert!(
        close(t.size.0, one_line + 0.01),
        "the box is the wrap width"
    );
    s.max_width = Some(1.0);
    assert_eq!(shape(&mut fonts, &s).lines, 3);
}

#[test]
fn alignment_and_anchor_match_the_msdf_layout() {
    let mut fonts = fonts();
    let mut s = spec("II\nI", 10.0);
    let left = shape(&mut fonts, &s);
    s.align = Align::Right;
    let right = shape(&mut fonts, &s);
    let i = baked().glyph('I').advance * 10.0;
    assert!(close(right.glyphs[2].origin.0 - left.glyphs[2].origin.0, i));
    s.align = Align::Left;
    s.anchor = (0.5, 1.0);
    let anchored = shape(&mut fonts, &s);
    assert!(close(anchored.glyphs[0].origin.0, -left.size.0 / 2.0));
    assert!(close(
        anchored.glyphs[0].origin.1,
        left.glyphs[0].origin.1 - left.size.1
    ));
}

#[test]
fn later_fonts_fill_in_missing_characters() {
    let mut fonts = fonts();
    let alone = shape(&mut fonts, &spec("a\u{16A0}", 10.0));
    assert_eq!(
        alone.glyphs[1].key.glyph, 0,
        "Noto Sans has no runes: .notdef"
    );
    assert_eq!(fonts.add(RUNIC.to_vec()).unwrap(), "Noto Sans Runic");
    let both = shape(&mut fonts, &spec("a\u{16A0}", 10.0));
    assert_ne!(both.glyphs[1].key.glyph, 0);
    assert_ne!(both.glyphs[1].key.font, both.glyphs[0].key.font);
    assert_eq!(both.glyphs[1].ch, '\u{16A0}');
}

#[test]
fn specs_are_checked_like_msdf_text() {
    let mut fonts = fonts();
    assert!(fonts.shape("Noto Sans", &spec("I", 0.0)).is_err());
    let mut s = spec("I", 24.0);
    s.outline = Some(Outline {
        width: 2.01,
        color: Color::BLACK,
    });
    let err = fonts.shape("Noto Sans", &s).unwrap_err();
    assert!(err.contains("range"), "{err}");
}

#[test]
fn glyphs_rasterize_to_distance_fields_at_a_bucket() {
    let mut fonts = fonts();
    let t = shape(&mut fonts, &spec("I ", 10.0));
    assert_eq!(t.glyphs.len(), 1, "the space draws nothing");
    let field = fonts.rasterize(t.glyphs[0].key, 32).unwrap();
    // The field reaches 1/12 em: 32 / 12 texels, so a range of 32 / 6.
    assert!(close(field.range, 32.0 / 6.0));
    let (w, h) = field.size;
    assert_eq!(field.rgba.len(), (w * h * 4) as usize);
    let texel = |x: u32, y: u32| field.rgba[((y * w + x) * 4) as usize];
    // The stem's middle is about 0.04 em in, and the range is 1/6 em: about 0.74, so 190.
    let middle = texel(w / 2, h / 2);
    assert!((170..=210).contains(&middle), "inside the stem: {middle}");
    assert!(texel(0, 0) < 30, "the padding is outside");
    let [l, t_, r, b] = field.plane;
    assert!(close((r - l) * 32.0, w as f32) && close((b - t_) * 32.0, h as f32));
    assert!(
        t_ < -0.7,
        "the I's top is above the baseline: {:?}",
        field.plane
    );
}

#[test]
fn glyphs_without_ink_have_no_field() {
    let mut fonts = fonts();
    let space = fonts.glyph_key("Noto Sans", ' ').unwrap();
    assert!(fonts.rasterize(space, 32).is_none());
}
