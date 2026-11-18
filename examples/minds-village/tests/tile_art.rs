//! The walkable village, map build 7: the ground's pixel art (`DECISIONS.md`, Nov 17, "map build
//! 7, the art": generated, then reduced in code to the bible's 18 colours on a 32-pixel tile, its
//! 16 edge pieces cut in code with a ragged edge and a darker rim; water a 4-frame loop).

use engine_render::image::Image;
use engine_render::tiles::{EAST, NORTH, SOUTH, WEST};
use minds_village::tile_art::{
    CROP_CELL, FRAMES_MOVING, Palette, TILE, VARIANTS, cut, ground_sheet, reduce,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn palette() -> Palette {
    Palette::from_bible(include_str!("../art/bible.toml")).unwrap()
}

const ALL: u8 = NORTH | EAST | SOUTH | WEST;

/// The palette is the bible's 22 colours (harvest-1621's 14, the village's four greens and its four
/// water blues, decided Nov 17, "Approve as measured"); each maps to itself, and each has a darker
/// one for a rim (the darkest its own).
#[test]
fn the_palette_is_the_bibles_twenty_two_colours() {
    let palette = palette();
    assert_eq!(palette.len(), 22);
    for index in 0..palette.len() {
        assert_eq!(palette.nearest(palette.rgb(index)), index);
        let darker = palette.darker(index);
        assert!(
            palette.lightness(darker) <= palette.lightness(index),
            "{index}"
        );
    }
    let darkest = (0..palette.len())
        .min_by(|a, b| palette.lightness(*a).total_cmp(&palette.lightness(*b)))
        .unwrap();
    assert_eq!(palette.darker(darkest), darkest);
}

/// A master square of pixels becomes the palette colour most of its pixels are nearest, so a
/// few stray pixels don't move it.
#[test]
fn each_square_becomes_its_most_common_palette_colour() {
    let palette = palette();
    let side = TILE * CROP_CELL;
    let (one, two) = (palette.rgb(3), palette.rgb(12));
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            // The left half `one`, the right half `two`, a stray pixel of `two` in every square.
            let c = if x % CROP_CELL == 0 && y % CROP_CELL == 0 || x >= side / 2 {
                two
            } else {
                one
            };
            rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let master = Image::new((side, side), rgba).unwrap();
    let tile = reduce(&master, (0, 0), &palette);
    assert_eq!(tile.len(), (TILE * TILE) as usize);
    for y in 0..TILE {
        for x in 0..TILE {
            let want = if x < TILE / 2 { 3 } else { 12 };
            assert_eq!(tile[(y * TILE + x) as usize], want, "{x},{y}");
        }
    }
}

/// The piece whose every side continues is the tile untouched; a stopped side is cut away 2 to
/// 5 pixels deep, raggedly, with a rim of the darker colour inside the cut; the others are left.
#[test]
fn a_stopped_side_is_cut_raggedly_with_a_darker_rim() {
    let palette = palette();
    let tile = vec![12usize; (TILE * TILE) as usize];
    let whole = cut(&tile, ALL, &palette);
    assert!(whole.iter().all(|pixel| *pixel == Some(12)));
    let south = cut(&tile, ALL & !SOUTH, &palette);
    let mut depths = Vec::new();
    for x in 0..TILE {
        let column: Vec<Option<usize>> =
            (0..TILE).map(|y| south[(y * TILE + x) as usize]).collect();
        let depth = column
            .iter()
            .rev()
            .take_while(|pixel| pixel.is_none())
            .count() as u32;
        assert!((2..=5).contains(&depth), "column {x} cut {depth} deep");
        // The first pixel inside the cut is the rim; above it the tile as it was.
        assert_eq!(
            column[(TILE - 1 - depth) as usize],
            Some(palette.darker(12))
        );
        assert_eq!(column[0], Some(12));
        depths.push(depth);
    }
    depths.dedup();
    assert!(depths.len() > 4, "the edge is ragged: {depths:?}");
    // Two stopped sides meet in a rounded corner: the corner pixel inside both cuts' reach.
    let corner = cut(&tile, NORTH | WEST, &palette);
    let at = |x: u32, y: u32| corner[(y * TILE + x) as usize];
    assert_eq!(at(TILE - 1, TILE - 1), None);
    assert_eq!(at(TILE - 6, TILE - 6), None, "the corner is rounded off");
    assert_eq!(at(0, 0), Some(12));
}

/// A ground's sheet: its 16 pieces side by side in the tile layer's order of which sides
/// continue, a row a frame of each of its four variants (decided Nov 17, "Variants scattered"):
/// row `variant × frames + frame`; still grounds a row a variant, water and the ford four.
#[test]
fn a_grounds_sheet_holds_its_sixteen_pieces_a_row_a_frame() {
    let palette = palette();
    let master =
        Image::decode_png(include_bytes!("../art/masters/tile/ground-grass-1.png")).unwrap();
    let still = ground_sheet(&master, &palette, 1);
    assert_eq!(VARIANTS, 4);
    assert_eq!(still.size(), (TILE * 16, TILE * VARIANTS));
    let moving = ground_sheet(&master, &palette, FRAMES_MOVING);
    assert_eq!(FRAMES_MOVING, 4);
    assert_eq!(moving.size(), (TILE * 16, TILE * 4 * VARIANTS));
    // Piece 15 (every side continues) is whole; piece 0 is cut on every side.
    let alpha =
        |sheet: &Image, x: u32, y: u32| sheet.rgba()[((y * sheet.size().0 + x) * 4 + 3) as usize];
    for y in 0..TILE {
        for x in 0..TILE {
            assert_eq!(alpha(&still, 15 * TILE + x, y), 255);
        }
    }
    assert_eq!(alpha(&still, 0, 0), 0);
    assert_eq!(alpha(&still, TILE / 2, TILE / 2), 255);
    // Every opaque pixel is a palette colour.
    for pixel in still.rgba().chunks(4).filter(|pixel| pixel[3] == 255) {
        let rgb = [pixel[0], pixel[1], pixel[2]];
        assert_eq!(palette.rgb(palette.nearest(rgb)), rgb);
    }
    // The frames differ: the water drifts.
    let row = |sheet: &Image, frame: u32| {
        let w = sheet.size().0 as usize * 4;
        sheet.rgba()[frame as usize * TILE as usize * w..(frame as usize + 1) * TILE as usize * w]
            .to_vec()
    };
    assert_ne!(row(&moving, 0), row(&moving, 1));
    // The variants differ: each is cut from its own part of the master.
    for one in 0..VARIANTS {
        for other in one + 1..VARIANTS {
            assert_ne!(
                row(&still, one),
                row(&still, other),
                "variants {one} and {other}"
            );
        }
    }
}

/// The grass and water sheets the map draws are what the code makes from their four keeps, a
/// variant from each (Nov 18, "More keeps for big grounds"), byte for byte.
#[test]
fn the_committed_grass_and_water_sheets_are_made_from_their_four_keeps() {
    use minds_village::tile_art::{ground_sheet_from, palette_for};
    let bible = include_str!("../art/bible.toml");
    let grass: [&[u8]; 4] = [
        include_bytes!("../art/masters/tile/ground-grass-1.png"),
        include_bytes!("../art/masters/tile/ground-grass-2.png"),
        include_bytes!("../art/masters/tile/ground-grass-3.png"),
        include_bytes!("../art/masters/tile/ground-grass-4.png"),
    ];
    let water: [&[u8]; 4] = [
        include_bytes!("../art/masters/tile/ground-water-1.png"),
        include_bytes!("../art/masters/tile/ground-water-2.png"),
        include_bytes!("../art/masters/tile/ground-water-3.png"),
        include_bytes!("../art/masters/tile/ground-water-4.png"),
    ];
    for (ground, keeps, committed, frames) in [
        (
            "grass",
            grass,
            &include_bytes!("../assets/tiles/grass.png")[..],
            1,
        ),
        (
            "water",
            water,
            &include_bytes!("../assets/tiles/water.png")[..],
            FRAMES_MOVING,
        ),
    ] {
        let masters: Vec<Image> = keeps
            .iter()
            .map(|k| Image::decode_png(k).unwrap())
            .collect();
        let made = ground_sheet_from(&masters, &palette_for(bible, ground).unwrap(), frames);
        let committed = Image::decode_png(committed).unwrap();
        assert_eq!(committed.size(), made.size(), "{ground}");
        assert!(
            committed.rgba() == made.rgba(),
            "{ground}: run minds-village-tiles"
        );
    }
}

/// With four keeps, each variant comes from its own keep's middle: four keeps of four plain
/// colours make four variants whose middles are those colours.
#[test]
fn four_keeps_make_a_variant_each() {
    use minds_village::tile_art::ground_sheet_from;
    let palette = palette();
    let colours: Vec<[u8; 3]> = [0, 5, 9, 14].iter().map(|&i| palette.rgb(i)).collect();
    let masters: Vec<Image> = colours
        .iter()
        .map(|c| Image::new((1024, 1024), [c[0], c[1], c[2], 255].repeat(1024 * 1024)).unwrap())
        .collect();
    let sheet = ground_sheet_from(&masters, &palette, 1);
    let width = sheet.size().0;
    for (v, colour) in colours.iter().enumerate() {
        let (x, y) = (15 * TILE + TILE / 2, v as u32 * TILE + TILE / 2);
        let i = ((y * width + x) * 4) as usize;
        assert_eq!(&sheet.rgba()[i..i + 3], &colour[..], "variant {v}");
    }
}

/// The variants share their edges (Nov 18, "Variants that share their edges"): in every ground's
/// sheet, each variant's whole piece has the same outermost ring of pixels, so any tile meets any
/// neighbour without a break, while their middles still differ; for water, frame by frame. (The
/// floor, drawn in code since Nov 18, runs on by its planks instead: its own test.)
#[test]
fn the_variants_share_their_edges() {
    use minds_village::tile_art::EDGE_BAND;
    assert_eq!(EDGE_BAND, 4);
    for (name, sheet, frames) in [
        ("grass", &include_bytes!("../assets/tiles/grass.png")[..], 1),
        ("water", &include_bytes!("../assets/tiles/water.png")[..], 4),
    ] {
        let sheet = Image::decode_png(sheet).unwrap();
        let width = sheet.size().0;
        // Piece 15, the whole tile, of variant `v` at `frame`: its pixel at x, y.
        let at = |v: u32, frame: u32, x: u32, y: u32| {
            let (px, py) = (15 * TILE + x, (v * frames + frame) * TILE + y);
            let i = ((py * width + px) * 4) as usize;
            sheet.rgba()[i..i + 4].to_vec()
        };
        for frame in 0..frames {
            for v in 1..VARIANTS {
                for k in 0..TILE {
                    for (x, y) in [(k, 0), (k, TILE - 1), (0, k), (TILE - 1, k)] {
                        assert_eq!(
                            at(v, frame, x, y),
                            at(0, frame, x, y),
                            "{name} variant {v} frame {frame} at {x}, {y}"
                        );
                    }
                }
                let middle_differs = (EDGE_BAND..TILE - EDGE_BAND).any(|y| {
                    (EDGE_BAND..TILE - EDGE_BAND).any(|x| at(v, frame, x, y) != at(0, frame, x, y))
                });
                assert!(middle_differs, "{name} variant {v}: its own middle");
            }
        }
    }
}

/// The water's variants are open water: no crop reaches the bank painted in its keep's corners,
/// so the sheet holds none of the bushes' three lighter greens (the darkest, dark moss, is a
/// rim colour some water pieces have anywhere) (a bug in the first variants: the third
/// crop, from (416, 96), took in the bushes at the keep's upper right). Each ground's crops are
/// [`variant_corners`].
#[test]
fn the_water_sheet_holds_no_bank() {
    use minds_village::tile_art::{VARIANT_CORNERS, variant_corners};
    let greens: [[u8; 3]; 3] = [[0x6b, 0x78, 0x3d], [0x9e, 0xa9, 0x5a], [0xcd, 0xd7, 0x8c]];
    let water = Image::decode_png(include_bytes!("../assets/tiles/water.png")).unwrap();
    let banked = water
        .rgba()
        .chunks(4)
        .filter(|pixel| pixel[3] == 255 && greens.contains(&[pixel[0], pixel[1], pixel[2]]))
        .count();
    assert_eq!(banked, 0, "green pixels in the water's sheet");
    // The other grounds keep the crops they had.
    for ground in ["grass", "ford", "path", "trees", "floor"] {
        assert_eq!(variant_corners(ground), VARIANT_CORNERS, "{ground}");
    }
}

/// Only water and the ford are reduced with the four water blues; every other ground keeps to
/// the bible's 18 (decided Nov 17, "Add a few blues": water and the ford reduce to blue, the rest
/// unchanged).
#[test]
fn only_water_takes_the_water_blues() {
    use minds_village::tile_art::{WATER_COLOURS, palette_for};
    let bible = include_str!("../art/bible.toml");
    let all = Palette::from_bible(bible).unwrap();
    assert_eq!(WATER_COLOURS.len(), 4);
    for ground in ["water", "ford"] {
        assert_eq!(palette_for(bible, ground).unwrap().len(), 22, "{ground}");
    }
    for ground in ["grass", "floor", "path", "trees"] {
        let palette = palette_for(bible, ground).unwrap();
        assert_eq!(palette.len(), 18, "{ground}");
        for index in 0..palette.len() {
            let rgb = palette.rgb(index);
            assert!(all.nearest(rgb) < 18, "{ground}: a water colour {rgb:?}");
        }
    }
    // The committed floor sheet holds no water colour.
    let floor = Image::decode_png(include_bytes!("../assets/tiles/floor.png")).unwrap();
    let eighteen = palette_for(bible, "floor").unwrap();
    for pixel in floor.rgba().chunks(4).filter(|pixel| pixel[3] == 255) {
        let rgb = [pixel[0], pixel[1], pixel[2]];
        assert_eq!(eighteen.rgb(eighteen.nearest(rgb)), rgb, "{rgb:?}");
    }
}

// --- roofs (map build 7; DECISIONS.md, Nov 17, "roofs, furniture and walls": "A texture per
// material", laid over each footprint with a darker rim and a ridge line) ---

fn rgb_at(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * image.size().0 + x) * 4) as usize;
    let rgba = image.rgba();
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

