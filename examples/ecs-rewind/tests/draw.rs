//! The Rewind showcase's layout (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13"): the floor,
//! the timeline's bars and the panel's summaries, checked without a GPU.

use ecs_rewind::draw::{
    BASE_BAR, DELTA_BAR, FLOOR, GUARD, MERCHANT, TIMELINE, VILLAGER, bar_rects, diff_summary,
    floor_corners, stage_at,
};
use ecs_rewind::sim::{Bar, STAGES};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_market_floor_fits_its_panel() {
    let [(left, top), (right, bottom)] = floor_corners();
    assert!(left >= FLOOR.0 && top >= FLOOR.1, "{left}, {top}");
    assert!(
        right <= FLOOR.0 + FLOOR.2 && bottom <= FLOOR.1 + FLOOR.3,
        "{right}, {bottom}"
    );
}

#[test]
fn a_bars_height_is_the_rows_it_holds_and_a_full_ring_fills_the_strip() {
    let bars: Vec<Bar> = (0..300)
        .map(|i| Bar {
            rows: if i % 60 == 0 { 12_000 } else { 2_000 },
            base: i % 60 == 0,
            step: i as u64,
        })
        .collect();
    let rects = bar_rects(&bars, 300);
    assert_eq!(rects.len(), 300);
    let (base, delta) = (rects[0], rects[1]);
    assert!(
        (base.3 / delta.3 - 6.0).abs() < 1e-6,
        "{} / {}",
        base.3,
        delta.3
    );
    // Every bar stands on the same line, inside the strip.
    for (x, y, w, h) in &rects {
        assert!((y + h - (rects[0].1 + rects[0].3)).abs() < 1e-6);
        assert!(*x >= TIMELINE.0 && x + w <= TIMELINE.0 + TIMELINE.2);
        assert!(*y >= TIMELINE.1 && y + h <= TIMELINE.1 + TIMELINE.3);
    }
    let last = rects[299];
    assert!(
        last.0 + last.2 > TIMELINE.0 + TIMELINE.2 - 20.0,
        "a full ring fills the strip"
    );
}

#[test]
fn the_roles_and_the_bars_have_colours_apart() {
    let colours = [VILLAGER, MERCHANT, GUARD, BASE_BAR, DELTA_BAR];
    for (i, a) in colours.iter().enumerate() {
        for b in &colours[i + 1..] {
            let apart: f32 = a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum();
            assert!(apart > 0.3, "{a:?} and {b:?}");
        }
    }
}

#[test]
fn each_tick_names_its_stage() {
    assert_eq!(stage_at(0), STAGES[0].0);
    for (name, at) in STAGES {
        assert_eq!(stage_at(at), name);
    }
    assert_eq!(stage_at(10_000), STAGES[6].0);
}

#[test]
fn the_diff_panel_counts_changed_components() {
    let diff = r#"{"from":0,"to":1,"spawned":[],"despawned":[],"changed":[{"entity":"1v0","component":"Pos","fields":[{"path":"x","from":0,"to":1}]},{"entity":"2v0","component":"Pos","fields":[{"path":"x","from":0,"to":1}]}],"relations":{"added":[],"removed":[],"changed":[]},"resources":[{"resource":"Ledger","fields":[{"path":"trades","from":3,"to":4}]}],"signals":{"sent":[],"delivered":[]}}"#;
    let summary = diff_summary(diff);
    assert!(summary.starts_with("2 components changed"), "{summary}");
    assert!(
        summary.contains("spawned none, despawned none"),
        "{summary}"
    );
    assert!(
        summary.contains(r#"resources: [{"resource":"Ledger""#),
        "{summary}"
    );
}
