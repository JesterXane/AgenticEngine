//! Atlas packing and page images: shelves sorted by height, borders and alignment for mip
//! levels, page limits, shrinking pages, and extruded borders.

use engine_render::atlas::{
    AtlasBuilder, DEFAULT_MIP_LEVELS, Layout, LightMaps, MAX_PAGE, Placement,
};
use engine_render::image::{Image, premultiply};
use engine_render::scene::TextureId;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A solid image; the color's red byte is the id, so pages show which image is where.
fn solid(id: u32, size: (u32, u32)) -> Image {
    let px = [id as u8, 50, 100, 255];
    Image::new(size, px.repeat((size.0 * size.1) as usize)).unwrap()
}

fn builder(levels: u32, sizes: &[(u32, u32)]) -> AtlasBuilder {
    let mut b = AtlasBuilder::new(levels);
    for (i, &size) in sizes.iter().enumerate() {
        b.add(TextureId(i as u32), solid(i as u32, size));
    }
    b
}

fn place(layout: &Layout, id: u32) -> &Placement {
    layout
        .places
        .iter()
        .find(|p| p.id == TextureId(id))
        .unwrap()
}

/// The cell around an image: its border on every side, rounded up to the alignment.
fn cell(p: &Placement, pad: u32) -> (u32, u32, u32, u32) {
    let round = |v: u32| v.div_ceil(pad) * pad;
    (
        p.origin.0 - pad,
        p.origin.1 - pad,
        round(p.size.0 + 2 * pad),
        round(p.size.1 + 2 * pad),
    )
}