/// A roof's sheet is its whole keep reduced to a 128-pixel square, 8 master pixels to one, so a
/// house's or stall's roof (4 by 3 cells, 128 by 96 pixels) is cut from it whole, with no seams
/// (decided Nov 17, "Cut each roof whole"). The square repeats mirrored, which joins without a
/// seam; a building's place picks which of its four mirrorings the roof starts in. Over that, a
// rim round the roof a shade darker and a ridge through its middle along its length two shades
/// darker; and (Nov 18, "Roof eaves") a dark bark outline round it and an eave of [`ROOF_EAVE`]
/// rows along its bottom two shades darker; every pixel a palette colour.
#[test]
fn a_roof_is_cut_whole_with_a_darker_rim_and_ridge() {
    use engine_render::tiles::variant;
    use minds_village::tile_art::{
        ROOF_CROP_CELL, ROOF_EAVE, ROOF_RIDGE, ROOF_RIM, ROOF_SIDE, palette_for, roof_picture,
        roof_sheet,
    };
    let palette = palette_for(include_str!("../art/bible.toml"), "roof").unwrap();
    let master =
        Image::decode_png(include_bytes!("../art/masters/tile/roof-thatch-1.png")).unwrap();
    let sheet = roof_sheet(&master, &palette);
    assert_eq!((ROOF_SIDE, ROOF_CROP_CELL), (128, 8));
    assert_eq!(sheet.size(), (ROOF_SIDE, ROOF_SIDE));
    assert_eq!((ROOF_RIM, ROOF_RIDGE, ROOF_EAVE), (2, 2, 3));
    let ink = palette.rgb(palette.nearest([0x3f, 0x2b, 0x22]));
    // The sheet is the keep reduced: its first pixel the colour most of the keep's first 8 by 8
    // square is nearest.
    let mut counts = vec![0; palette.len()];
    for y in 0..8 {
        for x in 0..8 {
            counts[palette.nearest(rgb_at(&master, x, y))] += 1;
        }
    }
    let most = (0..counts.len())
        .max_by(|&a, &b| counts[a].cmp(&counts[b]).then(b.cmp(&a)))
        .unwrap();
    assert_eq!(rgb_at(&sheet, 0, 0), palette.rgb(most));
    // Where in the sheet a roof's pixel comes from: the square mirrored without end, from the
    // corner its place picks.
    let mirror = |i: u32| {
        let p = i % (2 * ROOF_SIDE);
        if p < ROOF_SIDE {
            p
        } else {
            2 * ROOF_SIDE - 1 - p
        }
    };
    let source = |at: (u32, u32), x: u32, y: u32| {
        let v = variant(at.0, at.1, 4);
        rgb_at(
            &sheet,
            mirror((v & 1) * ROOF_SIDE + x),
            mirror((v >> 1) * ROOF_SIDE + y),
        )
    };
    let darker = |rgb: [u8; 3]| palette.rgb(palette.darker(palette.nearest(rgb)));
    let darkest = |rgb: [u8; 3]| palette.rgb(palette.darker(palette.darker(palette.nearest(rgb))));
    // Houses at four places, so all four mirrorings are seen; and a big building's 8 by 6.
    let mut seen = std::collections::BTreeSet::new();
    let places: Vec<(u32, u32)> = (0..40).map(|i| (i * 7 % 50, i * 3 % 23)).collect();
    for &at in &places {
        seen.insert(variant(at.0, at.1, 4));
    }
    assert_eq!(seen.len(), 4);
    for (at, size) in places
        .iter()
        .map(|&at| (at, (4, 3)))
        .take(8)
        .chain([((5, 9), (8, 6)), ((2, 2), (2, 3))])
    {
        let roof = roof_picture(&sheet, &palette, at, size);
        let (width, height) = (size.0 * TILE, size.1 * TILE);
        assert_eq!(roof.size(), (width, height));
        let across = size.0 >= size.1;
        for y in 0..height {
            for x in 0..width {
                let rim = x < 2 || y < 2 || x >= width - 2 || y >= height - 2;
                let along = if across { (y, height) } else { (x, width) };
                let ridge = along.0 + 1 >= along.1 / 2 && along.0 < along.1 / 2 + 1;
                let outline = x == 0 || y == 0 || x == width - 1 || y == height - 1;
                let eave = y >= height - 1 - 3;
                let want = if outline {
                    ink
                } else if eave {
                    darkest(source(at, x, y))
                } else if rim {
                    darker(source(at, x, y))
                } else if ridge {
                    darkest(source(at, x, y))
                } else {
                    source(at, x, y)
                };
                assert_eq!(rgb_at(&roof, x, y), want, "{at:?} {size:?} at {x},{y}");
            }
        }
    }
}

