//! Track I's navigation demo on WARP (`DECISIONS.md`, 2026-11-18, "Track I's navigation demo"):
//! every shot is drawn at its size, and the graph and creatures did what the panels show. Nothing
//! reaches the high shelf; the goer reaches the ledge in two jumps; the chaser catches the walker
//! on the far ground; the runner flees to the far ground; the flyer crosses by its zone; the
//! climber goes up the tower's face.

#![cfg(not(target_arch = "wasm32"))]

use engine_testkit::pixels::{Rasterizer, block_on, gpu};

#[test]
fn every_shot_is_drawn_and_the_creatures_do_what_the_panels_show() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut shots = Vec::new();
    let mut notices = Vec::new();
    block_on(nav_demo::shots(
        &gpu,
        |name, rgba| {
            shots.push((name, rgba.len()));
            Ok(())
        },
        |n| notices.push(n),
    ))
    .unwrap();
    let names: Vec<&str> = shots.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, nav_demo::SHOTS);
    for (name, bytes) in &shots {
        let (w, h) = nav_demo::size_of(name);
        assert_eq!(*bytes, (w * h * 4) as usize, "{name}");
    }
    let find = |prefix: &str| {
        notices
            .iter()
            .find(|n| n.starts_with(prefix))
            .unwrap_or_else(|| panic!("no {prefix} in {notices:#?}"))
            .clone()
    };
    assert!(find("graph: ").contains("links onto shelf F: 0"));
    let goto = find("goto: ");
    assert!(goto.contains("390.0)"), "on the ledge: {goto}");
    let chase = find("chase: ");
    assert!(chase.contains("caught up"), "{chase}");
    assert!(find("chase: closing").contains("on D"));
    let flee = find("flee: ");
    assert!(flee.contains("at (9"), "on D's middle, x 930: {flee}");
    assert_eq!(find("flyer: "), "flyer: path legs [Fly, Fly]");
    assert!(find("climber: ").starts_with("climber: path legs [Cling, Cling"));
}
