//! The web pages fill the display, notch included, so the host's safe area is what keeps UI
//! clear of it (track G, M1: safe-area insets from the host, plus `viewport-fit=cover`).
#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;

const PAGES: [&str; 5] = [
    "examples/gi-level/web/index.html",
    "examples/glassworks/web/index.html",
    "examples/host-demo/web/index.html",
    "examples/look-test/web/index.html",
    "examples/look-test/web/itch.html",
];

#[test]
fn every_page_covers_the_display_with_its_viewport() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for page in PAGES {
        let html = std::fs::read_to_string(root.join(page)).unwrap();
        let meta = html
            .lines()
            .find(|line| line.contains(r#"name="viewport""#))
            .unwrap_or_else(|| panic!("{page} has no viewport meta"));
        assert!(
            meta.contains("viewport-fit=cover"),
            "{page}: {}",
            meta.trim()
        );
    }
}