/// The roof sheets the map draws are what the code makes from the owner's newest keeps, byte for
/// byte (the shingles' second keep, Nov 18, "Regenerate shingles").
#[test]
fn the_committed_roof_sheets_are_made_from_the_keeps() {
    use minds_village::tile_art::{palette_for, roof_sheet};
    let palette = palette_for(include_str!("../art/bible.toml"), "roof").unwrap();
    for (master, committed) in [
        (
            &include_bytes!("../art/masters/tile/roof-thatch-1.png")[..],
            &include_bytes!("../assets/tiles/roof-thatch.png")[..],
        ),
        (
            include_bytes!("../art/masters/tile/roof-shingles-2.png"),
            include_bytes!("../assets/tiles/roof-shingles.png"),
        ),
        (
            include_bytes!("../art/masters/tile/roof-canvas-1.png"),
            include_bytes!("../assets/tiles/roof-canvas.png"),
        ),
    ] {
        let made = roof_sheet(&Image::decode_png(master).unwrap(), &palette);
        let committed = Image::decode_png(committed).unwrap();
        assert!(
            committed.rgba() == made.rgba(),
            "run minds-village-tiles to make it again"
        );
    }
}

// --- furniture (map build 7; DECISIONS.md, Nov 17, "Generated per kind" and "Plain backdrop,
// keyed out") ---

