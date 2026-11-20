//! `cargo xtask pack-atlas <manifest> <out dir>` (`DECISIONS.md`, "Texture compression"): packs
//! a game's shipped art with the engine's own atlas packer, then writes a text layout, each page
//! as a PNG (the raw fallback), and, unless the atlas is raw, each page as BC7 and ASTC 4×4 KTX2
//! files, zstd-compressed level by level, encoded by ctt (bc7enc-rdo and astcenc).

use engine_render::atlas::{AtlasBuilder, MAX_PAGE, PageImage};
use engine_render::coverage::Mask;
use engine_render::image::Image;
use engine_render::lint::Edges;
use engine_render::packed::{AtlasLayout, PackedPage, PageFile, PageFormat};
use engine_render::scene::TextureId;
use std::path::Path;

/// The coverage masks' largest side, as the renderer keeps them.
const MASK_SIDE: u32 = 64;
/// zstd's level for the KTX2 levels.
const ZSTD_LEVEL: i32 = 19;

#[derive(Debug, PartialEq)]
struct Entry {
    id: u32,
    path: String,
    maps: Option<[String; 2]>,
}

#[derive(Debug, PartialEq)]
struct Manifest {
    mip_levels: u32,
    page_limit: u32,
    raw: bool,
    entries: Vec<Entry>,
}

/// Reads a manifest: `#` comments and blank lines; `mip_levels N` (default 4); `page_limit N`
/// (default 4096); `raw`; `image <id> <path>`; `lit <id> <path> <map_a> <map_b>`.
fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let mut manifest = Manifest {
        mip_levels: engine_render::atlas::DEFAULT_MIP_LEVELS,
        page_limit: MAX_PAGE,
        raw: false,
        entries: Vec::new(),
    };
    for (i, line) in text.lines().enumerate() {
        let at = |e: String| format!("line {}: {e}", i + 1);
        let line = line.split('#').next().unwrap_or("");
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |word: &str| -> Result<u32, String> {
            word.parse()
                .map_err(|_| at(format!("`{word}` isn't a whole number")))
        };
        let mut add = |id: &str, path: &str, maps: Option<[String; 2]>| -> Result<(), String> {
            let id = number(id)?;
            if manifest.entries.iter().any(|e| e.id == id) {
                return Err(at(format!("id {id} is listed twice")));
            }
            manifest.entries.push(Entry {
                id,
                path: path.into(),
                maps,
            });
            Ok(())
        };
        match words.as_slice() {
            [] => {}
            ["mip_levels", n] => manifest.mip_levels = number(n)?,
            ["page_limit", n] => manifest.page_limit = number(n)?,
            ["raw"] => manifest.raw = true,
            ["image", id, path] => add(id, path, None)?,
            ["lit", id, path, a, b] => add(id, path, Some([a.to_string(), b.to_string()]))?,
            _ => return Err(at(format!("unknown line `{}`", line.trim()))),
        }
    }
    if manifest.entries.is_empty() {
        return Err("the manifest lists no images".into());
    }
    Ok(manifest)
}

/// `page` with transparent texels added right and below up to multiples of 4, for 4×4 blocks.
fn to_blocks(page: PageImage) -> PageImage {
    let (w, h) = page.size;
    let size = (w.next_multiple_of(4), h.next_multiple_of(4));
    if size == page.size {
        return page;
    }
    let grow = |rgba: &[u8]| {
        let mut out = vec![0; size.0 as usize * size.1 as usize * 4];
        for y in 0..h as usize {
            let row = &rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
            out[y * size.0 as usize * 4..][..row.len()].copy_from_slice(row);
        }
        out
    };
    PageImage {
        size,
        rgba: grow(&page.rgba),
        maps: page.maps.as_ref().map(|[a, b]| [grow(a), grow(b)]),
    }
}

