//! Runtime glyph helpers (built with or without the `runtime-text` feature): the signed
//! distance transform, downsampling, field encoding, size buckets, and the shelf packer for
//! runtime glyph pages.

use engine_render::glyphs::{ShelfPacker, distance_field, downsample, encode_field, size_bucket};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn a_half_plane_gives_signed_distances_to_its_edge() {
    // Columns 0 to 3 inside, 4 to 7 outside: the edge runs between pixels 3 and 4.
    let (w, h) = (8, 3);
    let mask: Vec<u8> = (0..w * h)
        .map(|i| if i % w < 4 { 255 } else { 0 })
        .collect();
    let d = distance_field(&mask, (w as u32, h as u32));
    for y in 0..h {
        for x in 0..w {
            let expected = 3.5 - x as f32;
            assert!(
                close(d[y * w + x], expected),
                "({x}, {y}): {}",
                d[y * w + x]
            );
        }
    }
}

#[test]
fn distances_are_euclidean_not_manhattan() {
    // One inside pixel at (0, 0) in a 5x5 mask.
    let mut mask = vec![0u8; 25];
    mask[0] = 255;
    let d = distance_field(&mask, (5, 5));
    assert!(close(d[0], 0.5));
    // (3, 4) is 5 pixels from (0, 0), so 4.5 from that pixel's edge.
    assert!(close(d[4 * 5 + 3], -4.5));
    assert!(close(d[5 + 1], -(2f32.sqrt() - 0.5)));
}

#[test]
fn coverage_is_inside_from_half_up() {
    let d = distance_field(&[127, 128], (2, 1));
    assert!(d[0] < 0.0 && d[1] > 0.0);
}

#[test]
fn an_empty_or_full_mask_is_far_out_or_far_in() {
    let out = distance_field(&[0; 9], (3, 3));
    assert!(out.iter().all(|&d| d < -1000.0));
    let full = distance_field(&[255; 9], (3, 3));
    assert!(full.iter().all(|&d| d > 1000.0));
}

#[test]
fn downsampling_averages_blocks_in_the_smaller_texels() {
    // A 4x2 field of 0..8, shrunk by 2: each texel averages a 2x2 block, divided by 2.
    let field: Vec<f32> = (0..8).map(|v| v as f32).collect();
    let (small, size) = downsample(&field, (4, 2), 2);
    assert_eq!(size, (2, 1));
    assert_eq!(
        small,
        [
            (0.0 + 1.0 + 4.0 + 5.0) / 4.0 / 2.0,
            (2.0 + 3.0 + 6.0 + 7.0) / 8.0
        ]
    );
}

#[test]
fn fields_encode_like_the_baked_msdf() {
    // 0.5 at the edge, saturating at half the range either way.
    assert_eq!(encode_field(0.0, 8.0), 128);
    assert_eq!(encode_field(4.0, 8.0), 255);
    assert_eq!(encode_field(-4.0, 8.0), 0);
    assert_eq!(encode_field(-100.0, 8.0), 0);
    assert_eq!(encode_field(2.0, 8.0), 191);
}

#[test]
fn size_buckets_are_powers_of_two_from_8_to_256() {
    assert_eq!(size_bucket(1.0), Some(8));
    assert_eq!(size_bucket(8.0), Some(8));
    assert_eq!(size_bucket(8.5), Some(16));
    assert_eq!(size_bucket(100.0), Some(128));
    assert_eq!(size_bucket(256.0), Some(256));
    assert_eq!(size_bucket(5000.0), Some(256));
    for bad in [0.0, -3.0, f64::NAN, f64::INFINITY] {
        assert_eq!(size_bucket(bad), None, "{bad}");
    }
}

#[test]
fn the_packer_fills_shelves_then_pages_then_refuses() {
    let mut packer = ShelfPacker::new(32, 2);
    assert_eq!(packer.allocate((10, 8)), Some((0, (0, 0))));
    assert_eq!(
        packer.allocate((10, 5)),
        Some((0, (10, 0))),
        "fits the shelf"
    );
    assert_eq!(packer.allocate((12, 8)), Some((0, (20, 0))));
    assert_eq!(
        packer.allocate((4, 4)),
        Some((0, (0, 8))),
        "a new shelf below"
    );
    // 21 tall doesn't fit below the 12 used on page 0.
    assert_eq!(packer.allocate((30, 21)), Some((1, (0, 0))), "a new page");
    assert_eq!(packer.pages(), 2);
    assert_eq!(packer.allocate((30, 21)), None, "two pages are full");
    assert_eq!(packer.allocate((40, 1)), None, "too wide for any page");
    packer.reset();
    assert_eq!(packer.pages(), 0);
    assert_eq!(packer.allocate((30, 21)), Some((0, (0, 0))));
}

#[test]
fn a_shelf_takes_only_items_no_taller_than_itself() {
    let mut packer = ShelfPacker::new(64, 1);
    packer.allocate((8, 8));
    // Taller than the first shelf: it opens a shelf below.
    assert_eq!(packer.allocate((8, 12)), Some((0, (0, 8))));
    // Short enough for the first shelf again.
    assert_eq!(packer.allocate((8, 6)), Some((0, (8, 0))));
}
