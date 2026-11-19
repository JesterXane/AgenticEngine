//! Track E's demo on WARP (`DECISIONS.md`, 2026-11-19, "Track E demo"): every shot is drawn at
//! its size, and each reading says what its shot shows.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_shows_what_its_reading_says() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(rooms_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, rooms_demo::SHOTS);
    for (name, bytes) in &shots {
        let (w, h) = rooms_demo::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let has = |text: &str| {
        assert!(
            notices.iter().any(|n| n.contains(text)),
            "no {text} in {notices:#?}"
        )
    };
    has(
        "room: demo/meadow is (2400.0, 1080.0), 7 cards, 4 solids, 1 ground line, 3 entities, 1 exit; findings []",
    );
    for rule in [
        "[overlapping solids]",
        "[entity outside the room]",
        "[missing art]",
        "[exit doesn't match]",
    ] {
        has(rule);
    }
    has("chapter: demo/cave at (4400.0, 0.0)");
    has("e4-camera-meadow: step 200");
    has("in demo/meadow");
    has("in demo/cave, view centre");
    has("region Some(0)");
    has("plans: sheet (816, 216)");
}
