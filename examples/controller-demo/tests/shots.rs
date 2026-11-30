//! Track C's demo on WARP (`DECISIONS.md`, 2026-11-18, "Track C's demo, and lanternfold's
//! reload"): every shot is drawn at its size, and the controller did what each panel shows.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_the_controller_does_what_the_panels_show() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(controller_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, controller_demo::SHOTS);
    for (name, bytes) in &shots {
        let (w, h) = controller_demo::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let find = |prefix: &str| {
        notices
            .iter()
            .find(|n| n.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix} in {notices:#?}"))
            .clone()
    };
    assert_eq!(find("run-jump: "), "run-jump: jumped at 14, landed at 52");
    assert_eq!(
        find("tap-held: "),
        "tap-held: held rose 257.6, tap rose 144.7"
    );
    assert!(find("double: ").contains("double jumped at 26"));
    assert!(find("wall: ").contains("clung at 28, wall jumped at 70"));
    assert!(find("dash: ").contains("dashed at 24"));
    assert!(find("glide: ").starts_with("glide: landed at step None gliding"));
    assert!(find("slide: ").ends_with("1000.0)"), "slid to the floor");
    let preview = find("preview: ");
    assert!(
        preview.contains("Held landed") && preview.contains("Double hit"),
        "{preview}"
    );
    assert!(find("water: ").contains("began at step Some("));
    assert_eq!(
        find("reload: "),
        "reload: the held jump rose 257.6 before and 362.6 after"
    );
    // Track B2, B3 and B5 (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan").
    assert_eq!(
        find("one-way: "),
        "one-way: rose through and stood on it at 840; dropped through to 1000"
    );
    let lift = find("lift: ");
    assert!(
        lift.contains("the rider still riding") && lift.contains("the crate pushed"),
        "{lift}"
    );
    assert!(find("squish: ").contains("the crate squished at step"));
    assert_eq!(
        find("corner: "),
        "corner: off, the head stopped at 760; on, nudged 4 and rose past"
    );
    assert_eq!(
        find("climb: "),
        "climb: off, back on the floor; on, climbed onto the ledge at 730"
    );
    assert_eq!(find("no-cling: "), "no-cling: clung to the plain wall only");
    let slip = find("slippery: ");
    assert!(slip.contains("slower to speed on the ice"), "{slip}");
    assert!(find("hazard: ").contains("touched the thorns from step"));
}