/// A stored sRGB texel's channels in linear light, as the GPU reads an sRGB texture (no
/// premultiplying: the bytes are what they are), alpha linear.
fn decode_texel([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let c = engine_render::color::Color::srgb8(r, g, b, 255);
    [c.r, c.g, c.b, a as f32 / 255.0]
}

/// Linear channels stored as sRGB bytes, as the GPU writes an sRGB target.
fn encode_texel([r, g, b, a]: [f32; 4]) -> [u8; 4] {
    engine_render::color::Color { r, g, b, a }.to_srgb8_premultiplied()
}

/// `rgba`'s mip chain, `levels` in all (the full size first), as the renderer makes it for
/// runtime atlases (`MIP_SHADER`): each texel the average of the 2×2 below it, in linear light
/// for sRGB color (premultiplied already), as stored for map data.
fn mip_chain(rgba: &[u8], size: (u32, u32), levels: u32, srgb: bool) -> Vec<(Vec<u8>, (u32, u32))> {
    let mut chain = vec![(rgba.to_vec(), size)];
    for _ in 1..levels {
        let (above, (w, h)) = chain.last().expect("the full size");
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = Vec::with_capacity(nw as usize * nh as usize * 4);
        let at = |x: u32, y: u32| {
            let i = ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
            [above[i], above[i + 1], above[i + 2], above[i + 3]]
        };
        for y in 0..nh {
            for x in 0..nw {
                let four = [
                    at(2 * x, 2 * y),
                    at(2 * x + 1, 2 * y),
                    at(2 * x, 2 * y + 1),
                    at(2 * x + 1, 2 * y + 1),
                ];
                if srgb {
                    let mut sum = [0.0f32; 4];
                    for texel in four {
                        let [r, g, b, a] = decode_texel(texel);
                        for (s, v) in sum.iter_mut().zip([r, g, b, a]) {
                            *s += v;
                        }
                    }
                    next.extend(encode_texel(sum.map(|v| v / 4.0)));
                } else {
                    for c in 0..4 {
                        let total: u32 = four.iter().map(|p| p[c] as u32).sum();
                        next.push(((total + 2) / 4) as u8);
                    }
                }
            }
        }
        chain.push((next, (nw, nh)));
    }
    chain
}

/// A color level, premultiplied in linear light and stored as sRGB, as straight sRGB color for a
/// compressed page (`DECISIONS.md`, "Texture compression, two follow-ups"): each covered texel's
/// color divided by its coverage; each clear texel the average color of its colored neighbours,
/// ring by ring, still clear, so filtering across an edge doesn't pull in black. With nothing
/// colored it stays clear black.
fn straight_level(rgba: &[u8], (w, h): (u32, u32)) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let (texels, _) = rgba.as_chunks::<4>();
    let mut colors: Vec<Option<[f32; 3]>> = texels
        .iter()
        .map(|p| {
            (p[3] > 0).then(|| {
                let [r, g, b, a] = decode_texel(*p);
                [r, g, b].map(|v| (v / a).min(1.0))
            })
        })
        .collect();
    loop {
        let mut next = colors.clone();
        let mut filled = false;
        for y in 0..h {
            for x in 0..w {
                if colors[y * w + x].is_some() {
                    continue;
                }
                let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
                for ny in y.saturating_sub(1)..(y + 2).min(h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(w) {
                        if let Some(c) = colors[ny * w + nx] {
                            (0..3).for_each(|i| sum[i] += c[i]);
                            n += 1.0;
                        }
                    }
                }
                if n > 0.0 {
                    next[y * w + x] = Some(sum.map(|v| v / n));
                    filled = true;
                }
            }
        }
        colors = next;
        if !filled {
            break;
        }
    }
    let mut out = Vec::with_capacity(rgba.len());
    for (color, p) in colors.iter().zip(texels) {
        match color {
            Some([r, g, b]) => {
                let [r, g, b, _] = encode_texel([*r, *g, *b, 1.0]);
                out.extend([r, g, b, p[3]]);
            }
            None => out.extend([0, 0, 0, 0]),
        }
    }
    out
}