/// A master of `side` pixels: a slightly uneven green backdrop, and `paint(x, y)` where it says.
fn on_backdrop(side: u32, paint: impl Fn(u32, u32) -> Option<[u8; 3]>) -> Image {
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let [r, g, b] =
                paint(x, y).unwrap_or([0, 0xb1 - ((x + y) % 7) as u8, 0x40 + (x % 5) as u8]);
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Image::new((side, side), rgba).unwrap()
}

/// A frame round a thing left from its picture's backdrop is keyed out with it where it joins
/// the backdrop (Nov 18, "Trim the frame in code"): the magenta backdrop's own shadow or mortar,
/// a shade of magenta, and a pale, nearly colourless halo (Nov 18, "Workbench halo"), so the
/// thing itself fills the footprint. White inside the thing, not joined to the backdrop, stays.
/// Only the kinds that gain by it are trimmed ("Only where it helps").
#[test]
fn a_frame_and_halo_from_the_backdrop_are_trimmed() {
    use minds_village::tile_art::{furniture_sprite, thing_sprite_trimmed};
    let palette = palette();
    let brown = [0x80, 0x4a, 0x24];
    let linen = [0xf0, 0xec, 0xe4];
    let halo = [0xc8, 0xc4, 0xc0];
    let shadow = [0x70, 0x20, 0x70];
    // A brown square 64..192 with a white square 112..144 in its middle, a pale halo 40..216 round it
    // and a dark magenta frame 24..232 round that.
    let master = on_backdrop(256, |x, y| {
        let inside = |a: u32, b: u32| (a..b).contains(&x) && (a..b).contains(&y);
        if inside(112, 144) {
            Some(linen)
        } else if inside(64, 192) {
            Some(brown)
        } else if inside(40, 216) {
            Some(halo)
        } else if inside(24, 232) {
            Some(shadow)
        } else {
            None
        }
    });
    let sprite = thing_sprite_trimmed(&master, &palette, (1, 1)).unwrap();
    assert_eq!(
        furniture_sprite("table", &master, &palette, (1, 1))
            .unwrap()
            .rgba(),
        sprite.rgba()
    );
    assert_ne!(
        furniture_sprite("anvil", &master, &palette, (1, 1))
            .unwrap()
            .rgba(),
        sprite.rgba(),
        "the anvil is keyed as before"
    );
    let at = |x: u32, y: u32| {
        let i = ((y * TILE + x) * 4) as usize;
        sprite.rgba()[i..i + 4].to_vec()
    };
    for (x, y) in [(2, 2), (TILE - 3, 2), (2, TILE - 3), (TILE - 3, TILE - 3)] {
        let p = at(x, y);
        assert_eq!(p[3], 255, "solid at {x}, {y}");
        assert_eq!(
            [p[0], p[1], p[2]],
            palette.rgb(palette.nearest(brown)),
            "brown, not the frame or halo, at {x}, {y}"
        );
    }
    let p = at(TILE / 2, TILE / 2);
    assert_eq!(
        [p[0], p[1], p[2]],
        palette.rgb(palette.nearest(linen)),
        "the white stays"
    );
}

