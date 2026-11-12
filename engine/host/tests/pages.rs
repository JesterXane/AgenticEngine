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

/// The browser's own gestures (panning, pinch zoom, double-tap zoom) stay off the game's
/// canvas, so on-screen controls get every touch (track G, M2; `DECISIONS.md`, 2026-11-09,
/// "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": the page uses `touch-action: none`).
/// The host appends the canvas, so the pages style every canvas.
#[test]
fn every_page_turns_the_browsers_gestures_off_on_the_canvas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for page in PAGES {
        let html = std::fs::read_to_string(root.join(page)).unwrap();
        let rule = html
            .lines()
            .map(str::trim)
            .find(|line| line.starts_with("canvas {"))
            .unwrap_or_else(|| panic!("{page} has no canvas rule"));
        assert!(rule.contains("touch-action: none;"), "{page}: {rule}");
    }
}

/// The host sets the same on the canvas element it creates, so a game page that forgets the
/// rule is still covered (`DECISIONS.md`, 2026-11-11, "Track G, the modules' second passes").
/// The browser test in `tests/browser.rs` reads it back from the real canvas.
#[test]
fn the_host_styles_its_canvas_to_fill_its_parent_with_the_browsers_gestures_off() {
    let style = engine_host::CANVAS_STYLE;
    let value = |property: &str| {
        style
            .iter()
            .find(|(name, _)| *name == property)
            .map(|(_, value)| *value)
    };
    assert_eq!(value("touch-action"), Some("none"));
    assert_eq!(value("display"), Some("block"));
    assert_eq!(value("width"), Some("100%"));
    assert_eq!(value("height"), Some("100%"));
}
