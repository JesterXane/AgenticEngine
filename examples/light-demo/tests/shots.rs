//! Track O's demo on WARP (`DECISIONS.md`, 2026-11-18, "Track O's demo document"): every shot is
//! drawn at its size, and the folds stand where lanternfold's rule says (a full lantern raises
//! the two nearer folds, a spent one only the nearest).

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_the_folds_stand_as_the_query_says() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(light_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, light_demo::SHOTS);
    let (w, h) = light_demo::SIZE;
    for (name, bytes) in &shots {
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let folds = |which: &str| -> Vec<bool> {
        notices
            .iter()
            .filter(|n| n.starts_with(&format!("folds {which}: ")))
            .map(|n| n.ends_with("standing"))
            .collect()
    };
    assert_eq!(folds("full"), [true, true, false], "{notices:#?}");
    assert_eq!(folds("spent"), [true, false, false], "{notices:#?}");
    let dots = notices.iter().filter(|n| n.starts_with("query: ")).count();
    assert_eq!(dots, 60);
}
