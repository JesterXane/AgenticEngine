//! `cargo xtask bake-font`: offline MSDF font atlases (`DECISIONS.md`, "Text, part a").

use std::path::Path;

/// The engine's default font and where its bake goes, relative to the repo root.
pub const NOTO_SANS: &str = "assets/fonts/NotoSans-Regular.ttf";
pub const NOTO_SANS_OUT: &str = "assets/fonts/noto-sans";
/// From `notofonts/notofonts.github.io` at commit 28b15b4b (2024-11-21), unhinted.
pub const NOTO_SANS_SHA256: &str =
    "f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8";

/// Glyph pixels per em, and the distance range in pixels (my judgment, approved).
pub const EM_PX: f64 = 48.0;
pub const RANGE_PX: f64 = 8.0;
/// Atlas pages are at most this big.
pub const PAGE_LIMIT: u32 = 1024;

/// A baked font: the metrics text and each page's PNG bytes, with their file names.
pub struct Baked {
    pub metrics: String,
    pub pages: Vec<(String, Vec<u8>)>,
}

/// ASCII, Latin-1 and common punctuation (dashes, curly quotes, bullet, ellipsis, euro).
pub fn default_chars() -> Vec<char> {
    let punctuation = [
        '\u{2013}', '\u{2014}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}',
        '\u{2026}', '\u{20AC}',
    ];
    (' '..='~')
        .chain('\u{A0}'..='\u{FF}')
        .chain(punctuation)
        .collect()
}

/// One glyph's distance field, in texels, with its plane rectangle in em units (y down,
/// from the pen on the baseline).
struct Field {
    plane: [f64; 4],
    size: (u32, u32),
    rgb: Vec<u8>,
}

/// Renders a glyph's MSDF at [`EM_PX`] with a [`RANGE_PX`] range, padded by half the range so
/// the field fades out fully inside the bitmap. None for glyphs with no outline.
fn field(face: &ttf_parser::Face, glyph: ttf_parser::GlyphId) -> Option<Field> {
    use fdsm::bezier::scanline::FillRule;
    use fdsm::correct_error::{ErrorCorrectionConfig, correct_error_msdf};
    use fdsm::generate::generate_msdf;
    use fdsm::render::correct_sign_msdf;
    use fdsm::shape::Shape;
    use fdsm::transform::Transform;

    let bbox = face.glyph_bounding_box(glyph)?;
    let mut shape = fdsm_ttf_parser::load_shape_from_face(face, glyph)?;
    let scale = EM_PX / face.units_per_em() as f64;
    let pad = RANGE_PX / 2.0;
    // Bitmap edges in pixels, y down: the font's y axis points up.
    let left = (bbox.x_min as f64 * scale).floor() - pad;
    let right = (bbox.x_max as f64 * scale).ceil() + pad;
    let top = (-bbox.y_max as f64 * scale).floor() - pad;
    let bottom = (-bbox.y_min as f64 * scale).ceil() + pad;
    let size = ((right - left) as u32, (bottom - top) as u32);
    let transform = nalgebra::Affine2::from_matrix_unchecked(nalgebra::Matrix3::new(
        scale, 0.0, -left, 0.0, -scale, -top, 0.0, 0.0, 1.0,
    ));
    shape.transform(&transform);
    // fdsm's README uses this corner threshold and any fixed seed keeps the bake repeatable.
    let colored = Shape::edge_coloring_simple(shape, 0.03, 69441337420);
    let prepared = colored.prepare();
    let mut msdf = image::Rgb32FImage::new(size.0, size.1);
    generate_msdf(&prepared, RANGE_PX, &mut msdf);
    // Error correction has to come before sign correction (fdsm's docs).
    let config = ErrorCorrectionConfig::default();
    correct_error_msdf(&mut msdf, &colored, &prepared, RANGE_PX, &config);
    correct_sign_msdf(&mut msdf, &prepared, FillRule::Nonzero);
    let rgb = msdf
        .into_raw()
        .into_iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    Some(Field {
        plane: [left / EM_PX, top / EM_PX, right / EM_PX, bottom / EM_PX],
        size,
        rgb,
    })
}

