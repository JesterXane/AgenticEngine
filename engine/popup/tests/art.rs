//! Track F step 2, paper art made at load (`DECISIONS.md`, 2026-11-30, "Track F: the plan"): any
//! picture as a paper cut-out on cream, its rim grown round by true distance, and its soft drop
//! shadow, moved out of bar-test's and lanternfold's `cutout.rs` unchanged.

use engine_core::xxh3::xxh3_64;
use engine_popup::art::{PAPER, paper, rim, shadow};
use engine_render::image::Image;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A 40 by 30 picture: transparent, with an opaque red block from (10, 8) to (20, 18) and a faint
/// wash (alpha 60) beside it.
fn picture() -> Image {
    let (w, h) = (40u32, 30u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if (10..20).contains(&x) && (8..18).contains(&y) {
                rgba[i..i + 4].copy_from_slice(&[200, 30, 20, 255]);
            } else if (20..24).contains(&x) && (8..18).contains(&y) {
                rgba[i..i + 4].copy_from_slice(&[0, 0, 200, 60]);
            }
        }
    }
    Image::new((w, h), rgba).unwrap()
}

fn alpha(image: &Image, x: u32, y: u32) -> u8 {
    image.rgba()[((y * image.size().0 + x) * 4 + 3) as usize]
}

#[test]
fn a_rim_is_the_silhouette_grown_round() {
    let r = rim(&picture(), 3).unwrap();
    assert_eq!(r.size(), (40, 30));
    assert_eq!(alpha(&r, 15, 12), 255, "inside");
    assert_eq!(alpha(&r, 8, 12), 255, "2 out: inside the rim");
    assert_eq!(alpha(&r, 5, 12), 0, "5 out: past it");
    // Round, not square: the corner (10, 8) grown by 3 doesn't reach (7, 5), 4.2 away.
    assert_eq!(alpha(&r, 7, 5), 0);
    // The wash (alpha 60) is not silhouette: 4 past the block's right side is bare.
    assert_eq!(alpha(&r, 24, 12), 0);
}

#[test]
fn paper_is_paint_on_cream_cut_round_the_rim() {
    let p = paper(&picture(), 3).unwrap();
    let px = |x: u32, y: u32| {
        let i = ((y * 40 + x) * 4) as usize;
        p.rgba()[i..i + 4].to_vec()
    };
    assert_eq!(px(15, 12), vec![200, 30, 20, 255], "paint");
    assert_eq!(
        px(8, 12),
        vec![PAPER[0] as u8, PAPER[1] as u8, PAPER[2] as u8, 255],
        "cream in the rim"
    );
    assert_eq!(px(5, 12), vec![0, 0, 0, 0], "cut away");
}

#[test]
fn a_shadow_is_half_size_and_soft() {
    let s = shadow(&picture()).unwrap();
    assert_eq!(s.size(), (20, 15));
    assert!(
        s.rgba().chunks(4).all(|p| p[..3] == [255, 255, 255]),
        "white, to be tinted"
    );
    let middle = alpha(&s, 7, 6);
    assert!(middle > 0 && middle < 255, "blurred: {middle}");
    // Three blurs of 4 spread it far on so small a picture: the far corner is only faint.
    assert!(alpha(&s, 0, 0) < middle / 4, "far from it, faint");
}

/// The bytes made from the sample picture, so a change to the arithmetic shows. Recorded on the
/// first run of the code as moved (2026-11-30).
#[test]
fn the_art_is_byte_for_byte() {
    const GOLDEN: [u64; 3] = [0xdb9b_069a_b2d2_008e, 0x5cc8_e748_1b21_41e8, 0x4f15_64e7_8c37_1dee];
    let p = picture();
    let got = [
        xxh3_64(paper(&p, 3).unwrap().rgba()),
        xxh3_64(rim(&p, 3).unwrap().rgba()),
        xxh3_64(shadow(&p).unwrap().rgba()),
    ];
    assert_eq!(got, GOLDEN, "got {got:#x?}");
}