/// `rgba` (premultiplied sRGB color, or linear map data) encoded as `format` with `levels` mip
/// levels in all ([`mip_chain`]), as a zstd-compressed KTX2 file. Color levels are stored
/// straight ([`straight_level`]); the renderer premultiplies them after sampling.
fn encode(
    rgba: &[u8],
    size: (u32, u32),
    srgb: bool,
    levels: u32,
    format: PageFormat,
) -> Result<Vec<u8>, String> {
    use ctt::encoders::Encoder;
    use ctt::{
        AlphaMode, ColorSpace, Container, ConvertSettings, Format, FormatDesc, ImageRef,
        PipelineOutput, Quality, SurfaceRef, TargetFormat, TextureKind,
    };
    let mut chain = mip_chain(rgba, size, levels, srgb);
    if srgb {
        for (level, size) in &mut chain {
            *level = straight_level(level, *size);
        }
    }
    let surfaces = chain
        .iter()
        .map(|(data, (w, h))| SurfaceRef {
            data,
            width: *w,
            height: *h,
            depth: 1,
            stride: w * 4,
            slice_stride: 0,
        })
        .collect();
    let (input, color_space) = if srgb {
        (Format::R8G8B8A8_SRGB, ColorSpace::Srgb)
    } else {
        (Format::R8G8B8A8_UNORM, ColorSpace::Linear)
    };
    // Color is straight; map data's alpha isn't coverage, so it isn't weighted either way.
    let image = ImageRef {
        surfaces: vec![surfaces],
        kind: TextureKind::Texture2D,
        desc: FormatDesc {
            format: input,
            color_space,
            alpha: if srgb {
                AlphaMode::Straight
            } else {
                AlphaMode::Premultiplied
            },
        },
    };
    let (format, encoder) = match (format, srgb) {
        (PageFormat::Bc7, _) => {
            let settings = ctt::encoders::bc7enc::Bc7encSettings {
                perceptual: srgb,
                ..Default::default()
            };
            let f = if srgb {
                Format::BC7_SRGB_BLOCK
            } else {
                Format::BC7_UNORM_BLOCK
            };
            (f, Encoder::Bc7enc(settings))
        }
        (PageFormat::Astc, _) => {
            let f = if srgb {
                Format::ASTC_4x4_SRGB_BLOCK
            } else {
                Format::ASTC_4x4_UNORM_BLOCK
            };
            (f, Encoder::Astcenc(Default::default()))
        }
        (PageFormat::Etc2, _) => {
            let f = if srgb {
                Format::ETC2_R8G8B8A8_SRGB_BLOCK
            } else {
                Format::ETC2_R8G8B8A8_UNORM_BLOCK
            };
            (f, Encoder::Etcpak(Default::default()))
        }
        (PageFormat::Png, _) => unreachable!("PNG pages aren't encoded by ctt"),
    };
    let settings = ConvertSettings {
        format: Some(TargetFormat::Compressed { format, encoder }),
        container: Container::ktx2_zstd(ZSTD_LEVEL),
        quality: Quality::Slow,
        mipmap: false,
        ..Default::default()
    };
    match ctt::convert(image, settings).map_err(|e| e.to_string())? {
        PipelineOutput::Encoded(bytes) => Ok(bytes),
        PipelineOutput::Raw(_) => Err("ctt returned a raw image, not a KTX2 file".into()),
    }
}

/// Packs `manifest` into `out`: the layout, the PNG pages and (unless raw) the KTX2 pages.
/// Returns the files written, by name.
pub fn run(manifest: &Path, out: &Path) -> Result<Vec<String>, String> {
    let read = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let text = String::from_utf8(read(manifest)?)
        .map_err(|_| format!("{}: not UTF-8 text", manifest.display()))?;
    // Named images get their ids from the texture registry first (track P step 2).
    let (text, names) =
        crate::pack_names::number(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let parsed = parse_manifest(&text).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let name = manifest
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("{}: no file name", manifest.display()))?
        .to_string();
    let dir = manifest.parent().unwrap_or(Path::new("."));
    let image = |path: &str| {
        let path = dir.join(path);
        Image::decode_png(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))
    };

    let mut builder = AtlasBuilder::new(parsed.mip_levels);
    builder.set_page_limit(parsed.page_limit);
    let (mut masks, mut edges) = (Vec::new(), Vec::new());
    for entry in &parsed.entries {
        let picture = image(&entry.path)?;
        masks.push((TextureId(entry.id), Mask::from_image(&picture, MASK_SIDE)));
        edges.push((TextureId(entry.id), Edges::from_image(&picture)));
        match &entry.maps {
            Some([a, b]) => builder.add_lit(TextureId(entry.id), picture, [image(a)?, image(b)?]),
            None => builder.add(TextureId(entry.id), picture),
        }
    }
    let layout = builder.layout()?;
    let pages: Vec<PageImage> = builder.pages(&layout).into_iter().map(to_blocks).collect();
    let atlas = AtlasLayout {
        name,
        mip_levels: parsed.mip_levels,
        raw: parsed.raw,
        pages: pages
            .iter()
            .map(|p| PackedPage {
                size: p.size,
                maps: p.maps.is_some(),
            })
            .collect(),
        places: layout.places.clone(),
        masks,
        edges,
        names: names
            .into_iter()
            .map(|(id, name)| (TextureId(id), name))
            .collect(),
    };

    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut written = Vec::new();
    let mut write = |file: String, bytes: &[u8]| -> Result<(), String> {
        let path = out.join(&file);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(file);
        Ok(())
    };
    write(format!("{}.layout", atlas.name), atlas.to_text().as_bytes())?;
    let levels = parsed.mip_levels + 1;
    for (i, page) in pages.iter().enumerate() {
        let mut files = vec![(PageFile::Color, &page.rgba, true)];
        if let Some([a, b]) = &page.maps {
            files.push((PageFile::MapA, a, false));
            files.push((PageFile::MapB, b, false));
        }
        for (which, rgba, srgb) in files {
            let png = Image::new(page.size, rgba.clone())?.encode_png()?;
            write(atlas.file(i, which, PageFormat::Png), &png)?;
            if !atlas.raw {
                for format in [PageFormat::Bc7, PageFormat::Astc, PageFormat::Etc2] {
                    let ktx2 = encode(rgba, page.size, srgb, levels, format)?;
                    write(atlas.file(i, which, format), &ktx2)?;
                }
            }
        }
    }
    Ok(written)
}