fn encode_png(size: (u32, u32), rgb: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size.0, size.1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Each pair's kerning in em units: the first glyph's shaped advance minus its plain one, from
/// harfrust with ligatures off. Pairs that don't shape to their two plain glyphs are skipped.
fn kerning(
    font: &[u8],
    face: &ttf_parser::Face,
    chars: &[char],
) -> Result<Vec<(char, char, f32)>, String> {
    use harfrust::{Buffer, Feature, ShapeOptions, ShaperFont};
    let source = harfrust::Font::new(font.to_vec(), 0).ok_or("harfrust can't read the font")?;
    let instance = source.instance_builder().build();
    let shaper = ShaperFont::new(&instance);
    let features: Vec<Feature> = ["-liga", "-clig"]
        .iter()
        .map(|f| f.parse().map_err(|e: &str| e.to_string()))
        .collect::<Result<_, _>>()?;
    let upem = face.units_per_em() as f64;
    let mut pairs = Vec::new();
    let with_glyphs: Vec<(char, ttf_parser::GlyphId)> = chars
        .iter()
        .filter_map(|&c| face.glyph_index(c).map(|g| (c, g)))
        .collect();
    for &(a, ga) in &with_glyphs {
        let plain = face.glyph_hor_advance(ga).unwrap_or(0) as i32;
        for &(b, gb) in &with_glyphs {
            let mut buffer = Buffer::new();
            buffer.push_str(&format!("{a}{b}"));
            buffer.guess_segment_properties();
            harfrust::shape(
                &shaper,
                &mut buffer,
                ShapeOptions::new().features(&features),
            )
            .map_err(|e| format!("shaping {a}{b}: {e:?}"))?;
            let infos = buffer.glyph_infos();
            if infos.len() != 2
                || infos[0].glyph_id != ga.0 as u32
                || infos[1].glyph_id != gb.0 as u32
            {
                continue;
            }
            let shaped = buffer.glyph_positions()[0].x_advance;
            if shaped != plain {
                pairs.push((a, b, ((shaped - plain) as f64 / upem) as f32));
            }
        }
    }
    Ok(pairs)
}

/// Bakes `chars` (and .notdef) from a TrueType or OpenType font. Pages are named
/// `<stem>-<n>.msdf.png`.
pub fn bake(font: &[u8], chars: &[char], stem: &str) -> Result<Baked, String> {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::scene::TextureId;
    use std::fmt::Write;

    let face = ttf_parser::Face::parse(font, 0).map_err(|e| format!("bad font: {e}"))?;
    let upem = face.units_per_em() as f64;
    let em = |units: i16| (units as f64 / upem) as f32;
    // The glyphs to bake: .notdef (glyph 0), then each character the font has.
    let mut glyphs: Vec<(Option<char>, ttf_parser::GlyphId)> = vec![(None, ttf_parser::GlyphId(0))];
    for &c in chars {
        if let Some(g) = face.glyph_index(c) {
            glyphs.push((Some(c), g));
        }
    }
    let fields: Vec<Option<Field>> = glyphs.iter().map(|&(_, g)| field(&face, g)).collect();

    let mut atlas = AtlasBuilder::new(0);
    atlas.set_page_limit(PAGE_LIMIT);
    for (i, f) in fields.iter().enumerate() {
        if let Some(f) = f {
            let blank = vec![0; (f.size.0 * f.size.1 * 4) as usize];
            atlas.add(TextureId(i as u32), Image::new(f.size, blank)?);
        }
    }
    let layout = atlas.layout()?;
    let mut pages: Vec<Vec<u8>> = layout
        .pages
        .iter()
        .map(|&(w, h)| vec![0; (w * h * 3) as usize])
        .collect();
    let mut places = std::collections::HashMap::new();
    for place in &layout.places {
        let f = fields[place.id.0 as usize].as_ref().unwrap();
        let width = layout.pages[place.page].0;
        let page = &mut pages[place.page];
        for y in 0..f.size.1 {
            let src = (y * f.size.0 * 3) as usize;
            let dst = (((place.origin.1 + y) * width + place.origin.0) * 3) as usize;
            let row = (f.size.0 * 3) as usize;
            page[dst..dst + row].copy_from_slice(&f.rgb[src..src + row]);
        }
        places.insert(place.id.0 as usize, (place.page, place.origin));
    }

    let mut metrics = String::new();
    let mut line = |text: String| {
        metrics.push_str(&text);
        metrics.push('\n');
    };
    line("agentic-msdf 1".into());
    line(format!("em-px {EM_PX}"));
    line(format!("range-px {RANGE_PX}"));
    line(format!("ascender {}", em(face.ascender())));
    line(format!("descender {}", em(face.descender())));
    line(format!("line-gap {}", em(face.line_gap())));
    let mut files = Vec::new();
    for (n, (&size, rgb)) in layout.pages.iter().zip(&pages).enumerate() {
        let name = format!("{stem}-{n}.msdf.png");
        line(format!("page {name} {} {}", size.0, size.1));
        files.push((name, encode_png(size, rgb)?));
    }
    for (i, &(c, g)) in glyphs.iter().enumerate() {
        let id = c.map_or("notdef".to_string(), |c| (c as u32).to_string());
        let advance = (face.glyph_hor_advance(g).unwrap_or(0) as f64 / upem) as f32;
        let mut text = format!("glyph {id} {advance}");
        if let (Some(f), Some(&(page, origin))) = (&fields[i], places.get(&i)) {
            let [l, t, r, b] = f.plane.map(|v| v as f32);
            let _ = write!(
                text,
                " {l} {t} {r} {b} {page} {} {} {} {}",
                origin.0, origin.1, f.size.0, f.size.1
            );
        }
        line(text);
    }
    for (a, b, value) in kerning(font, &face, chars)? {
        line(format!("kern {} {} {value}", a as u32, b as u32));
    }
    Ok(Baked {
        metrics,
        pages: files,
    })
}

/// Bakes `font` into `<out>.msdf.txt` and its pages next to it. The default font must match
/// its recorded SHA-256. A character file's characters are baked (line breaks and other
/// control characters skipped); without one, [`default_chars`].
pub fn run(root: &Path, font: &str, out: &str, chars: Option<&str>) -> Result<(), String> {
    let bytes = std::fs::read(root.join(font)).map_err(|e| format!("{font}: {e}"))?;
    if font == NOTO_SANS && crate::sha256::hex_digest(&bytes) != NOTO_SANS_SHA256 {
        return Err(format!("{font} doesn't match its recorded SHA-256"));
    }
    let chars = match chars {
        None => default_chars(),
        Some(file) => {
            let text =
                std::fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))?;
            let mut seen = Vec::new();
            for c in text.chars().filter(|c| !c.is_control()) {
                if !seen.contains(&c) {
                    seen.push(c);
                }
            }
            seen
        }
    };
    let out = root.join(out);
    let stem = out
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("the output needs a file name")?
        .to_string();
    let dir = out.parent().ok_or("the output needs a folder")?;
    let baked = bake(&bytes, &chars, &stem)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let write = |name: &str, data: &[u8]| {
        std::fs::write(dir.join(name), data).map_err(|e| format!("{name}: {e}"))
    };
    write(&format!("{stem}.msdf.txt"), baked.metrics.as_bytes())?;
    for (name, png) in &baked.pages {
        write(name, png)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256::hex_digest;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn noto() -> Vec<u8> {
        std::fs::read(root().join(NOTO_SANS)).unwrap()
    }

    #[test]
    fn the_committed_font_is_the_pinned_noto_sans() {
        let bytes = noto();
        assert_eq!(bytes.len(), 431_364);
        assert_eq!(hex_digest(&bytes), NOTO_SANS_SHA256);
        let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
        let version = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == ttf_parser::name_id::VERSION)
            .find_map(|n| n.to_string())
            .unwrap();
        assert!(version.starts_with("Version 2.015"), "{version}");
        assert!(root().join("assets/fonts/OFL.txt").is_file());
    }

    #[test]
    fn the_default_characters_are_ascii_latin_1_and_punctuation() {
        let chars = default_chars();
        assert_eq!(chars.len(), 95 + 96 + 9);
        assert_eq!(chars[0], ' ');
        assert!(chars.contains(&'~') && chars.contains(&'ÿ') && chars.contains(&'€'));
        assert!(chars.contains(&'\u{2026}') && chars.contains(&'\u{201C}'));
        assert!(!chars.contains(&'\u{7F}'), "no control characters");
    }

    fn line<'a>(metrics: &'a str, start: &str) -> Option<&'a str> {
        metrics.lines().find(|l| l.starts_with(start))
    }

    fn small_bake() -> Baked {
        bake(&noto(), &['A', 'V', 'I', ' ', 'f', 'i'], "test").unwrap()
    }

    #[test]
    fn metrics_start_with_the_format_and_font_lines() {
        let baked = small_bake();
        let lines: Vec<&str> = baked.metrics.lines().collect();
        assert_eq!(lines[0], "agentic-msdf 1");
        assert_eq!(lines[1], "em-px 48");
        assert_eq!(lines[2], "range-px 8");
        // Noto Sans: 1069 / 1000 ascender, -293 / 1000 descender, no line gap (its hhea).
        assert_eq!(lines[3], "ascender 1.069");
        assert_eq!(lines[4], "descender -0.293");
        assert_eq!(lines[5], "line-gap 0");
        assert_eq!(baked.pages.len(), 1);
        assert_eq!(baked.pages[0].0, "test-0.msdf.png");
        assert!(
            lines[6].starts_with("page test-0.msdf.png "),
            "{}",
            lines[6]
        );
    }

    #[test]
    fn every_character_and_notdef_get_a_glyph_line() {
        let baked = small_bake();
        for c in ['A', 'V', 'I', ' ', 'f', 'i'] {
            assert!(
                line(&baked.metrics, &format!("glyph {} ", c as u32)).is_some(),
                "{c}"
            );
        }
        let notdef = line(&baked.metrics, "glyph notdef ").unwrap();
        assert_eq!(notdef.split(' ').count(), 12, "{notdef}");
        // A space has an advance and nothing to draw.
        let space = line(&baked.metrics, "glyph 32 ").unwrap();
        assert_eq!(space.split(' ').count(), 3, "{space}");
    }

    #[test]
    fn a_glyph_line_has_its_plane_and_atlas_rectangles() {
        let baked = small_bake();
        let a = line(&baked.metrics, "glyph 65 ").unwrap();
        let f: Vec<&str> = a.split(' ').collect();
        assert_eq!(f.len(), 12, "{a}");
        let num = |i: usize| f[i].parse::<f32>().unwrap();
        // advance, left, top, right, bottom (em, y down), page, x, y, width, height (texels)
        assert!(num(2) > 0.5 && num(2) < 0.8, "A's advance: {a}");
        assert!(num(4) < -0.7, "A's top is above the baseline: {a}");
        assert!(
            num(6) > 0.0,
            "A's padded bottom is just below the baseline: {a}"
        );
        let (w, h) = (num(10), num(11));
        assert!(
            (num(5) - num(3) - w / 48.0).abs() < 1e-5,
            "plane width matches the texels"
        );
        assert!(
            (num(6) - num(4) - h / 48.0).abs() < 1e-5,
            "plane height matches the texels"
        );
    }

    #[test]
    fn kerning_pairs_come_from_the_fonts_gpos() {
        let baked = small_bake();
        let av = line(&baked.metrics, "kern 65 86 ").unwrap();
        let value: f32 = av.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(value < -0.01, "A then V tucks in: {av}");
        assert!(
            line(&baked.metrics, "kern 73 73 ").is_none(),
            "I I has no kerning"
        );
    }

    fn decode(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        (info.width, info.height, buffer)
    }

    #[test]
    fn pages_hold_signed_distances_inside_high_and_outside_low() {
        let baked = small_bake();
        let (w, _, rgb) = decode(&baked.pages[0].1);
        let texel = |x: u32, y: u32| {
            let i = ((y * w + x) * 3) as usize;
            let mut m = [rgb[i], rgb[i + 1], rgb[i + 2]];
            m.sort();
            m[1]
        };
        assert_eq!(texel(0, 0), 0, "outside everything");
        // The middle of I's stem is well inside.
        let i = line(&baked.metrics, "glyph 73 ").unwrap();
        let f: Vec<u32> = i.split(' ').skip(8).map(|v| v.parse().unwrap()).collect();
        let (x, y, gw, gh) = (f[0], f[1], f[2], f[3]);
        assert!(texel(x + gw / 2, y + gh / 2) > 160, "{i}");
        assert!(texel(x, y) < 40, "the padded corner is outside: {i}");
    }

    #[test]
    fn baking_is_deterministic() {
        let a = small_bake();
        let b = small_bake();
        assert_eq!(a.metrics, b.metrics);
        assert_eq!(a.pages, b.pages);
    }

    /// Git would otherwise convert the metrics to CRLF on Windows checkouts (core.autocrlf),
    /// and the committed bake would no longer match a fresh one byte for byte.
    #[test]
    fn baked_metrics_are_checked_out_with_lf_and_pages_as_binary() {
        let attr = |path: &str| {
            let out = std::process::Command::new("git")
                .args(["check-attr", "eol", "binary", "--", path])
                .current_dir(root())
                .output()
                .expect("git");
            String::from_utf8(out.stdout).unwrap()
        };
        let metrics = attr("assets/fonts/noto-sans.msdf.txt");
        assert!(metrics.contains("eol: lf"), "{metrics}");
        for binary in ["assets/fonts/noto-sans-0.msdf.png", NOTO_SANS] {
            let attrs = attr(binary);
            assert!(attrs.contains("binary: set"), "{attrs}");
        }
    }

    #[test]
    fn the_committed_bake_matches_a_fresh_one() {
        let baked = bake(&noto(), &default_chars(), "noto-sans").unwrap();
        let dir = root().join("assets/fonts");
        let metrics = std::fs::read_to_string(dir.join("noto-sans.msdf.txt"))
            .expect("run `cargo xtask bake-font`");
        assert!(metrics == baked.metrics, "the committed metrics are stale");
        for (name, bytes) in &baked.pages {
            let committed = std::fs::read(dir.join(name)).unwrap();
            assert!(&committed == bytes, "{name} is stale");
        }
    }
}
