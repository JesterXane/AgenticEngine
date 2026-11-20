//! Track D step 2, the reports (`DECISIONS.md`, 2026-11-19, "Track D step 2, areas and ways"): each
//! way of a room proved crossable with what it needs and what is held by then (else a softlock),
//! and not crossable without any one need (else a sequence break); reach out of the room's bounds
//! other than through an exit; and moves the controller doesn't know.

use engine_physics::Solids;
use engine_platformer::{Tuning, reach, read_tuning};
use engine_reach::{Problem, check_room, check_room_bounds};
use engine_rooms::{Room, solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn tuning() -> Tuning {
    read_tuning(include_str!("../../platformer/tests/data/movement.toml")).unwrap()
}

/// A room 3000 by 1200: a floor at y 1000, walls at both ends (the right one open from y 500 to
/// 800 above a ledge for the exit), and a ledge `rise` above the floor from x 1800 to 2400. The
/// areas: the floor's left part, and the ledge's top; the ways given.
fn room(rise: i32, ways: &str) -> Room {
    let top = 1000 - rise;
    Room::read(&format!(
        r#"[room]
name = "test/ledge"
chapter = "test"
size = [3000, 1200]

[[solid]]
box = [0, 1000, 3000, 200]

[[solid]]
box = [-40, -400, 40, 1600]

[[solid]]
box = [3000, -400, 40, 900]

[[solid]]
box = [3000, 800, 40, 400]

[[solid]]
box = [1800, {top}, 600, {rise}]

[[area]]
name = "floor"
box = [0, 700, 1700, 300]

[[area]]
name = "ledge"
box = [1800, {}, 600, 300]

[[exit]]
to = "test/next"
edge = "right"
span = [500, 800]

{ways}"#,
        top - 300
    ))
    .unwrap()
}

fn run(room: &Room) -> Vec<Problem> {
    let s: Solids = solids(room, (0, 0));
    check_room(room, &s, &tuning(), (56.0, 120.0), 6_000_000)
}

/// A rise between a jump's and a double jump's.
fn mid() -> i32 {
    let r = reach(&tuning());
    ((r.jump + r.double_jump) / 2.0) as i32
}

#[test]
fn a_way_that_needs_what_it_says_is_clean() {
    let r = room(
        mid(),
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"double-jump\"]\n",
    );
    assert_eq!(run(&r), []);
}

#[test]
fn a_way_its_needs_cant_cross_is_a_softlock() {
    let r = room(
        mid(),
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = []\n",
    );
    let found = run(&r);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        matches!(found[0], Problem::Softlock { line: 34, .. }),
        "{found:#?}"
    );
}

#[test]
fn a_way_crossable_without_a_need_is_a_sequence_break() {
    // A ledge a plain jump reaches, said to need the double jump.
    let low = (reach(&tuning()).jump * 0.6) as i32;
    let r = room(
        low,
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"double-jump\"]\n",
    );
    let found = run(&r);
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::Break { without, .. } if without == "double-jump")),
        "{found:#?}"
    );
    // Held already by then, the dash doesn't count against it, but still doesn't make it need less.
    let r = room(
        low,
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = []\nwith = [\"dash\"]\n",
    );
    assert_eq!(run(&r), []);
}

#[test]
fn an_exit_is_reached_through_its_span() {
    // From the ledge (its top at 1000 − rise), out through the gap in the right wall.
    let rise = 400;
    let r = room(
        rise,
        "[[way]]\nfrom = \"ledge\"\nto = \"exit:test/next\"\nneeds = []\n",
    );
    let found = run(&r);
    assert!(
        !found.iter().any(|p| matches!(p, Problem::Softlock { .. })),
        "{found:#?}"
    );
}

#[test]
fn leaving_the_room_but_by_an_exit_is_reported() {
    // Bounds whose top is at y 700, 300 above the floor: a jump's top leaves them; the gap in the
    // right wall is the exit, and leaving by it isn't reported.
    let r = room(
        400,
        "[[way]]
from = \"floor\"
to = \"ledge\"
needs = [\"double-jump\"]
",
    );
    let found = check_room_bounds(
        &r,
        &solids(&r, (0, 0)),
        &tuning(),
        (56.0, 120.0),
        (0.0, 700.0, 3000.0, 500.0),
        6_000_000,
    );
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::Escape { at, .. } if at.1 < 700.0)),
        "{found:#?}"
    );
    assert!(
        !found.iter().any(
            |p| matches!(p, Problem::Escape { at, .. } if at.0 >= 3000.0 && (500.0..=800.0).contains(&at.1))
        ),
        "leaving by the exit isn't reported: {found:#?}"
    );
}

#[test]
fn a_move_the_controller_doesnt_know_is_reported() {
    let r = room(
        mid(),
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"fly\"]\n",
    );
    let found = run(&r);
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::UnknownMove { name, .. } if name == "fly")),
        "{found:#?}"
    );
}
