//! Track F step 4, the book's pictures (`DECISIONS.md`, 2026-11-30, "Track F: the plan"): the
//! grain, the page edge, the gutter's shadow and the facing page, made at load, moved out of the
//! games unchanged.

use engine_core::xxh3::xxh3_64;
use engine_popup::book::{FACING_PAPER, GRAIN_SIZE, PAGE_EDGE, facing, grain, gutter, pages};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_grain_is_mostly_clear() {
    let g = grain((256, 144)).unwrap();
    assert_eq!(g.size(), (256, 144));
    let alphas: Vec<u8> = g.rgba().chunks(4).map(|p| p[3]).collect();
    let mean = alphas.iter().map(|&a| f64::from(a)).sum::<f64>() / alphas.len() as f64;
    assert!(mean < 64.0, "faint on the whole: {mean}");
    assert!(alphas.iter().any(|&a| a > 100), "with some tooth");
}

#[test]
fn the_page_edge_is_ruled_cream() {
    let p = pages(28).unwrap();
    assert_eq!(p.size(), (28, 8));
    let px = |x: usize| p.rgba()[x * 4..x * 4 + 4].to_vec();
    assert_eq!(px(3), vec![170, 155, 128, 255], "a page line every 4");
    assert!(p.rgba().chunks(4).all(|c| c[3] == 255));
}

#[test]
fn the_gutter_deepens_toward_the_crease() {
    let g = gutter().unwrap();
    assert_eq!(g.size(), (128, 4));
    let a: Vec<u8> = g.rgba().chunks(4).take(128).map(|p| p[3]).collect();
    assert_eq!(a[0], 0, "clear on the page");
    assert!(a.windows(2).all(|w| w[1] >= w[0]), "deepening");
    assert!(a[127] > 230, "dark at the crease: {}", a[127]);
}

#[test]
fn the_facing_page_rises_out_of_the_dark_to_its_paper() {
    let f = facing(FACING_PAPER).unwrap();
    let px = |x: usize| f.rgba()[x * 4..x * 4 + 3].to_vec();
    assert_eq!(px(0), vec![10, 12, 22], "the crease's dark");
    assert_eq!(px(127), vec![118, 110, 92], "plain paper past the turn");
}

/// Each picture's bytes at the games' sizes, so a change shows. Recorded on the first run of the
/// code as moved (2026-11-30).
#[test]
fn the_book_is_byte_for_byte() {
    const GOLDEN: [u64; 4] = [
        0x95e0_9143_bb4b_e376,
        0x3c93_be9f_f51e_1ccd,
        0x69fb_b45e_8cfd_90ec,
        0xe156_43d0_d0b7_175d,
    ];
    let got = [
        xxh3_64(grain(GRAIN_SIZE).unwrap().rgba()),
        xxh3_64(pages(PAGE_EDGE).unwrap().rgba()),
        xxh3_64(gutter().unwrap().rgba()),
        xxh3_64(facing(FACING_PAPER).unwrap().rgba()),
    ];
    assert_eq!(got, GOLDEN, "got {got:#x?}");
}
