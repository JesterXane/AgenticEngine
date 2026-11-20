//! Track L's demo on WARP (`DECISIONS.md`, 2026-11-19, "Track L, the tutorial page"): every shot is
//! drawn at its size, and each reading says what its shot shows.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_shows_what_its_reading_says() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(story_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, story_demo::SHOTS);
    for (name, bytes) in &shots {
        let (w, h) = story_demo::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let has = |text: &str| {
        assert!(
            notices.iter().any(|n| n.contains(text)),
            "no {text} in {notices:#?}"
        )
    };
    // A third and two thirds of the fold, eased (smoothstep), and open.
    has("fold: openness 0.259, 0.741, 1.000");
    has("glyph/keyboard/space (the game's picture)");
    has("glyph/pad/south 56 wide");
    has("glyph/keyboard/escape");
    has("l3-keyboard: last device None, glyph glyph/keyboard/space");
    has("l4-pad: last device Some(Gamepad), glyph glyph/pad/south");
}
