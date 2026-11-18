//! Packed atlases (`DECISIONS.md`, "Texture compression"): the KTX2 reader, the text layout
//! `cargo xtask pack-atlas` writes, page file names, and which page format a device gets.
//! KTX2's layout (an 80-byte header, then 24-byte level entries) and its format numbers are
//! checked against the `ktx2` 0.5.0 crate (`src/lib.rs`, `src/enums.rs`).

use engine_render::atlas::Placement;
use engine_render::coverage::Mask;
use engine_render::image::Image;
use engine_render::ktx2::{self, Ktx2};
use engine_render::lint::Edges;
use engine_render::packed::{AtlasLayout, PackedPage, PageFile, PageFormat};
use engine_render::scene::TextureId;
use engine_render::wgpu;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const BC7_SRGB: u32 = 146;
const ASTC_4X4_UNORM: u32 = 157;

/// A KTX2 file of `levels` (largest first) in `format`, `width` × `height`, each level
/// zstd-compressed when `zstd`.
fn file(format: u32, (width, height): (u32, u32), levels: &[Vec<u8>], zstd: bool) -> Vec<u8> {
    let stored: Vec<Vec<u8>> = levels
        .iter()
        .map(|l| {
            if zstd {
                ruzstd::encoding::compress_to_vec(
                    &l[..],
                    ruzstd::encoding::CompressionLevel::Fastest,
                )
            } else {
                l.clone()
            }
        })
        .collect();
    let mut out = vec![
        0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
    ];
    let scheme = if zstd { 2 } else { 0 };
    let level_count = levels.len() as u32;
    for v in [format, 1, width, height, 0, 0, 1, level_count, scheme] {
        out.extend(v.to_le_bytes());
    }
    // No data format descriptor, key/value data or supercompression global data.
    out.extend([0u8; 16 + 16]);
    let mut offset = (80 + 24 * levels.len()) as u64;
    for (level, data) in levels.iter().zip(&stored) {
        for v in [offset, data.len() as u64, level.len() as u64] {
            out.extend(v.to_le_bytes());
        }
        offset += data.len() as u64;
    }
    for data in &stored {
        out.extend(data);
    }
    out
}

/// A level's bytes: 16 a 4×4 block, rounded up.
fn level(width: u32, height: u32, fill: u8) -> Vec<u8> {
    vec![fill; (width.div_ceil(4) * height.div_ceil(4) * 16) as usize]
}

#[test]
fn a_plain_ktx2_reads_its_format_size_and_levels() {
    let levels = vec![
        level(8, 8, 1),
        level(4, 4, 2),
        level(2, 2, 3),
        level(1, 1, 4),
    ];
    let read = ktx2::parse(&file(BC7_SRGB, (8, 8), &levels, false)).unwrap();
    assert_eq!(
        read,
        Ktx2 {
            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            size: (8, 8),
            levels,
        }
    );
}

#[test]
fn zstd_levels_are_decompressed() {
    let levels = vec![level(16, 8, 9), level(8, 4, 8)];
    let read = ktx2::parse(&file(ASTC_4X4_UNORM, (16, 8), &levels, true)).unwrap();
    let astc = wgpu::TextureFormat::Astc {
        block: wgpu::AstcBlock::B4x4,
        channel: wgpu::AstcChannel::Unorm,
    };
    assert_eq!((read.format, read.size), (astc, (16, 8)));
    assert_eq!(read.levels, levels);
}

#[test]
fn the_six_formats_we_write_are_read() {
    let astc = |channel| wgpu::TextureFormat::Astc {
        block: wgpu::AstcBlock::B4x4,
        channel,
    };
    let cases = [
        (145, wgpu::TextureFormat::Bc7RgbaUnorm),
        (146, wgpu::TextureFormat::Bc7RgbaUnormSrgb),
        (157, astc(wgpu::AstcChannel::Unorm)),
        (158, astc(wgpu::AstcChannel::UnormSrgb)),
        (151, wgpu::TextureFormat::Etc2Rgba8Unorm),
        (152, wgpu::TextureFormat::Etc2Rgba8UnormSrgb),
    ];
    for (number, format) in cases {
        let read = ktx2::parse(&file(number, (4, 4), &[level(4, 4, 0)], false)).unwrap();
        assert_eq!(read.format, format, "{number}");
    }
}

