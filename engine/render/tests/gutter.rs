//! The gutter lint (`DECISIONS.md`, 2026-11-12, "Track G, M2's demo: bleed between packed
//! pieces"): a sub-rectangle of an atlas image drawn with smooth (linear) sampling, whose
//! neighbouring texels inside the image differ from its own edge texels, is named; one whose
//! edges sit on the image's border (the atlas pads those), or which has a border of its own edge
//! texels, isn't. Nothing is drawn or packed differently.

use engine_render::atlas::{AtlasBuilder, Sampling, gutter_lint};
use engine_render::image::Image;
use engine_render::scene::{Rect, TextureId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RED: [u8; 4] = [200, 40, 40, 255];
const BLUE: [u8; 4] = [40, 40, 200, 255];
const GREEN: [u8; 4] = [40, 200, 40, 255];

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// An image `size` big with each texel coloured by `texel(x, y)`.
fn image(size: (u32, u32), texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut rgba = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            rgba.extend_from_slice(&texel(x, y));
        }
    }
    Image::new(size, rgba).unwrap()
}

/// Two 16x16 cells edge to edge: red on the left, blue on the right.
fn touching() -> Image {
    image((32, 16), |x, _| if x < 16 { RED } else { BLUE })
}

/// The same two cells laid out with a gutter: each 16x16 cell sits one texel in from an 18x18
/// slot whose border repeats the cell's edge texels.
fn padded() -> Image {
    image((36, 18), |x, _| if x < 18 { RED } else { BLUE })
}

#[test]
fn a_piece_touching_its_neighbour_is_named_with_the_side_it_touches_on() {
    let left = gutter_lint(TextureId(7), &touching(), rect(0.0, 0.0, 16.0, 16.0))
        .expect("the red cell's right edge reads the blue cell");
    assert!(left.contains("TextureId(7)"), "{left}");
    assert!(left.contains("(0, 0, 16x16)"), "{left}");
    assert!(left.contains("right"), "{left}");
    assert!(!left.contains("left"), "{left}");
    let right = gutter_lint(TextureId(7), &touching(), rect(16.0, 0.0, 16.0, 16.0))
        .expect("the blue cell's left edge reads the red cell");
    assert!(right.contains("left"), "{right}");
    assert!(!right.contains("right"), "{right}");
}

#[test]
fn edges_on_the_images_border_need_no_gutter() {
    let whole = image((16, 16), |x, y| if (x + y) % 2 == 0 { RED } else { BLUE });
    assert_eq!(
        gutter_lint(TextureId(1), &whole, rect(0.0, 0.0, 16.0, 16.0)),
        None
    );
    // A source reaching past the image counts as on its border there.
    assert_eq!(
        gutter_lint(TextureId(1), &whole, rect(-4.0, -4.0, 24.0, 24.0)),
        None
    );
}

#[test]
fn a_border_of_the_pieces_own_edge_texels_is_a_gutter() {
    let art = padded();
    assert_eq!(
        gutter_lint(TextureId(2), &art, rect(1.0, 1.0, 16.0, 16.0)),
        None
    );
    assert_eq!(
        gutter_lint(TextureId(2), &art, rect(19.0, 1.0, 16.0, 16.0)),
        None
    );
}

#[test]
fn a_gutter_that_differs_in_one_texel_is_not_a_gutter() {
    // The padded red cell, with one texel of its right gutter green.
    let art = image((36, 18), |x, y| match (x, y) {
        (17, 9) => GREEN,
        (x, _) if x < 18 => RED,
        _ => BLUE,
    });
    let lint = gutter_lint(TextureId(3), &art, rect(1.0, 1.0, 16.0, 16.0))
        .expect("one texel of the gutter is another colour");
    assert!(lint.contains("right"), "{lint}");
}

#[test]
fn the_diagonal_texel_at_a_corner_counts() {
    // A red cell inside a red border, except the texel off its bottom-right corner.
    let art = image((18, 18), |x, y| if (x, y) == (17, 17) { BLUE } else { RED });
    assert!(gutter_lint(TextureId(4), &art, rect(1.0, 1.0, 16.0, 16.0)).is_some());
}

#[test]
fn transparent_neighbours_of_a_transparent_edge_match_whatever_their_colour() {
    // Sampled premultiplied, a fully transparent texel is (0, 0, 0, 0) whatever its colour.
    let clear_red = [255, 0, 0, 0];
    let clear_blue = [0, 0, 255, 0];
    let art = image((32, 16), |x, _| match x {
        15 => clear_red,
        16 => clear_blue,
        x if x < 16 => RED,
        _ => BLUE,
    });
    assert_eq!(
        gutter_lint(TextureId(5), &art, rect(0.0, 0.0, 16.0, 16.0)),
        None
    );
}

#[test]
fn a_fractional_source_is_checked_on_the_texels_it_covers() {
    // Covering texels 0 to 15 of the touching pair: the right edge still reads blue.
    assert!(gutter_lint(TextureId(6), &touching(), rect(0.25, 0.5, 15.5, 15.0)).is_some());
    // An empty or non-finite source draws nothing to bleed.
    assert_eq!(
        gutter_lint(TextureId(6), &touching(), rect(4.0, 4.0, 0.0, 8.0)),
        None
    );
    assert_eq!(
        gutter_lint(TextureId(6), &touching(), rect(f64::NAN, 0.0, 16.0, 16.0)),
        None
    );
}

#[test]
fn the_builder_lints_each_source_once_and_only_when_sampling_smoothly() {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(TextureId(10), touching());
    atlas.add(TextureId(11), padded());
    let sources = [
        (TextureId(10), rect(0.0, 0.0, 16.0, 16.0)),
        (TextureId(10), rect(0.0, 0.0, 16.0, 16.0)),
        (TextureId(10), rect(16.0, 0.0, 16.0, 16.0)),
        (TextureId(11), rect(1.0, 1.0, 16.0, 16.0)),
        // Not in this atlas: left to the atlas that holds it.
        (TextureId(99), rect(0.0, 0.0, 1.0, 1.0)),
    ];
    let lints = atlas.gutter_lints(sources);
    assert_eq!(lints.len(), 2, "{lints:#?}");
    assert!(
        lints.iter().all(|l| l.contains("TextureId(10)")),
        "{lints:#?}"
    );
    atlas.set_sampling(Sampling::Nearest);
    assert!(atlas.gutter_lints(sources).is_empty());
}