/// A packed atlas's bytes (3c-A step 7; `DECISIONS.md`, track G "M6 rest": the byte report first
/// reports, then checks a character-art share the owner sets; design M6-Q24 A). A report only:
/// no pass or fail yet.
#[derive(Clone, Debug, PartialEq)]
pub struct ByteReport {
    pub name: String,
    pub images: usize,
    pub pages: usize,
    pub mip_levels: u32,
    /// The images' own texels, and the colour pages' (cells with their borders, padding, and
    /// growth to whole 4×4 blocks).
    pub image_texels: u64,
    pub page_texels: u64,
    /// Per format the atlas was written in: the GPU bytes once loaded (every page's colour and
    /// map textures with their mips, as `Renderer::gpu_memory` counts them) and the download
    /// bytes (the files' sizes).
    pub formats: Vec<(PageFormat, u64, u64)>,
}

impl ByteReport {
    pub fn to_text(&self) -> String {
        let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
        let mut text = format!(
            "{}: {} images on {} pages, {} mip levels. A report, not a check (M6-Q24 A).\n",
            self.name, self.images, self.pages, self.mip_levels
        );
        let extra = if self.image_texels > 0 {
            (self.page_texels as f64 / self.image_texels as f64 - 1.0) * 100.0
        } else {
            0.0
        };
        text += &format!(
            "image texels {}, page texels {}: cell borders, padding and block rounding add {extra:.1}%\n",
            self.image_texels, self.page_texels
        );
        for (format, gpu, download) in &self.formats {
            let what = format!("{format:?}").to_lowercase();
            text += &format!(
                "{what:<5} GPU {gpu} bytes ({:.2} MiB), download {download} bytes ({:.2} MiB)\n",
                mb(*gpu),
                mb(*download)
            );
        }
        text
    }
}