/// A thing's sprite: its keep with the backdrop (the colour of its corners) keyed out, the
/// thing's bounding box scaled to its footprint, each pixel the palette colour most of its
/// square is, or clear where most is backdrop, and a 1-pixel outline two shades darker where
/// the thing meets the clear or the edge.
#[test]
fn a_things_sprite_is_its_keep_keyed_out_and_outlined() {
    use minds_village::tile_art::thing_sprite;
    let palette = palette();
    let rust = palette.rgb(palette.nearest([0xbe, 0x71, 0x3b]));
    let outline = palette.rgb(palette.darker(palette.darker(palette.nearest(rust))));
    // A rust block 400 by 200: its box fills a 2 by 1 footprint.
    let block = on_backdrop(1024, |x, y| {
        ((300..700).contains(&x) && (400..600).contains(&y)).then_some(rust)
    });
    let sprite = thing_sprite(&block, &palette, (2, 1)).unwrap();
    assert_eq!(sprite.size(), (64, 32));
    let at = |image: &Image, x: u32, y: u32| {
        let i = ((y * image.size().0 + x) * 4) as usize;
        let p = &image.rgba()[i..i + 4];
        (p[3] == 255).then(|| [p[0], p[1], p[2]])
    };
    for y in 0..32 {
        for x in 0..64 {
            let edge = x == 0 || y == 0 || x == 63 || y == 31;
            let want = if edge { outline } else { rust };
            assert_eq!(at(&sprite, x, y), Some(want), "{x},{y}");
        }
    }
    // A disc: clear in its box's corners, outlined where it meets the clear.
    let disc = on_backdrop(1024, |x, y| {
        let (dx, dy) = (x as i64 - 512, y as i64 - 512);
        (dx * dx + dy * dy < 300 * 300).then_some(rust)
    });
    let sprite = thing_sprite(&disc, &palette, (1, 1)).unwrap();
    assert_eq!(sprite.size(), (32, 32));
    assert_eq!(at(&sprite, 0, 0), None);
    assert_eq!(at(&sprite, 31, 31), None);
    assert_eq!(at(&sprite, 16, 16), Some(rust));
    assert_eq!(at(&sprite, 16, 0), Some(outline));
    for y in 0..32 {
        for x in 0..32 {
            let Some(colour) = at(&sprite, x, y) else {
                continue;
            };
            let clear_beside = [(0i32, -1i32), (1, 0), (0, 1), (-1, 0)]
                .iter()
                .any(|(dx, dy)| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    !(0..32).contains(&nx)
                        || !(0..32).contains(&ny)
                        || at(&sprite, nx as u32, ny as u32).is_none()
                });
            assert_eq!(colour, if clear_beside { outline } else { rust }, "{x},{y}");
        }
    }
    // Nothing but backdrop is refused.
    assert!(thing_sprite(&on_backdrop(256, |_, _| None), &palette, (1, 1)).is_err());
}