#[test]
fn a_bad_ktx2_says_what_is_wrong() {
    let good = file(BC7_SRGB, (8, 8), &[level(8, 8, 1), level(4, 4, 2)], false);
    let error = |bytes: &[u8]| ktx2::parse(bytes).unwrap_err();
    assert!(error(b"not a texture").contains("not a KTX2 file"));
    assert!(
        error(&good[..60]).contains("not a KTX2 file"),
        "a short header"
    );
    let other = file(37, (8, 8), &[vec![0; 256]], false);
    assert!(error(&other).contains("format 37"), "{}", error(&other));
    let mut basis = good.clone();
    basis[44..48].copy_from_slice(&1u32.to_le_bytes());
    assert!(error(&basis).contains("supercompression 1"));
    let odd = file(BC7_SRGB, (6, 8), &[level(6, 8, 0)], false);
    assert!(error(&odd).contains("multiples of 4"), "{}", error(&odd));
    let short = &good[..good.len() - 1];
    assert!(
        error(short).contains("level 1 runs past the end"),
        "{}",
        error(short)
    );
    let wrong = file(BC7_SRGB, (8, 8), &[level(4, 4, 1)], false);
    assert!(
        error(&wrong).contains("level 0 holds 16 bytes, not 64"),
        "{}",
        error(&wrong)
    );
    let mut corrupt = file(BC7_SRGB, (8, 8), &[level(8, 8, 1)], true);
    let last = corrupt.len() - 1;
    corrupt.truncate(last);
    assert!(error(&corrupt).contains("level 0"), "{}", error(&corrupt));
    // A 4x4 texture has 3 levels: 4, 2 and 1.
    let four = [
        level(4, 4, 0),
        level(2, 2, 0),
        level(1, 1, 0),
        level(1, 1, 0),
    ];
    let too_many = file(BC7_SRGB, (4, 4), &four, false);
    assert!(
        error(&too_many).contains("4 levels"),
        "{}",
        error(&too_many)
    );
}

fn layout() -> AtlasLayout {
    let full = Image::new((2, 2), vec![255; 16]).unwrap();
    let mask = Mask::from_image(&full, 64);
    AtlasLayout {
        name: "hero".into(),
        mip_levels: 4,
        raw: false,
        pages: vec![
            PackedPage {
                size: (64, 32),
                maps: true,
            },
            PackedPage {
                size: (16, 16),
                maps: false,
            },
        ],
        places: vec![
            Placement {
                id: TextureId(7),
                page: 0,
                origin: (16, 16),
                size: (24, 10),
                normal: false,
                height: false,
            },
            Placement {
                id: TextureId(9),
                page: 1,
                origin: (0, 0),
                size: (2, 2),
                normal: false,
                height: false,
            },
        ],
        masks: vec![(TextureId(9), mask)],
        edges: vec![(TextureId(9), Edges::from_image(&full))],
        names: Vec::new(),
    }
}

#[test]
fn a_layout_round_trips_through_its_text() {
    let text = layout().to_text();
    assert!(text.starts_with("atlas hero\nmip_levels 4\n"), "{text}");
    assert!(text.contains("\npage 0 64 32 maps\n"), "{text}");
    assert!(text.contains("\nplace 7 0 16 16 24 10\n"), "{text}");
    assert!(text.contains("\nmask 9 2 2 ffffffff\n"), "{text}");
    // Each column's highest then lowest opaque row, four hex digits each.
    assert!(text.contains("\nedges 9 2 00000000 00010001\n"), "{text}");
    assert_eq!(AtlasLayout::parse(&text), Ok(layout()));
}