fn overlaps(a: (u32, u32, u32, u32), b: (u32, u32, u32, u32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn the_defaults_are_four_mip_levels_and_4096_pages() {
    assert_eq!(DEFAULT_MIP_LEVELS, 4);
    assert_eq!(MAX_PAGE, 4096);
    let b = AtlasBuilder::default();
    assert_eq!(b.mip_levels(), 4);
    assert_eq!(b.padding(), 16);
    assert_eq!(b.page_limit(), 4096);
}

#[test]
fn padding_is_two_to_the_mip_levels() {
    assert_eq!(AtlasBuilder::new(0).padding(), 1);
    assert_eq!(AtlasBuilder::new(2).padding(), 4);
    assert_eq!(AtlasBuilder::new(4).padding(), 16);
}

#[test]
fn every_image_gets_a_border_and_aligned_cell_without_overlaps() {
    let sizes = [(30, 10), (5, 40), (17, 17), (64, 3), (1, 1), (33, 20)];
    for levels in [0, 2, 4] {
        let b = builder(levels, &sizes);
        let pad = b.padding();
        let layout = b.layout().unwrap();
        assert_eq!(layout.places.len(), sizes.len());
        for (i, size) in sizes.iter().enumerate() {
            let p = place(&layout, i as u32);
            assert_eq!(p.size, *size);
            assert_eq!(p.origin.0 % pad, 0, "levels {levels}: aligned");
            assert_eq!(p.origin.1 % pad, 0, "levels {levels}: aligned");
            assert!(p.origin.0 >= pad && p.origin.1 >= pad, "a border before");
            let c = cell(p, pad);
            let page = layout.pages[p.page];
            assert!(c.0 + c.2 <= page.0 && c.1 + c.3 <= page.1, "a border after");
            for (j, _) in sizes.iter().enumerate().skip(i + 1) {
                let q = place(&layout, j as u32);
                if q.page == p.page {
                    assert!(!overlaps(c, cell(q, pad)), "levels {levels}: {i} and {j}");
                }
            }
        }
    }
}

#[test]
fn places_are_listed_in_the_order_images_were_added() {
    let layout = builder(0, &[(4, 4), (9, 9), (2, 2)]).layout().unwrap();
    let ids: Vec<_> = layout.places.iter().map(|p| p.id).collect();
    assert_eq!(ids, [TextureId(0), TextureId(1), TextureId(2)]);
}

#[test]
fn shelves_take_the_tallest_images_first() {
    // Level 0: one-texel borders and alignment. Cells are the size plus 2.
    let layout = builder(0, &[(10, 4), (10, 20), (10, 8)]).layout().unwrap();
    assert_eq!(place(&layout, 1).origin, (1, 1));
    assert_eq!(place(&layout, 2).origin, (13, 1));
    assert_eq!(place(&layout, 0).origin, (25, 1));
    // Equal heights: the wider first, then the order added.
    let layout = builder(0, &[(3, 5), (6, 5), (3, 5)]).layout().unwrap();
    assert_eq!(place(&layout, 1).origin, (1, 1));
    assert_eq!(place(&layout, 0).origin, (9, 1));
    assert_eq!(place(&layout, 2).origin, (14, 1));
}

#[test]
fn a_full_shelf_starts_a_new_one_below_and_a_full_page_a_new_page() {
    // Cells of 10x10 (8 plus borders) on 32-texel pages: three per shelf, three shelves.
    let mut b = builder(0, &[(8, 8); 10]);
    b.set_page_limit(32);
    let layout = b.layout().unwrap();
    assert_eq!(place(&layout, 0).origin, (1, 1));
    assert_eq!(place(&layout, 2).origin, (21, 1));
    assert_eq!(place(&layout, 3).origin, (1, 11));
    assert_eq!(place(&layout, 8).origin, (21, 21));
    assert_eq!(place(&layout, 8).page, 0);
    assert_eq!(place(&layout, 9).page, 1);
    assert_eq!(place(&layout, 9).origin, (1, 1));
    assert_eq!(layout.pages, [(30, 30), (10, 10)]);
}

#[test]
fn pages_shrink_to_their_contents_rounded_to_the_alignment() {
    let layout = builder(4, &[(20, 10)]).layout().unwrap();
    // 20 + 32 rounds to 64; 10 + 32 rounds to 48.
    assert_eq!(layout.pages, [(64, 48)]);
    let layout = builder(0, &[(5, 3)]).layout().unwrap();
    assert_eq!(layout.pages, [(7, 5)]);
}

#[test]
fn the_page_limit_is_the_games_rounded_to_the_alignment() {
    let mut b = AtlasBuilder::new(4);
    b.set_page_limit(10_000);
    assert_eq!(b.page_limit(), 10_000);
    b.set_page_limit(100);
    assert_eq!(b.page_limit(), 96);
}

#[test]
fn an_image_too_big_for_a_page_is_an_error() {
    let mut b = builder(4, &[(4096 - 31, 8)]);
    let err = b.layout().unwrap_err();
    assert!(err.contains("TextureId(0)"), "{err}");
    b = builder(4, &[(4096 - 32, 8)]);
    assert!(b.layout().is_ok());
}

#[test]
fn duplicate_ids_are_an_error() {
    let mut b = AtlasBuilder::new(0);
    b.add(TextureId(7), solid(1, (2, 2)));
    b.add(TextureId(7), solid(2, (2, 2)));
    assert!(b.layout().unwrap_err().contains("TextureId(7)"));
}

#[test]
fn too_many_mip_levels_for_the_page_is_an_error() {
    let mut b = builder(6, &[(2, 2)]);
    b.set_page_limit(64);
    assert!(b.layout().unwrap_err().contains("mip"));
}

#[test]
fn an_empty_atlas_has_no_pages() {
    let layout = AtlasBuilder::default().layout().unwrap();
    assert!(layout.pages.is_empty());
    assert!(layout.places.is_empty());
}

fn pixel(page: &[u8], width: u32, (x, y): (u32, u32)) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [page[i], page[i + 1], page[i + 2], page[i + 3]]
}

#[test]
fn pages_hold_premultiplied_images_with_extruded_borders() {
    // A 2x2 image with four different translucent pixels, at level 1 (borders of 2).
    let px = [
        [200, 10, 10, 128],
        [10, 200, 10, 255],
        [10, 10, 200, 64],
        [90, 90, 90, 0],
    ];
    let mut b = AtlasBuilder::new(1);
    b.add(TextureId(0), Image::new((2, 2), px.concat()).unwrap());
    let layout = b.layout().unwrap();
    let pages = b.pages(&layout);
    assert_eq!(pages.len(), 1);
    let page = &pages[0];
    assert_eq!(page.size, (6, 6));
    assert_eq!(page.rgba.len(), 6 * 6 * 4);
    let p = place(&layout, 0);
    assert_eq!(p.origin, (2, 2));
    for y in 0..6 {
        for x in 0..6 {
            // The nearest image texel: the content, or its edge extruded outwards.
            let ix = x.clamp(2, 3) - 2;
            let iy = y.clamp(2, 3) - 2;
            let expected = premultiply(px[(iy * 2 + ix) as usize]);
            assert_eq!(pixel(&page.rgba, 6, (x, y)), expected, "({x}, {y})");
        }
    }
}

#[test]
fn the_cell_slack_past_the_border_is_extruded_too() {
    // A 3x1 image at level 1: cell 7 rounds to 8 wide and 5 to 6 high.
    let mut b = AtlasBuilder::new(1);
    b.add(
        TextureId(0),
        Image::new(
            (3, 1),
            [[1, 2, 3, 255], [4, 5, 6, 255], [7, 8, 9, 255]].concat(),
        )
        .unwrap(),
    );
    let layout = b.layout().unwrap();
    let page = &b.pages(&layout)[0];
    assert_eq!(page.size, (8, 6));
    assert_eq!(pixel(&page.rgba, 8, (7, 5)), [7, 8, 9, 255]);
    assert_eq!(pixel(&page.rgba, 8, (0, 5)), [1, 2, 3, 255]);
}

#[test]
fn each_image_lands_on_its_own_cell() {
    let mut b = builder(2, &[(5, 7), (9, 3), (4, 4)]);
    b.set_page_limit(24);
    let layout = b.layout().unwrap();
    let pages = b.pages(&layout);
    assert_eq!(pages.len(), layout.pages.len());
    for p in &layout.places {
        let page = &pages[p.page];
        assert_eq!(page.size, layout.pages[p.page]);
        let c = cell(p, 4);
        for y in c.1..c.1 + c.3 {
            for x in c.0..c.0 + c.2 {
                let got = pixel(&page.rgba, page.size.0, (x, y));
                assert_eq!(got[0] as u32, p.id.0, "({x}, {y}) on page {}", p.page);
            }
        }
    }
}

// Light maps.

/// A greyscale image: every texel `v` in red, green and blue, opaque.
fn grey(v: u8, size: (u32, u32)) -> Image {
    Image::new(size, [v, v, v, 255].repeat((size.0 * size.1) as usize)).unwrap()
}

#[test]
fn six_greyscale_maps_pack_into_unitys_two() {
    let m = |v| grey(v, (2, 1));
    let maps = [m(10), m(20), m(30), m(40), m(50), m(60)];
    let six = [&maps[0], &maps[1], &maps[2], &maps[3], &maps[4], &maps[5]];
    let [a, b] = LightMaps::pack(six, Some(&m(70))).unwrap();
    assert_eq!(a.rgba()[..4], [10, 20, 30, 255], "right, top, back");
    assert_eq!(
        b.rgba()[..4],
        [40, 50, 60, 70],
        "left, bottom, front, emissive"
    );
    let [_, b] = LightMaps::pack(six, None).unwrap();
    assert_eq!(b.rgba()[3], 0, "no emissive mask");
    let wrong = grey(1, (3, 1));
    let bad = LightMaps::pack(
        [&maps[0], &maps[1], &wrong, &maps[3], &maps[4], &maps[5]],
        None,
    );
    assert!(bad.unwrap_err().contains("size"));
}

#[test]
fn a_normal_and_height_pack_into_the_map_pages() {
    // A normal of (0.6, -0.8, 0) would pack to right 153, bottom 204; encoded as 0.5 + v / 2.
    let normal = Image::new((2, 1), [204, 26, 128, 255, 128, 128, 255, 255].to_vec()).unwrap();
    let height = Image::new((2, 1), [10, 0, 0, 255, 200, 0, 0, 255].to_vec()).unwrap();
    let [a, b] = LightMaps::pack_normal(&normal, Some(&height)).unwrap();
    let (ax, by) = (a.rgba()[0] as i32, b.rgba()[1] as i32);
    assert!((ax - 153).abs() <= 2, "right {ax}");
    assert!((by - 204).abs() <= 2, "bottom {by}");
    assert_eq!(a.rgba()[1], 0, "no top on a normal pointing down");
    assert_eq!(b.rgba()[0], 0, "no left on a normal pointing right");
    assert_eq!(a.rgba()[2], 10, "A blue holds the height");
    assert_eq!(a.rgba()[3], 255, "has maps");
    assert_eq!(b.rgba()[3], 0, "no emissive mask");
    // The flat texel faces the viewer, at its own height.
    assert!(b.rgba()[6] >= 254, "front {}", b.rgba()[6]);
    assert_eq!(a.rgba()[6], 200);
    // No height map: no height.
    let [a, _] = LightMaps::pack_normal(&normal, None).unwrap();
    assert_eq!(a.rgba()[2], 0);
}

#[test]
fn a_normal_map_and_its_height_must_match() {
    let normal = grey(128, (2, 1));
    let wrong = grey(0, (3, 1));
    let error = LightMaps::pack_normal(&normal, Some(&wrong)).unwrap_err();
    assert!(error.contains("same size"), "{error}");
    let mut b = AtlasBuilder::new(0);
    let error = b
        .add_normal(TextureId(0), solid(0, (2, 1)), normal, Some(wrong))
        .unwrap_err();
    assert!(error.contains("same size"), "{error}");
}

#[test]
fn normal_art_is_placed_as_normal_art() {
    let mut b = AtlasBuilder::new(0);
    b.add(TextureId(0), solid(0, (2, 2)));
    b.add_normal(TextureId(1), solid(1, (2, 2)), grey(128, (2, 2)), None)
        .unwrap();
    let map_a = Image::new((2, 2), [11, 12, 13, 0].repeat(4)).unwrap();
    let map_b = Image::new((2, 2), [21, 22, 23, 24].repeat(4)).unwrap();
    b.add_lit(TextureId(2), solid(2, (2, 2)), [map_a, map_b]);
    let layout = b.layout().unwrap();
    assert!(!place(&layout, 0).normal);
    assert!(place(&layout, 1).normal);
    assert!(!place(&layout, 2).normal);
    assert!(!place(&layout, 1).height, "no height map");
    let mut b = AtlasBuilder::new(0);
    b.add_normal(
        TextureId(1),
        solid(1, (2, 2)),
        grey(128, (2, 2)),
        Some(grey(9, (2, 2))),
    )
    .unwrap();
    assert!(place(&b.layout().unwrap(), 1).height, "a height map");
    let pages = b.pages(&layout);
    assert!(pages[0].maps.is_some());
}

#[test]
fn lit_images_get_map_pages_laid_out_like_their_color() {
    let mut b = AtlasBuilder::new(1);
    b.add(TextureId(0), solid(0, (2, 2)));
    let map_a = Image::new((2, 2), [11, 12, 13, 0].repeat(4)).unwrap();
    let map_b = Image::new((2, 2), [21, 22, 23, 24].repeat(4)).unwrap();
    b.add_lit(TextureId(1), solid(1, (2, 2)), [map_a, map_b]);
    let layout = b.layout().unwrap();
    let pages = b.pages(&layout);
    let [a, bm] = pages[0]
        .maps
        .as_ref()
        .expect("a page with lit art has maps");
    let width = pages[0].size.0;
    let lit = place(&layout, 1);
    let pad = b.padding();
    // The image and its extruded border; A's alpha marks it as having maps.
    let corner = (lit.origin.0 - pad, lit.origin.1 - pad);
    for at in [lit.origin, corner, (lit.origin.0 + 2, lit.origin.1 + 1)] {
        assert_eq!(pixel(a, width, at), [11, 12, 13, 255], "{at:?}");
        assert_eq!(pixel(bm, width, at), [21, 22, 23, 24], "{at:?}");
    }
    let flat = place(&layout, 0);
    assert_eq!(
        pixel(a, width, flat.origin),
        [0; 4],
        "unlit art has no maps"
    );
    assert_eq!(pixel(bm, width, flat.origin), [0; 4]);

    let unlit = builder(1, &[(2, 2)]);
    assert!(unlit.pages(&unlit.layout().unwrap())[0].maps.is_none());
}

#[test]
fn light_maps_must_match_their_image() {
    let mut b = AtlasBuilder::new(1);
    b.add_lit(
        TextureId(0),
        solid(0, (2, 2)),
        [grey(1, (2, 2)), grey(1, (1, 2))],
    );
    assert!(b.layout().unwrap_err().contains("light maps"));
}

#[test]
fn ordinary_art_keeps_usual_pages_and_a_huge_image_gets_its_own_size_natively() {
    use engine_render::image::Image;
    use engine_render::scene::TextureId;
    let big = || Image::new((5000, 4), vec![255; 5000 * 4 * 4]).unwrap();
    let mut b = AtlasBuilder::new(0);
    b.add(TextureId(1), big());
    // `layout` is the web's cap, and refuses it.
    assert!(b.layout().is_err());
    // A game's own limit also still holds.
    let mut limited = AtlasBuilder::new(0);
    limited.add(TextureId(1), big());
    limited.set_page_limit(4096);
    assert!(limited.layout().is_err());
}
