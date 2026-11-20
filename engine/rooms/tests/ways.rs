//! Track D step 2, areas and ways (`DECISIONS.md`, 2026-11-19, "Track D's crate, gates and steps"
//! and "Track D step 2, areas and ways"): a room's named areas and the ways between them, each
//! with the moves it needs and the moves held by then; read, checked by the lint, written back.

use engine_assets::{Registry, Texture};
use engine_rooms::{Room, WayEnd, lint_room, write_room};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ROOM: &str = r#"[room]
name = "demo/glade"
chapter = "demo"
size = [3000, 1080]

[[area]]
name = "start"
box = [0, 600, 900, 400]

[[area]]
name = "ledge"
box = [1800, 300, 600, 400]

[[way]]
from = "start"
to = "ledge"
needs = ["double-jump"]
with = ["dash"]

[[way]]
from = "ledge"
to = "exit:demo/hollow"
needs = []
held = true

[[exit]]
to = "demo/hollow"
edge = "right"
span = [300, 700]
"#;

fn art() -> Registry<Texture> {
    engine_assets::RegistryBuilder::new().finish()
}

#[test]
fn areas_and_ways_are_read() {
    let r = Room::read(ROOM).unwrap();
    let names: Vec<&str> = r.areas.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["start", "ledge"]);
    assert_eq!(r.areas[1].rect, (1800.0, 300.0, 600.0, 400.0));
    assert_eq!(r.ways[0].from, "start");
    assert_eq!(r.ways[0].to, WayEnd::Area("ledge".into()));
    assert_eq!(r.ways[0].needs, ["double-jump"]);
    assert_eq!(r.ways[0].with, ["dash"]);
    assert_eq!(r.ways[1].to, WayEnd::Exit("demo/hollow".into()));
    assert!(r.ways[1].needs.is_empty() && r.ways[1].with.is_empty());
    // A way only a held jump crosses, accepted (track D step 3).
    assert!(!r.ways[0].held && r.ways[1].held);
    assert_eq!(lint_room(&r, &art()), []);
}

#[test]
fn bad_ways_are_refused_at_their_line() {
    let e = Room::read(&ROOM.replace("held = true", "held = 1")).unwrap_err();
    assert!(e.contains("line 24") && e.contains("held"), "{e}");
    let e = Room::read(&ROOM.replace("needs = []", "needs = [3]")).unwrap_err();
    assert!(e.contains("line 23") && e.contains("needs"), "{e}");
    let e = Room::read(&ROOM.replace("to = \"ledge\"\n", "")).unwrap_err();
    assert!(e.contains("`to`"), "{e}");
    let e =
        Room::read(&ROOM.replace("to = \"exit:demo/hollow\"", "to = \"exit:Hollow\"")).unwrap_err();
    assert!(e.contains("line 22") && e.contains("Hollow"), "{e}");
}

#[test]
fn the_lint_finds_ways_to_nowhere() {
    let r = Room::read(
        &ROOM
            .replace("to = \"ledge\"", "to = \"ledg\"")
            .replace("from = \"ledge\"", "from = \"top\"")
            .replace("to = \"exit:demo/hollow\"", "to = \"exit:demo/cave\""),
    )
    .unwrap();
    let found = lint_room(&r, &art());
    let rules: Vec<(&str, usize)> = found.iter().map(|f| (f.rule, f.line)).collect();
    assert_eq!(
        rules,
        [
            ("unknown area", 14),
            ("unknown area", 20),
            ("unknown exit", 20)
        ],
        "{found:#?}"
    );
    assert!(found[0].message.contains("ledg") && found[0].message.contains("ledge"));
}

#[test]
fn areas_and_ways_are_written_back() {
    let r = Room::read(ROOM).unwrap();
    let again = Room::read(&write_room(&r)).unwrap();
    assert_eq!(again.areas.len(), 2);
    assert_eq!(
        (again.areas[1].name.as_str(), again.areas[1].rect),
        ("ledge", r.areas[1].rect)
    );
    let ways = |r: &Room| {
        r.ways
            .iter()
            .map(|w| {
                (
                    w.from.clone(),
                    w.to.clone(),
                    w.needs.clone(),
                    w.with.clone(),
                    w.held,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ways(&again), ways(&r));
}
