//! Living Minds, the walkable village, map build 5, second part: the minds and thin walls
//! (decided Nov 15, `DECISIONS.md`, "map build 5, insides": "walking, sight and hearing are
//! blocked by an edge wall, and a doorway is a gap in one"). A walker goes in and out by the
//! door, eyes don't see through a wall, and a walk is measured round it.

use engine_map::Map;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::standing::{Eyes, Ground, Standing};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const YARD: RegionId = RegionId(0);
const COTTAGE: RegionId = RegionId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "yard" }, { "name": "cottage" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Twelve cells by nine of grass, the yard, with a cottage of four by three at cells 4 to 7,
/// rows 3 to 5, marked as its own place, its door in its south side one cell along: from cell 5
/// of row 5 out to cell 5 of row 6, and open.
fn map() -> Map {
    map_with(true)
}

/// The same, its door open or closed.
fn map_with(open: bool) -> Map {
    let open = if open { r#", "open": true"# } else { "" };
    let area: Vec<String> = (0..9)
        .map(|y| {
            (0..12)
                .map(|x| {
                    if (4..8).contains(&x) && (3..6).contains(&y) {
                        'c'
                    } else {
                        'y'
                    }
                })
                .collect()
        })
        .collect();
    let rows = |grid: &[String]| {
        grid.iter()
            .map(|row| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let ground: Vec<String> = (0..9).map(|_| "g".repeat(12)).collect();
    Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "yard", "letter": "y" }}, {{ "name": "cottage", "letter": "c" }} ],
             "area": [{}],
             "things": [ {{ "name": "cottage", "kind": "house", "at": [4, 3], "size": [4, 3],
                           "inside": {{ "door": ["south", 1]{open} }} }} ] }}"#,
        rows(&ground),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn ground() -> Ground {
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    let mut ground = Ground::from_map(&map(), &geography(), eyes).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

fn cell(spot: (f32, f32)) -> (u32, u32) {
    (spot.0 as u32, spot.1 as u32)
}

/// Every step of a way goes between cells with no wall between them.
fn crosses_no_wall(way: &[(f32, f32)]) {
    let map = map();
    for pair in way.windows(2) {
        let (a, b) = (cell(pair[0]), cell(pair[1]));
        if a == b {
            continue;
        }
        // A diagonal step passes neither wall it could slip by.
        let corners = [(b.0, a.1), (a.0, b.1)];
        if a.0 != b.0 && a.1 != b.1 {
            for corner in corners {
                assert!(
                    !map.wall_between(a, corner) && !map.wall_between(corner, b),
                    "{a:?} to {b:?} slips past a wall's end"
                );
            }
        } else {
            assert!(
                !map.wall_between(a, b),
                "{a:?} to {b:?} goes through a wall"
            );
        }
    }
}

#[test]
fn a_cottages_floor_is_walked_and_its_middle_is_no_wall() {
    let ground = ground();
    for (x, y) in [(4, 3), (7, 5), (5, 4)] {
        assert!(ground.walkable(x, y), "{x}, {y}");
    }
    assert_eq!(ground.place_at((5.5, 4.5)), Some(COTTAGE));
}

#[test]
fn a_walker_goes_in_by_the_door() {
    let ground = ground();
    // From the yard north of the cottage, into it: round to the door on the south side.
    let way = ground.path_to((5.5, 1.5), COTTAGE, &[]).unwrap();
    crosses_no_wall(&way);
    assert!(way.iter().any(|&spot| cell(spot) == (5, 6)), "{way:?}");
    assert_eq!(cell(*way.last().unwrap()), (5, 5), "{way:?}");
    // And out of it, from its north-west corner, by the door again.
    let out = ground.path_to((4.5, 3.5), YARD, &[]).unwrap();
    crosses_no_wall(&out);
    assert_eq!(cell(*out.last().unwrap()), (5, 6), "{out:?}");
}

#[test]
fn a_walk_is_measured_round_the_walls() {
    let ground = ground();
    // From just north of the north wall, the walk in goes round the cottage to its door:
    // further than the wall's thickness, which is none.
    let walk = ground.walk_to((5.5, 2.5), COTTAGE).unwrap();
    assert!(walk > 5.0, "{walk}");
    // From the cell outside the door, one step.
    assert!((ground.walk_to((5.5, 6.5), COTTAGE).unwrap() - 1.0).abs() < 1.0e-4);
}

#[test]
fn eyes_do_not_see_through_a_wall_but_do_through_the_door() {
    let ground = ground();
    // From the yard west of the cottage, looking east at its middle: the west wall is between.
    let outside = Standing::new((2.5, 4.5), (1.0, 0.0));
    assert!(!ground.sees(&outside, (5.5, 4.5)));
    // Close by is no help through a wall.
    let beside = Standing::new((3.5, 4.5), (1.0, 0.0));
    assert!(!ground.sees(&beside, (4.5, 4.5)));
    // Looking in by the door, from the south.
    let at_door = Standing::new((5.5, 7.5), (0.0, -1.0));
    assert!(ground.sees(&at_door, (5.5, 4.5)));
    // Inside, everything inside is seen.
    let within = Standing::new((4.5, 4.5), (1.0, 0.0));
    assert!(ground.sees(&within, (7.5, 4.5)));
    // From inside, the yard beyond the east wall is not.
    assert!(!ground.sees(&within, (9.5, 4.5)));
}

/// Hearing goes by the same test of what stands between (`hear`, its `through_walls` reach
/// where something does): a wall is between, and the doorway isn't.
#[test]
fn a_wall_stands_between_for_hearing_and_the_doorway_does_not() {
    let ground = ground();
    assert!(!ground.clear_between((2.5, 4.5), (5.5, 4.5)));
    assert!(!ground.clear_between((5.5, 1.5), (5.5, 4.5)));
    assert!(ground.clear_between((5.5, 8.5), (5.5, 4.5)));
    assert!(ground.clear_between((4.5, 3.5), (7.5, 5.5)));
}

// --- an open or a closed door (decided Nov 15, `DECISIONS.md`, "what opens and shuts a door":
// a closed one can't be seen through and is heard through as a wall; an open one is a gap) ---

fn ground_shut() -> Ground {
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    Ground::from_map(&map_with(false), &geography(), eyes).unwrap()
}

#[test]
fn a_closed_door_is_not_seen_through_and_an_opened_one_is() {
    let mut ground = ground_shut();
    assert_eq!(ground.door_open("cottage"), Some(false));
    let at_door = Standing::new((5.5, 7.5), (0.0, -1.0));
    assert!(!ground.sees(&at_door, (5.5, 4.5)));
    assert!(!ground.clear_between((5.5, 8.5), (5.5, 4.5)));
    // Seen right up to the door itself, from outside.
    assert!(ground.sees(&at_door, (5.5, 6.5)));
    // Opened, the doorway is a gap again.
    assert!(ground.set_door_open("cottage", true));
    assert_eq!(ground.door_open("cottage"), Some(true));
    assert!(ground.sees(&at_door, (5.5, 4.5)));
    assert!(ground.clear_between((5.5, 8.5), (5.5, 4.5)));
    // Only a building with a door has one.
    assert!(!ground.set_door_open("no such house", true));
    assert_eq!(ground.door_open("no such house"), None);
}

#[test]
fn a_closed_door_is_still_walked_through() {
    // Going through a closed door opens it on the way (the act comes with the next part); the
    // way itself is the same.
    let shut = ground_shut().path_to((5.5, 1.5), COTTAGE, &[]).unwrap();
    assert_eq!(shut, ground().path_to((5.5, 1.5), COTTAGE, &[]).unwrap());
}

// --- within reach is not across a wall (map build 5; mine, within "walk up to them first") ---

#[test]
fn one_on_the_far_side_of_a_wall_is_not_within_reach() {
    let ground = ground();
    // Bob inside by the west wall; Ada just outside it, and Cid outside its north-west corner.
    let bob = ground.footprint((4.5, 4.5));
    assert!(!ground.within_reach((3.5, 4.5), bob));
    assert!(!ground.within_reach((3.5, 2.5), ground.footprint((4.5, 3.5))));
    // Inside beside him, he is.
    assert!(ground.within_reach((5.5, 4.5), bob));
    assert!(ground.within_reach((5.5, 3.5), bob));
    // To walk up to him from outside, Ada goes in by the door.
    let way = ground.path_beside((3.5, 4.5), bob, &[]).unwrap();
    crosses_no_wall(&way);
    let &(x, y) = way.last().unwrap();
    assert_eq!(ground.place_at((x, y)), Some(COTTAGE), "{way:?}");
    assert!(ground.within_reach((x, y), bob));
    // A closed door doesn't put one out of reach: the door itself can be reached from outside.
    let shut = ground_shut();
    assert!(shut.within_reach((5.5, 6.5), shut.footprint((5.5, 5.5))));
}
