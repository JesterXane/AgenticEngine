//! What track A's demo document claims, checked on WARP: the lint finds the 80-unit step slip on
//! all four sides and nothing once it is fixed, the strips run the steps F4 to F6 say, and every
//! shot is the size it is said to be.

#![cfg(all(feature = "debug-view", not(target_arch = "wasm32")))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

fn run() -> (Vec<(String, usize)>, Vec<String>) {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(debug_view::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    (shots, notices)
}

#[test]
fn the_demo_shows_what_its_document_says() {
    let (shots, notices) = run();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "scene-off",
            "scene-on",
            "slip-off",
            "slip-on",
            "slip-fixed-on",
            "lantern-bug-off",
            "lantern-bug-on",
            "lantern-fixed-off",
            "lantern-fixed-on",
            "time-full",
            "time-quarter",
            "time-paused-f5",
        ]
    );
    for (name, bytes) in &shots {
        let (w, h) = debug_view::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }

    let slip: Vec<&String> = notices.iter().filter(|n| n.starts_with("slip: ")).collect();
    assert_eq!(slip[0], "slip: 4 finding(s)", "{notices:#?}");
    for (line, side, gap) in [
        (slip[1], "left", "80.0"),
        (slip[2], "top", "20.0"),
        (slip[3], "right", "80.0"),
        (slip[4], "bottom", "20.0"),
    ] {
        assert!(
            line.contains(&format!("{side} side {gap} units off its solid")),
            "{line}"
        );
    }
    assert!(
        notices.contains(&"slip-fixed: 0 finding(s)".to_string()),
        "{notices:#?}"
    );

    for (strip, speed, paused, steps) in [
        ("time-full", 1, false, "[2, 2, 2, 2]"),
        ("time-quarter", 4, false, "[0, 1, 0, 1]"),
        ("time-paused-f5", 1, true, "[0, 0, 1, 1]"),
    ] {
        let wanted = format!("{strip}: speed 1/{speed}, paused {paused}, steps per frame {steps}");
        assert!(notices.contains(&wanted), "{wanted} in {notices:#?}");
    }
}