/// A kind's keep is its newest: the highest-numbered `<kind>-<n>.png`, so a keep picked again
/// (`thing-table-2.png`, Nov 18) takes over from the first; a longer name that starts the same is
/// another kind.
#[test]
fn a_kinds_keep_is_its_highest_numbered() {
    use minds_village::tile_art::newest_keep;
    let names = [
        "thing-table-1.png",
        "thing-table-10.png",
        "thing-table-2.png",
        "thing-tablet-30.png",
        "thing-table.prov.toml",
    ];
    assert_eq!(
        newest_keep(names.into_iter(), "thing-table").as_deref(),
        Some("thing-table-10.png")
    );
    assert_eq!(newest_keep(names.into_iter(), "thing-stool"), None);
}

/// Each furniture sprite the map draws is what the code makes from the owner's keep at its size,
/// byte for byte: `assets/things/<kind>-<cols>x<rows>.png`.
#[test]
fn the_committed_furniture_sprites_are_made_from_the_keeps() {
    use minds_village::tile_art::{furniture_sprite, newest_keep, palette_for};
    let root = env!("CARGO_MANIFEST_DIR");
    let palette = palette_for(include_str!("../art/bible.toml"), "thing").unwrap();
    let mut checked = 0;
    for entry in std::fs::read_dir(format!("{root}/assets/things")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let (kind, size) = name.rsplit_once('-').unwrap();
        let (cols, rows) = size.split_once('x').unwrap();
        let keeps: Vec<String> = std::fs::read_dir(format!("{root}/art/masters/prop"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        let keep = newest_keep(keeps.iter().map(String::as_str), &format!("thing-{kind}"))
            .unwrap_or_else(|| panic!("{kind} has a keep"));
        let master =
            Image::decode_png(&std::fs::read(format!("{root}/art/masters/prop/{keep}")).unwrap())
                .unwrap();
        let made = furniture_sprite(
            kind,
            &master,
            &palette,
            (cols.parse().unwrap(), rows.parse().unwrap()),
        )
        .unwrap();
        let committed = Image::decode_png(&std::fs::read(&path).unwrap()).unwrap();
        assert!(
            committed.rgba() == made.rgba(),
            "{name}: run minds-village-tiles"
        );
        checked += 1;
    }
    assert_eq!(checked, 14);
}

/// The inn's floor is drawn in code (Nov 18, "Planks drawn in code"): planks 8 pixels wide run
/// down every tile at the same places, with their joints inside a tile, never on its top or bottom
/// row, so any variant meets any other above or below it without a break; the variants differ in
/// where their joints fall; every pixel is a palette colour; and the committed sheet is what the
/// code draws.
#[test]
fn the_floor_is_planks_that_run_on_across_tiles() {
    use minds_village::tile_art::{floor_sheet, palette_for};
    let palette = palette_for(include_str!("../art/bible.toml"), "floor").unwrap();
    let sheet = floor_sheet(&palette);
    assert_eq!(sheet.size(), (TILE * 16, TILE * VARIANTS));
    let width = sheet.size().0;
    let at = |v: u32, x: u32, y: u32| {
        let i = (((v * TILE + y) * width + 15 * TILE + x) * 4) as usize;
        sheet.rgba()[i..i + 4].to_vec()
    };
    for a in 0..VARIANTS {
        for b in 0..VARIANTS {
            for x in 0..TILE {
                // A's bottom row runs on into B's top row: the same plank, the same colour.
                assert_eq!(
                    at(a, x, TILE - 1),
                    at(b, x, 0),
                    "variant {a} over {b} at x {x}"
                );
            }
        }
        for y in 0..TILE {
            // Its right edge is a gap between planks, and its left edge a plank: tiles side by
            // side run on too.
            assert_eq!(
                at(a, TILE - 1, y),
                at(0, TILE - 1, 0),
                "variant {a}'s gap at y {y}"
            );
        }
    }
    assert!(
        (1..VARIANTS).all(|v| (0..TILE).any(|y| (0..TILE).any(|x| at(v, x, y) != at(0, x, y)))),
        "the variants differ"
    );
    for pixel in sheet.rgba().chunks(4).filter(|p| p[3] == 255) {
        let rgb = [pixel[0], pixel[1], pixel[2]];
        assert_eq!(palette.rgb(palette.nearest(rgb)), rgb);
    }
    let committed = Image::decode_png(include_bytes!("../assets/tiles/floor.png")).unwrap();
    assert!(committed.rgba() == sheet.rgba(), "run minds-village-tiles");
}

/// A thing fills its cell even with specks left about its picture (Nov 18, "Bigger stools"):
/// pieces far smaller than the thing (under 2% of its biggest piece) are dropped before its box
/// is measured, so a speck in a corner neither widens the box nor shows.
#[test]
fn stray_specks_do_not_shrink_a_thing() {
    use minds_village::tile_art::thing_sprite;
    let palette = palette();
    let brown = [0x80, 0x4a, 0x24];
    // A brown square 96..160, and a 3-pixel speck near the top-left corner.
    let master = on_backdrop(256, |x, y| {
        let inside = |a: u32, b: u32| (a..b).contains(&x) && (a..b).contains(&y);
        if inside(96, 160) || inside(8, 11) {
            Some(brown)
        } else {
            None
        }
    });
    let sprite = thing_sprite(&master, &palette, (1, 1)).unwrap();
    let at = |x: u32, y: u32| sprite.rgba()[((y * TILE + x) * 4 + 3) as usize];
    for (x, y) in [(1, 1), (TILE - 2, 1), (1, TILE - 2), (TILE - 2, TILE - 2)] {
        assert_eq!(at(x, y), 255, "the square fills the cell at {x}, {y}");
    }
}

/// The shared edge is quiet (Nov 18, "A quiet shared edge"): one colour, the ground's most
/// common, so the ring every variant shares holds no speck to be stamped on every tile.
#[test]
fn the_shared_edge_holds_no_specks() {
    for (name, sheet, frames) in [
        ("grass", &include_bytes!("../assets/tiles/grass.png")[..], 1),
        ("water", &include_bytes!("../assets/tiles/water.png")[..], 4),
    ] {
        let sheet = Image::decode_png(sheet).unwrap();
        let width = sheet.size().0;
        for frame in 0..frames {
            let mut colours = std::collections::BTreeSet::new();
            for k in 0..TILE {
                for (x, y) in [(k, 0), (k, TILE - 1), (0, k), (TILE - 1, k)] {
                    let (px, py) = (15 * TILE + x, frame * TILE + y);
                    let i = ((py * width + px) * 4) as usize;
                    colours.insert(sheet.rgba()[i..i + 3].to_vec());
                }
            }
            assert_eq!(
                colours.len(),
                1,
                "{name} frame {frame}: {} colours",
                colours.len()
            );
        }
    }
}
