//! The engine's baked default font, exposed for games (track G, packaging a game outside the
//! engine, Q5 (a), step E11): its bytes are the files in `assets/fonts`, and every page its
//! metrics name is there at its size.

use engine_render::default_font::{METRICS, PAGES, font, pages};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_default_fonts_bytes_are_the_baked_files() {
    assert_eq!(
        METRICS,
        include_str!("../../../assets/fonts/noto-sans.msdf.txt")
    );
    assert_eq!(PAGES.len(), 1);
    assert_eq!(PAGES[0].0, "noto-sans-0.msdf.png");
    assert_eq!(
        PAGES[0].1,
        include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png")
    );
}

#[test]
fn every_page_the_metrics_name_is_given_at_its_size() {
    let font = font().unwrap_or_else(|e| panic!("{e}"));
    let names: Vec<&str> = font.pages.iter().map(|(n, _, _)| n.as_str()).collect();
    let given: Vec<&str> = PAGES.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, given, "the same pages, in the same order");
    let images = pages().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(images.len(), font.pages.len());
    for (image, (name, w, h)) in images.iter().zip(&font.pages) {
        assert_eq!(image.size(), (*w, *h), "{name}");
    }
}

#[test]
fn the_default_font_draws_the_latin_letters() {
    let font = font().unwrap_or_else(|e| panic!("{e}"));
    for c in ['A', 'z', '0', '?'] {
        assert!(font.glyph(c).quad.is_some(), "{c}");
    }
}