/// The byte report for the atlas `name` packed into `out` (its layout and page files).
pub fn report(out: &Path, name: &str) -> Result<ByteReport, String> {
    let path = out.join(format!("{name}.layout"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let layout = AtlasLayout::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let formats: &[PageFormat] = if layout.raw {
        &[PageFormat::Png]
    } else {
        &[
            PageFormat::Astc,
            PageFormat::Bc7,
            PageFormat::Etc2,
            PageFormat::Png,
        ]
    };
    let mut rows = Vec::new();
    for &format in formats {
        let mut download = 0;
        for (i, page) in layout.pages.iter().enumerate() {
            let mut kinds = vec![PageFile::Color];
            if page.maps {
                kinds.extend([PageFile::MapA, PageFile::MapB]);
            }
            for which in kinds {
                let file = out.join(layout.file(i, which, format));
                download += std::fs::metadata(&file)
                    .map_err(|e| format!("{}: {e}", file.display()))?
                    .len();
            }
        }
        rows.push((format, layout.gpu_bytes(format), download));
    }
    Ok(ByteReport {
        name: layout.name.clone(),
        images: layout.places.len(),
        pages: layout.pages.len(),
        mip_levels: layout.mip_levels,
        image_texels: layout
            .places
            .iter()
            .map(|p| p.size.0 as u64 * p.size.1 as u64)
            .sum(),
        page_texels: layout
            .pages
            .iter()
            .map(|p| p.size.0 as u64 * p.size.1 as u64)
            .sum(),
        formats: rows,
    })
}

/// The iOS memory budget checklist trait 18 reports against: 300 MB (10⁶ bytes each).
pub const IOS_BUDGET: u64 = 300_000_000;

/// What `count` square frames `side` texels big take once packed (checklist trait 18; `DECISIONS.md`,
/// "3c-A gate": 128², 256² and 512², no default, no pass or fail).
#[derive(Clone, Debug, PartialEq)]
pub struct FrameBudget {
    pub count: u32,
    pub side: u32,
    pub mip_levels: u32,
    pub pages: usize,
    /// The frames' own texels, and the pages' (cells with their borders, grown to whole blocks).
    pub image_texels: u64,
    pub page_texels: u64,
    /// Per format, the GPU bytes once loaded (colour pages only, with their mips).
    pub formats: Vec<(PageFormat, u64)>,
}

/// Lays `count` frames of `side`² out with the engine's packer at `mip_levels` (the pages it
/// would make, without pixels or encoding) and counts their GPU bytes in each format. Download
/// bytes depend on the art, so the pack tool's [`report`] gives them for real art.
pub fn frame_budget(count: u32, side: u32, mip_levels: u32) -> Result<FrameBudget, String> {
    let builder = AtlasBuilder::new(mip_levels);
    let sizes: Vec<(TextureId, (u32, u32))> =
        (0..count).map(|i| (TextureId(i), (side, side))).collect();
    let layout = builder.layout_sizes(&sizes)?;
    let atlas = AtlasLayout {
        name: format!("frames-{side}"),
        mip_levels,
        raw: false,
        pages: layout
            .pages
            .iter()
            .map(|&(w, h)| PackedPage {
                size: (w.div_ceil(4) * 4, h.div_ceil(4) * 4),
                maps: false,
            })
            .collect(),
        places: layout.places.clone(),
        masks: Vec::new(),
        edges: Vec::new(),
        names: Vec::new(),
    };
    let formats = [
        PageFormat::Astc,
        PageFormat::Bc7,
        PageFormat::Etc2,
        PageFormat::Png,
    ]
    .into_iter()
    .map(|f| (f, atlas.gpu_bytes(f)))
    .collect();
    Ok(FrameBudget {
        count,
        side,
        mip_levels,
        pages: atlas.pages.len(),
        image_texels: count as u64 * side as u64 * side as u64,
        page_texels: atlas
            .pages
            .iter()
            .map(|p| p.size.0 as u64 * p.size.1 as u64)
            .sum(),
        formats,
    })
}

impl FrameBudget {
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{} frames at {s}x{s}, {} mip levels, on {} pages: page texels {} for {} frame texels.\n",
            self.count,
            self.mip_levels,
            self.pages,
            self.page_texels,
            self.image_texels,
            s = self.side
        );
        for (format, bytes) in &self.formats {
            let what = format!("{format:?}").to_lowercase();
            let mb = *bytes as f64 / 1e6;
            let share = *bytes as f64 / IOS_BUDGET as f64 * 100.0;
            let fits = if *bytes <= IOS_BUDGET {
                "within"
            } else {
                "over"
            };
            text += &format!(
                "  {what:<5} GPU {bytes} bytes ({mb:.1} MB): {share:.1}% of the iOS 300 MB budget, {fits} it\n"
            );
        }
        text
    }
}