#[test]
fn a_bad_layout_says_which_line() {
    let cases = [
        (
            "mip_levels 4\n",
            "line 1: the layout starts with `atlas <name>`",
        ),
        ("atlas a\nmip_levels x\n", "line 2: "),
        ("atlas a\npage 1 4 4\n", "line 2: page 1 comes out of order"),
        (
            "atlas a\nplace 3 0 0 0 4 4\n",
            "line 2: page 0 isn't listed",
        ),
        (
            "atlas a\npage 0 8 8\nmask 3 2 2 ff\n",
            "line 3: a 2x2 mask needs 4 bytes",
        ),
        (
            "atlas a\npage 0 8 8\nedges 3 1 0000 0000\n",
            "line 3: TextureId(3) has no place line before its edges",
        ),
        (
            "atlas a\npage 0 8 8\nplace 3 0 0 0 2 2\nedges 3 2 0000 0000\n",
            "line 4: edges 2 columns wide need 8 hex digits a row",
        ),
        (
            "atlas a\npage 0 8 8\nplace 3 0 0 0 2 2\nedges 3 1 0000 0000\n",
            "line 4: edges 1 column wide don't fit TextureId(3)'s 2 columns",
        ),
        ("atlas a\nsparkle\n", "line 2: unknown line `sparkle`"),
    ];
    for (text, wanted) in cases {
        let error = AtlasLayout::parse(text).unwrap_err();
        assert!(error.starts_with(wanted), "{text:?}: {error}");
    }
}

#[test]
fn page_files_are_named_by_atlas_page_kind_and_format() {
    let l = layout();
    assert_eq!(l.file(0, PageFile::Color, PageFormat::Png), "hero-0.png");
    assert_eq!(
        l.file(0, PageFile::MapA, PageFormat::Bc7),
        "hero-0-a.bc7.ktx2"
    );
    assert_eq!(
        l.file(1, PageFile::MapB, PageFormat::Astc),
        "hero-1-b.astc.ktx2"
    );
    assert_eq!(
        l.file(0, PageFile::Color, PageFormat::Etc2),
        "hero-0.etc2.ktx2"
    );
}

#[test]
fn a_device_gets_astc_then_bc7_then_etc2_then_pngs() {
    let astc = wgpu::Features::TEXTURE_COMPRESSION_ASTC;
    let bc = wgpu::Features::TEXTURE_COMPRESSION_BC;
    let etc2 = wgpu::Features::TEXTURE_COMPRESSION_ETC2;
    assert_eq!(
        PageFormat::choose(astc | bc | etc2, false),
        PageFormat::Astc
    );
    assert_eq!(PageFormat::choose(bc | etc2, false), PageFormat::Bc7);
    assert_eq!(PageFormat::choose(etc2, false), PageFormat::Etc2);
    assert_eq!(PageFormat::choose(bc, false), PageFormat::Bc7);
    assert_eq!(
        PageFormat::choose(wgpu::Features::empty(), false),
        PageFormat::Png
    );
    assert_eq!(
        PageFormat::choose(astc | bc, true),
        PageFormat::Png,
        "a raw atlas"
    );
}

#[test]
fn a_layouts_names_round_trip_and_a_nameless_layout_is_unchanged() {
    // Track P step 2 (`DECISIONS.md`, 2026-11-18, "Track P's registry steps"): the pack tool
    // writes each image's `kind/name` into the layout; layouts without names read and write as
    // before.
    let plain = layout();
    assert!(!plain.to_text().contains("\nname "));
    let mut named = layout();
    named.names = vec![
        (TextureId(7), "prop/fold-bridge".into()),
        (TextureId(9), "ui/lantern".into()),
    ];
    let text = named.to_text();
    assert!(text.ends_with("name 7 prop/fold-bridge\nname 9 ui/lantern\n"), "{text}");
    assert_eq!(AtlasLayout::parse(&text).unwrap(), named);
    let err = AtlasLayout::parse(&text.replace("name 9 ui/lantern", "name 9")).unwrap_err();
    assert!(err.contains("line"), "{err}");
}
