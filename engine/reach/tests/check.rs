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
    // A full double jump, held: accepted held-only.
    let r = room(
        mid(),
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"double-jump\"]\nheld = true\n",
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
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"double-jump\"]\nheld = true\n",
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
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = []\nwith = [\"dash\"]\nheld = true\n",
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
held = true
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

// ---- Track D step 3 (`DECISIONS.md`, 2026-11-19, "Track D step 3, lanternfold's checks"). ----

use engine_reach::Pieces;

/// A door from the floor to a ceiling at x 1720 (between the floor's area and the ledge), shut
/// unless the game's "flare" is held.
struct Door {
    room: Room,
}

impl Pieces for Door {
    fn knows(&self, name: &str) -> bool {
        name == "flare"
    }

    fn solids(&self, moves: &[String]) -> Solids {
        let mut room = self.room.clone();
        if !moves.iter().any(|m| m == "flare") {
            // Sealed from the floor to a ceiling over the room, as lanternfold's door is since Nov 17:
            // its controller climbs one wall face without limit by wall jumps, so a door with open
            // sky above it is climbed over (a real break).
            for rect in [(1720, 0, 70, 1000), (-40, -40, 3080, 40)] {
                room.solids.push(engine_rooms::Solid {
                    rect,
                    layer: 1,
                    one_way: false,
                    line: 0,
                });
            }
        }
        solids(&room, (0, 0))
    }
}

#[test]
fn a_game_move_opens_its_pieces() {
    let ways = "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"flare\"]\nwith = [\"double-jump\", \"wall-jump\"]\nheld = true\n";
    // A ledge a jump reaches, past the door: only the flare opens the way.
    let door = Door {
        room: room(200, ways),
    };
    let found = check_room(&door.room, &door, &tuning(), (56.0, 120.0), 6_000_000);
    assert_eq!(found, [], "{found:#?}");
    // A door 300 tall in open sky (the try-out's before Nov 17): passed over without the flare.
    struct Low(Room);
    impl Pieces for Low {
        fn knows(&self, name: &str) -> bool {
            name == "flare"
        }
        fn solids(&self, moves: &[String]) -> Solids {
            let mut room = self.0.clone();
            if !moves.iter().any(|m| m == "flare") {
                room.solids.push(engine_rooms::Solid {
                    rect: (1720, 700, 70, 300),
                    layer: 1,
                    one_way: false,
                    line: 0,
                });
            }
            solids(&room, (0, 0))
        }
    }
    let low = Low(room(200, ways));
    let found = check_room(&low.0, &low, &tuning(), (56.0, 120.0), 6_000_000);
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::Break { without, .. } if without == "flare")),
        "{found:#?}"
    );
}

/// lanternfold's tuning before Nov 17: a released jump cut at once to 0.3 of its speed.
fn before_nov_17() -> Tuning {
    read_tuning(
        &include_str!("../../platformer/tests/data/movement.toml")
            .replace("jump_cut = 0.4", "jump_cut = 0.3")
            .replace("tap_time = 0.11", "tap_time = 0.0"),
    )
    .unwrap()
}

#[test]
fn a_step_only_a_held_jump_clears_is_reported_held_only() {
    let ways = "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = []\n";
    // The first paper step before Nov 17: 150 high.
    let r = room(150, ways);
    let s = solids(&r, (0, 0));
    let found = check_room(&r, &s, &before_nov_17(), (56.0, 120.0), 6_000_000);
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::HeldOnly { line: 34, .. })),
        "{found:#?}"
    );
    // Today's tuning and step (lowered to 120 by the same fix): a tap clears it.
    let r = room(120, ways);
    let found = check_room(&r, &solids(&r, (0, 0)), &tuning(), (56.0, 120.0), 6_000_000);
    assert_eq!(found, [], "{found:#?}");
    // Accepted held-only: not reported.
    let r = room(150, &format!("{ways}held = true\n"));
    let found = check_room(
        &r,
        &solids(&r, (0, 0)),
        &before_nov_17(),
        (56.0, 120.0),
        6_000_000,
    );
    assert_eq!(found, [], "{found:#?}");
}

#[test]
fn an_area_inside_a_solid_has_no_start() {
    // An area drawn inside the ledge's block: no body can begin there.
    let mut r = room(
        400,
        "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = []\nheld = true\n",
    );
    r.areas[0].rect = (1850.0, 700.0, 300.0, 250.0);
    let found = run(&r);
    assert!(
        found
            .iter()
            .any(|p| matches!(p, Problem::NoStart { area, .. } if area == "floor")),
        "{found:#?}"
    );
}

#[test]
fn a_search_that_doesnt_run_leaves_its_budget_to_the_next() {
    let way = "[[way]]\nfrom = \"floor\"\nto = \"ledge\"\nneeds = [\"double-jump\"]\nheld = true\n";
    // The smallest of these budgets the double jump's way needs alone.
    let alone = room(mid(), way);
    let s = solids(&alone, (0, 0));
    let enough = [100_000_u64, 200_000, 400_000, 800_000, 1_600_000, 3_200_000]
        .into_iter()
        .find(|&b| {
            !check_room(&alone, &s, &tuning(), (56.0, 120.0), b)
                .iter()
                .any(|p| matches!(p, Problem::Capped { .. }))
        })
        .unwrap();
    // A way before it from an area inside the ledge's block: its searches never run. Split evenly,
    // its two would take 2/5 of the budget; pooled, the double jump's way keeps all of it.
    let mut r = alone.clone();
    r.areas.push(engine_rooms::Area {
        name: "inside".into(),
        rect: (1850.0, 700.0, 300.0, 250.0),
        line: 0,
    });
    r.ways.insert(
        0,
        engine_rooms::Way {
            from: "inside".into(),
            to: engine_rooms::WayEnd::Area("ledge".into()),
            needs: Vec::new(),
            with: Vec::new(),
            held: true,
            line: 0,
        },
    );
    let found = check_room(&r, &s, &tuning(), (56.0, 120.0), enough);
    assert!(
        !found.iter().any(|p| matches!(p, Problem::Capped { .. })),
        "{found:#?}"
    );
}