/// Trait 18's report: 1,000 frames at each of 128², 256² and 512², at the default mip levels.
pub fn trait_18() -> Result<String, String> {
    let mut text = String::from(
        "Checklist trait 18: 1,000 frames packed into compressed pages, against the iOS 300 MB budget. A report, not a check.\n",
    );
    for side in [128, 256, 512] {
        text += &frame_budget(1000, side, engine_render::atlas::DEFAULT_MIP_LEVELS)?.to_text();
    }
    Ok(text)
}
#[cfg(test)]
mod tests {
    use super::*;
    use engine_render::ktx2;
    use engine_render::wgpu;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/render/tests/data/packed")
    }

    /// A fresh empty folder under the system's temporary folder.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_manifest_lists_images_settings_and_lit_art() {
        let text = "# art\nmip_levels 2\npage_limit 1024\n\nimage 1 a.png # a comment\n\
                    lit 2 b.png b-a.png b-b.png\n";
        let m = parse_manifest(text).unwrap();
        assert_eq!((m.mip_levels, m.page_limit, m.raw), (2, 1024, false));
        assert_eq!(
            m.entries,
            [
                Entry {
                    id: 1,
                    path: "a.png".into(),
                    maps: None
                },
                Entry {
                    id: 2,
                    path: "b.png".into(),
                    maps: Some(["b-a.png".into(), "b-b.png".into()])
                },
            ]
        );
        let defaults = parse_manifest("raw\nimage 3 c.png\n").unwrap();
        assert_eq!((defaults.mip_levels, defaults.page_limit), (4, 4096));
        assert!(defaults.raw);
    }

    #[test]
    fn a_bad_manifest_says_which_line() {
        let cases = [
            ("image x a.png\n", "line 1: `x` isn't a whole number"),
            (
                "image 1 a.png\nimage 1 b.png\n",
                "line 2: id 1 is listed twice",
            ),
            (
                "image 1 a.png\nlit 2 b.png\n",
                "line 2: unknown line `lit 2 b.png`",
            ),
            ("mip_levels 2\n", "the manifest lists no images"),
        ];
        for (text, wanted) in cases {
            assert_eq!(parse_manifest(text).unwrap_err(), wanted, "{text:?}");
        }
    }

    #[test]
    fn mips_average_as_the_renderers_mip_pass_does() {
        use engine_render::color::Color;
        // One opaque white texel and three clear ones: the stored (premultiplied) values
        // average in linear light to a quarter, as the GPU's 2x2 box does.
        let white = [255, 255, 255, 255];
        let rgba = [white, [0; 4], [0; 4], [0; 4]].concat();
        let chain = mip_chain(&rgba, (2, 2), 2, true);
        let quarter = Color::linear(0.25, 0.25, 0.25, 1.0).to_srgb8_premultiplied();
        assert_eq!(
            chain[1],
            (vec![quarter[0], quarter[1], quarter[2], 64], (1, 1))
        );
        // Map data averages as stored.
        let data = [
            [10, 20, 30, 40],
            [11, 21, 31, 41],
            [12, 22, 32, 42],
            [13, 23, 33, 43],
        ];
        let chain = mip_chain(&data.concat(), (2, 2), 2, false);
        assert_eq!(chain[1].0, [12, 22, 32, 42]);
    }

    #[test]
    fn straight_levels_unpremultiply_and_bleed_into_clear_texels() {
        use engine_render::color::Color;
        // 3x1: opaque red, half-covered white (as stored: premultiplied in linear light), clear.
        let half = Color::linear(1.0, 1.0, 1.0, 0.5).to_srgb8_premultiplied();
        let rgba = [[255, 0, 0, 255], half, [0, 0, 0, 0]].concat();
        let straight = straight_level(&rgba, (3, 1));
        assert_eq!(
            &straight[..4],
            &[255, 0, 0, 255],
            "opaque texels are unchanged"
        );
        assert_eq!(
            &straight[4..8],
            &[255, 255, 255, half[3]],
            "white again, its alpha kept"
        );
        // The clear texel takes its one colored neighbour's color, and stays clear.
        assert_eq!(&straight[8..], &[255, 255, 255, 0]);
        // Clear texels farther away fill in, ring by ring.
        let mut far = vec![0u8; 5 * 4];
        far[..4].copy_from_slice(&[0, 0, 255, 255]);
        assert_eq!(&straight_level(&far, (5, 1))[16..], &[0, 0, 255, 0]);
        // With nothing colored, all stays clear black.
        assert_eq!(straight_level(&[0; 8], (2, 1)), [0; 8]);
    }

    #[test]
    fn pages_grow_to_whole_blocks() {
        let page = PageImage {
            size: (5, 2),
            rgba: vec![9; 5 * 2 * 4],
            maps: None,
        };
        let grown = to_blocks(page);
        assert_eq!(grown.size, (8, 4));
        assert_eq!(&grown.rgba[..20], &[9; 20]);
        assert_eq!(&grown.rgba[20..32], &[0; 12], "transparent to the right");
        assert_eq!(&grown.rgba[64..], &[0; 64], "and below");
    }

    #[test]
    fn the_fixture_packs_into_a_layout_pngs_and_every_ktx2_set() {
        let out = scratch("fixture");
        let written = run(&fixture().join("fixture.atlas"), &out).unwrap();
        let text = std::fs::read_to_string(out.join("fixture.layout")).unwrap();
        let layout = AtlasLayout::parse(&text).unwrap();
        assert_eq!(
            (layout.name.as_str(), layout.mip_levels, layout.raw),
            ("fixture", 2, false)
        );
        assert_eq!(layout.places.len(), 3);
        assert_eq!(layout.masks.len(), 3);
        // Every image's edge profile, the same as the art's own.
        assert_eq!(layout.edges.len(), 3);
        let disc = Image::decode_png(&std::fs::read(fixture().join("disc.png")).unwrap()).unwrap();
        let (_, edges) = layout.edges.iter().find(|(id, _)| id.0 == 42).unwrap();
        assert_eq!(edges, &Edges::from_image(&disc));
        assert!(layout.pages.iter().any(|p| p.maps), "the lit stone's maps");
        let srgb = [
            wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            wgpu::TextureFormat::Astc {
                block: wgpu::AstcBlock::B4x4,
                channel: wgpu::AstcChannel::UnormSrgb,
            },
            wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
        ];
        for (i, page) in layout.pages.iter().enumerate() {
            assert_eq!((page.size.0 % 4, page.size.1 % 4), (0, 0));
            let png = std::fs::read(out.join(layout.file(i, PageFile::Color, PageFormat::Png)));
            assert_eq!(Image::decode_png(&png.unwrap()).unwrap().size(), page.size);
            let mut kinds = vec![PageFile::Color];
            if page.maps {
                kinds.extend([PageFile::MapA, PageFile::MapB]);
            }
            for which in kinds {
                let formats = [PageFormat::Bc7, PageFormat::Astc, PageFormat::Etc2];
                for (n, format) in formats.into_iter().enumerate() {
                    let file = layout.file(i, which, format);
                    let bytes = std::fs::read(out.join(&file)).unwrap();
                    assert_eq!(
                        u32::from_le_bytes(bytes[44..48].try_into().unwrap()),
                        2,
                        "zstd"
                    );
                    let read = ktx2::parse(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
                    assert_eq!(read.size, page.size, "{file}");
                    assert_eq!(read.levels.len(), 3, "{file}: the full size and 2 mips");
                    assert_eq!(read.format == srgb[n], which == PageFile::Color, "{file}");
                }
            }
        }
        assert!(written.contains(&"fixture-0.astc.ktx2".to_string()));
        assert!(written.contains(&"fixture-0-b.etc2.ktx2".to_string()));
        let _ = std::fs::remove_dir_all(out);
    }

    /// The packed fixture the GPU tests load is committed; a fresh pack must match it byte for
    /// byte (ctt's encoders gave identical files run to run when it was packed).
    #[test]
    fn the_committed_fixture_matches_a_fresh_pack() {
        let out = scratch("committed");
        let written = run(&fixture().join("fixture.atlas"), &out).unwrap();
        for file in written {
            let fresh = std::fs::read(out.join(&file)).unwrap();
            let committed = std::fs::read(fixture().join("out").join(&file))
                .unwrap_or_else(|e| panic!("{file} isn't committed: {e}"));
            assert!(
                fresh == committed,
                "{file} differs: run `cargo xtask pack-atlas                 engine/render/tests/data/packed/fixture.atlas engine/render/tests/data/packed/out`"
            );
        }
        let _ = std::fs::remove_dir_all(out);
    }

    #[test]
    fn a_raw_atlas_writes_only_pngs() {
        let out = scratch("raw");
        let written = run(&fixture().join("raw.atlas"), &out).unwrap();
        assert_eq!(written, ["raw.layout", "raw-0.png"]);
        let _ = std::fs::remove_dir_all(out);
    }

    /// 3c-A step 7: every format's GPU bytes are the textures' (16 bytes a 4×4 block for the
    /// compressed formats, 4 a texel for PNG pages, mips and map pages counted) and its download
    /// bytes the files' sizes.
    #[test]
    fn the_byte_report_counts_gpu_and_download_bytes_per_format() {
        let out = scratch("report");
        run(&fixture().join("fixture.atlas"), &out).unwrap();
        let r = report(&out, "fixture").unwrap();
        let layout =
            AtlasLayout::parse(&std::fs::read_to_string(out.join("fixture.layout")).unwrap())
                .unwrap();
        assert_eq!(
            (r.images, r.pages, r.mip_levels),
            (3, layout.pages.len(), 2)
        );
        assert!(r.page_texels > r.image_texels, "borders are counted");
        let formats: Vec<PageFormat> = r.formats.iter().map(|f| f.0).collect();
        assert_eq!(
            formats,
            [
                PageFormat::Astc,
                PageFormat::Bc7,
                PageFormat::Etc2,
                PageFormat::Png
            ]
        );
        // By hand: each level's blocks (or texels) at its size, three levels, three textures a
        // lit page.
        let by_hand = |bytes_per: u64, block: u32| -> u64 {
            layout
                .pages
                .iter()
                .map(|p| {
                    let one: u64 = (0..3)
                        .map(|l| {
                            let (w, h) = ((p.size.0 >> l).max(1), (p.size.1 >> l).max(1));
                            w.div_ceil(block) as u64 * h.div_ceil(block) as u64 * bytes_per
                        })
                        .sum();
                    if p.maps { 3 * one } else { one }
                })
                .sum()
        };
        for (format, gpu, download) in &r.formats {
            let wanted = if *format == PageFormat::Png {
                by_hand(4, 1)
            } else {
                by_hand(16, 4)
            };
            assert_eq!(*gpu, wanted, "{format:?}");
            let mut files = 0;
            for (i, page) in layout.pages.iter().enumerate() {
                let mut kinds = vec![PageFile::Color];
                if page.maps {
                    kinds.extend([PageFile::MapA, PageFile::MapB]);
                }
                for which in kinds {
                    files += std::fs::metadata(out.join(layout.file(i, which, *format)))
                        .unwrap()
                        .len();
                }
            }
            assert_eq!(*download, files, "{format:?}");
        }
        assert!(r.to_text().contains("A report, not a check"));
        let _ = std::fs::remove_dir_all(out);
    }

    #[test]
    fn a_raw_atlas_reports_png_bytes_only() {
        let out = scratch("raw-report");
        run(&fixture().join("raw.atlas"), &out).unwrap();
        let r = report(&out, "raw").unwrap();
        assert_eq!(r.formats.len(), 1);
        assert_eq!(r.formats[0].0, PageFormat::Png);
        let _ = std::fs::remove_dir_all(out);
    }

    /// Checklist trait 18 (3c-A gate): 1,000 frames at 128², 256² and 512², laid out by the
    /// engine's packer, counted per format. The figures are printed; the checks are only that the
    /// counts are the pages' blocks with their mips.
    #[test]
    fn trait_18_reports_one_thousand_frames_against_the_ios_budget() {
        let text = trait_18().unwrap();
        eprintln!("{text}");
        for side in [128u32, 256, 512] {
            let b = frame_budget(1000, side, 4).unwrap();
            // 4 mip levels need 16-texel borders: cells of side + 32.
            let cell = (side + 32) as u64;
            assert!(
                b.page_texels >= 1000 * cell * cell,
                "{side}: every cell placed"
            );
            assert!(b.image_texels == 1000 * side as u64 * side as u64);
            let bytes = |f: PageFormat| b.formats.iter().find(|r| r.0 == f).unwrap().1;
            // ASTC 4×4, BC7 and ETC2 RGBA8 are all 16 bytes a 4×4 block, a byte a texel; PNG
            // pages go up as RGBA8, four bytes a texel, a little under four times as much, since
            // a block format still stores a whole block for small mip levels; the mips add at
            // most a third.
            assert_eq!(bytes(PageFormat::Astc), bytes(PageFormat::Bc7));
            assert_eq!(bytes(PageFormat::Etc2), bytes(PageFormat::Bc7));
            let png = bytes(PageFormat::Png);
            assert!(
                png <= 4 * bytes(PageFormat::Bc7) && png > 4 * b.page_texels,
                "{png}"
            );
            let full = b.page_texels;
            assert!(bytes(PageFormat::Bc7) > full && bytes(PageFormat::Bc7) < full * 4 / 3 + 1);
        }
        assert!(text.contains("A report, not a check"));
    }

    #[test]
    fn layout_sizes_lays_out_as_real_images_do() {
        let mut builder = AtlasBuilder::new(2);
        let mut sizes = Vec::new();
        for (i, side) in [40u32, 12, 64, 7].into_iter().enumerate() {
            let image = Image::new((side, side + 3), vec![0; (side * (side + 3) * 4) as usize]);
            builder.add(TextureId(i as u32), image.unwrap());
            sizes.push((TextureId(i as u32), (side, side + 3)));
        }
        assert_eq!(builder.layout_sizes(&sizes), builder.layout());
    }
}
