//! Track H's demo on WARP (`DECISIONS.md`, 2026-11-18, "Track H's demo document"): every shot is
//! drawn at its size, and the kit did what the panels show: the bite landed and took a lantern,
//! the ring reached the nearer beetle before the farther, and the sturdy variant wasn't stunned.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_the_kit_does_what_the_panels_show() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(combat_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, combat_demo::SHOTS);
    for (name, bytes) in &shots {
        let (w, h) = combat_demo::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let bite = notices.iter().find(|n| n.starts_with("bite: ")).unwrap();
    assert!(bite.contains("health 8 quarters"), "{bite}");
    let ring: Vec<&String> = notices
        .iter()
        .filter(|n| n.starts_with("ring: step"))
        .collect();
    assert_eq!(ring.len(), 2, "{notices:#?}");
    assert!(ring[0].contains("creature 0") && ring[1].contains("creature 1"));
    assert!(ring.iter().all(|r| r.ends_with("stunned")));
    let pair: Vec<&String> = notices
        .iter()
        .filter(|n| n.starts_with("pair: step"))
        .collect();
    assert!(pair[0].ends_with("stunned") && pair[1].ends_with("not stunned (its responses)"));
}
