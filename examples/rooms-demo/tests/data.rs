//! Track E's demo data (`DECISIONS.md`, 2026-11-19, "Track E demo"): the hollow is its plan laid
//! out, every room is clean by the lint, the chapter places the rooms by their exits, the broken
//! meadow has the four findings the demo shows, and the walk crosses into the cave's region.

use engine_rooms::{Chapter, Room, chapter_solids, lay_out, lint_room, lint_rooms};
use rooms_demo::{CAMERA_STEPS, CAVE, CHAPTER, HOLLOW, HOLLOW_PLAN, MEADOW};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_hollow_is_its_plan_laid_out() {
    assert_eq!(lay_out(HOLLOW_PLAN).unwrap(), HOLLOW);
}

#[test]
fn every_room_is_clean_and_the_chapter_places_them_by_their_exits() {
    let registry = rooms_demo::registry();
    let rooms: Vec<Room> = [MEADOW, HOLLOW, CAVE]
        .iter()
        .map(|t| Room::read(t).unwrap())
        .collect();
    for r in &rooms {
        assert_eq!(lint_room(r, &registry), [], "{}", r.name.as_str());
    }
    assert_eq!(lint_rooms(&rooms), []);
    let chapter = Chapter::read(CHAPTER, rooms_demo::read_file).unwrap();
    let placed: Vec<(&str, (f64, f64))> = chapter
        .rooms
        .iter()
        .map(|(r, at)| (r.name.as_str(), *at))
        .collect();
    assert_eq!(
        placed,
        [
            ("demo/meadow", (0.0, 0.0)),
            ("demo/hollow", (2400.0, 0.0)),
            ("demo/cave", (4400.0, 0.0)),
        ]
    );
    // The cave's tiles join the chapter's solids: its bump as two slope lines.
    let solids = chapter_solids(&chapter);
    assert_eq!(
        solids.lines().len(),
        4,
        "the meadow's mound, the hollow's slope, the bump's two"
    );
}

#[test]
fn the_broken_meadow_has_the_four_findings_shown() {
    let registry = rooms_demo::registry();
    let broken = Room::read(&rooms_demo::broken_meadow()).unwrap();
    let hollow = Room::read(HOLLOW).unwrap();
    let mut rules: Vec<&str> = lint_room(&broken, &registry)
        .iter()
        .map(|f| f.rule)
        .collect();
    rules.extend(lint_rooms(&[broken, hollow]).iter().map(|f| f.rule));
    rules.sort();
    rules.dedup();
    assert_eq!(
        rules,
        [
            "entity outside the room",
            "exit doesn't match",
            "missing art",
            "overlapping solids"
        ]
    );
}

#[test]
fn the_walk_crosses_the_chapter_and_the_camera_keeps_to_the_cave() {
    let chapter = Chapter::read(CHAPTER, rooms_demo::read_file).unwrap();
    let walked = rooms_demo::walk(&chapter, &chapter_solids(&chapter), CAMERA_STEPS[2] + 1);
    let [meadow, crossing, cave] = CAMERA_STEPS.map(|s| &walked[s]);
    assert!(meadow.feet.0 < 2400.0 && meadow.region.is_none());
    assert!(
        (2200.0..2700.0).contains(&crossing.feet.0),
        "crossing at {:?}",
        crossing.feet
    );
    // In the cave, on its floor (not fallen through the hollow's gap), with its region on and
    // the view's left edge (720 from its centre) inside the cave.
    assert!(
        cave.feet.0 > 4400.0 && cave.feet.1 <= 900.0,
        "{:?}",
        cave.feet
    );
    assert_eq!(cave.region, Some(0));
    assert!(
        cave.view.0 - 720.0 >= 4400.0 - 0.5,
        "view at {:?}",
        cave.view
    );
}
