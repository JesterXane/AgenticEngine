//! Track B2b, one-way platforms in room files (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5"
//! and "the plan"): `one_way = true` on a `[[solid]]`, and `=` in a tile row for a one-way tile,
//! loaded as one-way solids and written back.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidRef};
use engine_rooms::{Room, TILE_CHARS, solids, write_room};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ROOM: &str = r#"
[room]
name = "c/one-way"
chapter = "c"
size = [400, 300]

[[solid]]
box = [0, 280, 400, 20]

[[solid]]
box = [0, 100, 100, 10]
one_way = true

[tiles]
origin = [200, 0]
tile = [20, 20]
rows = ["..", "..", "..", "..", "..", "=#"]
"#;

#[test]
fn one_way_solids_and_tiles_are_read() {
    let room = Room::read(ROOM).unwrap();
    assert!(!room.solids[0].one_way && room.solids[1].one_way);
    assert!(TILE_CHARS.contains('='));
    let s = solids(&room, (0, 0));
    let tiles = s.tiles().unwrap();
    assert!(tiles.is_one_way(0, 5) && tiles.is_solid(0, 5));
    assert!(!tiles.is_one_way(1, 5) && tiles.is_solid(1, 5));
    // The box: a fall stops on it, a rise passes it.
    let mut a = Actor::new(IVec2::new(40, 40), IVec2::new(10, 20), 1, u32::MAX);
    assert_eq!(
        a.move_y(100.0, &s).map(|h| h.solid),
        Some(SolidRef::Box(engine_physics::SolidId(1)))
    );
    let mut a = Actor::new(IVec2::new(40, 150), IVec2::new(10, 20), 1, u32::MAX);
    assert!(a.move_y(-100.0, &s).is_none());
    // The tile: likewise.
    let mut a = Actor::new(IVec2::new(205, 20), IVec2::new(10, 20), 1, u32::MAX);
    assert_eq!(
        a.move_y(200.0, &s).map(|h| h.solid),
        Some(SolidRef::Tile { row: 5, col: 0 })
    );
    let _ = Aabb::new(IVec2::new(0, 0), IVec2::new(1, 1));
}

#[test]
fn a_one_way_solid_is_written_back() {
    let room = Room::read(ROOM).unwrap();
    let again = Room::read(&write_room(&room)).unwrap();
    assert!(again.solids[1].one_way && !again.solids[0].one_way);
}

#[test]
fn one_way_must_be_true_or_false() {
    let bad = ROOM.replace("one_way = true", "one_way = 1");
    let e = Room::read(&bad).unwrap_err();
    assert!(e.contains("one_way"), "{e}");
}

#[test]
fn a_chapters_solids_keep_one_way() {
    let room = Room::read(ROOM).unwrap();
    let chapter = engine_rooms::Chapter {
        name: "c".into(),
        rooms: vec![(room, (1000.0, 0.0))],
    };
    let s = engine_rooms::chapter_solids(&chapter);
    // The one-way box, offset 1000: a rise passes it, a fall stops on it.
    let mut a = Actor::new(IVec2::new(1040, 150), IVec2::new(10, 20), 1, u32::MAX);
    assert!(a.move_y(-100.0, &s).is_none());
    let mut a = Actor::new(IVec2::new(1040, 40), IVec2::new(10, 20), 1, u32::MAX);
    assert!(a.move_y(100.0, &s).is_some());
    assert_eq!(a.pos.y + 20, 100);
    // The `=` tile (x 1200 to 1220, y 100 to 120): a rise passes; the `#` beside it stops one.
    let mut a = Actor::new(IVec2::new(1205, 130), IVec2::new(10, 20), 1, u32::MAX);
    assert!(a.move_y(-100.0, &s).is_none());
    let mut a = Actor::new(IVec2::new(1225, 130), IVec2::new(10, 20), 1, u32::MAX);
    assert!(a.move_y(-100.0, &s).is_some());
}
