//! A game's map as data (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15, "map
//! build 2, the map as data" and "named places as areas"): what each cell's ground is, which
//! named place a cell belongs to, and the things that stand on the map.

use engine_map::{Area, Ground, Map, MapError, Thing};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A little map: grass with a path across it and a pond, a mill's yard marked in one corner,
/// and a stall standing on the path's north side.
const SMALL: &str = r#"{
  "tile": 32,
  "grounds": [
    { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
    { "name": "path", "letter": "p", "walk": true, "rank": 1 },
    { "name": "water", "letter": "w", "walk": false, "rank": 2 }
  ],
  "ground": [
    "gggggg",
    "pppppp",
    "ggwwgg",
    "ggwwgg"
  ],
  "areas": [ { "name": "mill", "letter": "m" } ],
  "area": [
    "....mm",
    "....mm",
    "......",
    "......"
  ],
  "things": [
    { "name": "bakery", "kind": "stall", "at": [1, 0], "size": [2, 1] },
    { "name": "bench", "kind": "seat", "at": [4, 3], "solid": false }
  ]
}"#;

fn small() -> Map {
    Map::parse(SMALL).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn has(errors: &[MapError], path: &str) -> bool {
    errors.iter().any(|error| error.path == path)
}

const GRASS: u8 = 0;
const PATH: u8 = 1;
const WATER: u8 = 2;
const MILL: u8 = 0;

// --- reading ---

#[test]
fn a_map_says_what_each_cell_is() {
    let map = small();
    assert_eq!((map.cols(), map.rows(), map.tile()), (6, 4, 32));
    assert_eq!(map.grounds().len(), 3);
    assert_eq!(map.grounds()[usize::from(PATH)].name, "path");
    assert_eq!(map.ground_at(0, 0), Some(GRASS));
    assert_eq!(map.ground_at(3, 1), Some(PATH));
    assert_eq!(map.ground_at(2, 2), Some(WATER));
    assert_eq!(map.ground_at(6, 0), None, "off the map");
    assert_eq!(map.ground_at(0, 4), None);
}

#[test]
fn a_map_says_which_named_place_a_cell_belongs_to() {
    let map = small();
    assert_eq!(
        map.areas(),
        [Area {
            name: "mill".into(),
            letter: 'm'
        }]
    );
    assert_eq!(map.area_at(4, 0), Some(MILL));
    assert_eq!(map.area_at(5, 1), Some(MILL));
    // Ground between places belongs to none.
    assert_eq!(map.area_at(0, 0), None);
    assert_eq!(map.area_at(4, 2), None);
    assert_eq!(map.area_at(9, 9), None);
    assert_eq!(map.area_named("mill"), Some(MILL));
    assert_eq!(map.area_named("market"), None);
    // A map with no named places reads, and nowhere has a name.
    let plain = Map::parse(
        r#"{ "tile": 32, "grounds": [ { "name": "grass", "letter": "g", "walk": true, "rank": 0 } ],
             "ground": ["gg"] }"#,
    )
    .unwrap();
    assert!(plain.areas().is_empty() && plain.things().is_empty());
    assert_eq!(plain.area_at(0, 0), None);
}

#[test]
fn a_map_says_what_stands_where() {
    let map = small();
    assert_eq!(
        map.things()[0],
        Thing {
            name: "bakery".into(),
            kind: "stall".into(),
            at: (1, 0),
            size: (2, 1),
            solid: true,
            inside: None,
            inside_map: None,
        }
    );
    // A thing is one cell and solid unless it says otherwise.
    assert_eq!(map.things()[1].size, (1, 1));
    assert!(!map.things()[1].solid);
    assert_eq!(map.thing_at(1, 0), Some(0));
    assert_eq!(map.thing_at(2, 0), Some(0), "the stall's second cell");
    assert_eq!(map.thing_at(3, 0), None);
    assert_eq!(map.thing_at(4, 3), Some(1));
    assert_eq!(map.thing_named("bench"), Some(1));
}

#[test]
fn everything_open_walks_and_water_and_solid_things_do_not() {
    let map = small();
    assert!(map.walkable(0, 0), "grass");
    assert!(map.walkable(3, 1), "path");
    assert!(!map.walkable(2, 2), "water");
    assert!(
        !map.walkable(1, 0) && !map.walkable(2, 0),
        "under the stall"
    );
    assert!(map.walkable(4, 3), "a bench is not solid");
    assert!(!map.walkable(6, 0) && !map.walkable(0, 4), "off the map");
}

// --- problems ---

#[test]
fn every_problem_in_a_map_is_reported() {
    let bad = r#"{
      "tile": 0,
      "grounds": [
        { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
        { "name": "grass", "letter": "gg", "walk": 1, "rank": 300, "wet": true },
        { "name": "path", "letter": "g", "walk": true, "rank": 1 }
      ],
      "ground": ["gg", "g", "gx"],
      "areas": [ { "name": "mill", "letter": "." } ],
      "area": ["mm"],
      "things": [
        { "name": "a", "kind": "stall", "at": [5, 0] },
        { "name": "b", "kind": "", "at": [0, 0], "size": [0, 1] }
      ],
      "weather": "fine"
    }"#;
    let errors = Map::parse(bad).unwrap_err();
    for path in [
        "tile",
        "grounds[1].name",
        "grounds[1].letter",
        "grounds[1].walk",
        "grounds[1].rank",
        "grounds[1].wet",
        "grounds[2].letter",
        "ground[1]",
        "ground[2]",
        "areas[0].letter",
        // The row uses a letter no place has, the place above being refused.
        "area[0]",
        "things[1].kind",
        "things[1].size",
        "weather",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    // Rows of places that don't match the map's rows are a problem at the section.
    let short = SMALL.replace(
        "    \"....mm\",
    \"....mm\",
",
        "    \"....mm\",
",
    );
    let errors = Map::parse(&short).unwrap_err();
    assert!(has(&errors, "area"), "{errors:#?}");
    // A thing off the map is a problem at its place (the map above has no size to go by).
    let far = SMALL.replace("\"at\": [4, 3]", "\"at\": [6, 0]");
    let errors = Map::parse(&far).unwrap_err();
    assert!(has(&errors, "things[1].at"), "{errors:#?}");
    // What isn't JSON is one problem, at the document.
    let errors = Map::parse("{").unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(has(&errors, ""), "{errors:#?}");
    // And the parts a map can't do without.
    let errors = Map::parse("{}").unwrap_err();
    for path in ["tile", "grounds", "ground"] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
}

#[test]
fn things_may_not_share_a_name_or_stand_in_each_other() {
    let two = SMALL.replace(
        r#"{ "name": "bench", "kind": "seat", "at": [4, 3], "solid": false }"#,
        r#"{ "name": "bakery", "kind": "seat", "at": [4, 3] },
           { "name": "cart", "kind": "cart", "at": [2, 0] }"#,
    );
    let errors = Map::parse(&two).unwrap_err();
    assert!(has(&errors, "things[1].name"), "{errors:#?}");
    assert!(
        has(&errors, "things[2].at"),
        "it stands in the stall: {errors:#?}"
    );
}

// --- writing ---

#[test]
fn a_map_written_out_reads_back_the_same() {
    let map = small();
    let text = map.to_text();
    assert_eq!(Map::parse(&text).unwrap(), map);
    // The same map writes the same text, with a row of ground a line.
    assert_eq!(map.to_text(), text);
    assert!(text.contains("\"gggggg\",\n"), "{text}");
    assert!(text.contains("\"....mm\",\n"), "{text}");
}

// --- changing ---

#[test]
fn a_map_can_be_changed_cell_by_cell() {
    let mut map = small();
    assert!(map.set_ground(0, 0, WATER));
    assert_eq!(map.ground_at(0, 0), Some(WATER));
    assert!(!map.walkable(0, 0));
    assert!(!map.set_ground(0, 0, 9), "no such ground");
    assert!(!map.set_ground(6, 0, GRASS), "off the map");
    // A cell joins a named place, or leaves it.
    assert!(map.set_area(0, 3, Some(MILL)));
    assert_eq!(map.area_at(0, 3), Some(MILL));
    assert!(map.set_area(4, 0, None));
    assert_eq!(map.area_at(4, 0), None);
    assert!(!map.set_area(0, 0, Some(4)), "no such place");
    // A new named place takes the next number.
    assert_eq!(map.add_area("market", 'k'), Ok(1));
    assert!(map.add_area("mill", 'x').is_err(), "the name is taken");
    assert!(map.add_area("green", 'k').is_err(), "the letter is taken");
    assert!(
        map.add_area("green", '.').is_err(),
        "a full stop is no place"
    );
    assert!(map.set_area(0, 0, Some(1)));
    // Changed, it still writes out and reads back the same.
    assert_eq!(Map::parse(&map.to_text()).unwrap(), map);
}

#[test]
fn things_can_be_put_down_moved_and_taken_away() {
    let mut map = small();
    let well = Thing {
        name: "well".into(),
        kind: "well".into(),
        at: (5, 3),
        size: (1, 1),
        solid: true,
        inside: None,
        inside_map: None,
    };
    assert_eq!(map.add_thing(well.clone()), Ok(2));
    assert!(!map.walkable(5, 3));
    // Refused: the name taken, off the map, or standing in another solid thing.
    assert!(map.add_thing(well.clone()).is_err());
    assert!(
        map.add_thing(Thing {
            name: "far".into(),
            at: (6, 0),
            ..well.clone()
        })
        .is_err()
    );
    assert!(
        map.add_thing(Thing {
            name: "in".into(),
            at: (2, 0),
            ..well.clone()
        })
        .is_err()
    );
    // Something that isn't solid may share a cell.
    let mat = Thing {
        name: "mat".into(),
        solid: false,
        ..well.clone()
    };
    assert_eq!(map.add_thing(mat), Ok(3));
    // Moved, the cell it left is free and the new one taken.
    assert!(map.move_thing(2, (0, 3)));
    assert!(map.walkable(5, 3) && !map.walkable(0, 3));
    assert!(!map.move_thing(2, (1, 0)), "into the stall");
    assert_eq!(map.things()[2].at, (0, 3));
    // Taken away, the things after it close up.
    assert_eq!(
        map.remove_thing(0).map(|thing| thing.name),
        Some("bakery".into())
    );
    assert!(map.walkable(1, 0));
    assert_eq!(map.thing_named("well"), Some(1));
    assert_eq!(map.remove_thing(9), None);
}

// --- a new map, and a big one ---

#[test]
fn a_new_map_is_all_its_first_ground() {
    let grounds = vec![
        Ground {
            name: "grass".into(),
            letter: 'g',
            walk: true,
            rank: 0,
            see_through: true,
        },
        Ground {
            name: "water".into(),
            letter: 'w',
            walk: false,
            rank: 1,
            see_through: true,
        },
    ];
    let map = Map::new(256, 192, 32, grounds).unwrap();
    assert_eq!((map.cols(), map.rows()), (256, 192));
    assert_eq!(map.ground_at(255, 191), Some(0));
    assert!(map.walkable(128, 96));
    // The showcase's size writes out and reads back.
    let text = map.to_text();
    assert_eq!(Map::parse(&text).unwrap(), map);
    // A map needs a ground, a size, and letters that differ.
    assert!(Map::new(4, 4, 32, Vec::new()).is_err());
    assert!(Map::new(0, 4, 32, map.grounds().to_vec()).is_err());
    assert!(Map::new(4, 4, 0, map.grounds().to_vec()).is_err());
    let same = vec![
        Ground {
            name: "a".into(),
            letter: 'g',
            walk: true,
            rank: 0,
            see_through: true,
        },
        Ground {
            name: "b".into(),
            letter: 'g',
            walk: true,
            rank: 0,
            see_through: true,
        },
    ];
    assert!(Map::new(4, 4, 32, same).is_err());
}

// --- what the eyes can't pass ---

/// Trees block sight (decided Nov 15, `DECISIONS.md`, "trees block sight"): a ground may say it
/// can't be seen through. It can be seen through unless it says so.
#[test]
fn a_ground_may_say_it_cannot_be_seen_through() {
    let text = r#"{ "tile": 32,
      "grounds": [
        { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
        { "name": "trees", "letter": "t", "walk": false, "rank": 1, "see_through": false },
        { "name": "reeds", "letter": "r", "walk": false, "rank": 2, "see_through": true }
      ],
      "ground": ["gtr", "ggg"],
      "things": [ { "name": "shed", "kind": "house", "at": [0, 1] },
                  { "name": "mat", "kind": "mat", "at": [1, 1], "solid": false } ] }"#;
    let map = Map::parse(text).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert!(map.grounds()[0].see_through);
    assert!(!map.grounds()[1].see_through);
    assert!(map.grounds()[2].see_through);
    // What blocks the eyes: ground that can't be seen through, and a solid thing.
    assert!(!map.blocks_sight(0, 0), "grass");
    assert!(map.blocks_sight(1, 0), "trees");
    assert!(
        !map.blocks_sight(2, 0),
        "reeds can't be walked on and can be seen through"
    );
    assert!(map.blocks_sight(0, 1), "the shed");
    assert!(!map.blocks_sight(1, 1), "a mat");
    assert!(!map.blocks_sight(5, 5), "off the map nothing is there");
    // Written out, only a ground that can't be seen through says so, and it reads back.
    let written = map.to_text();
    assert_eq!(written.matches("see_through").count(), 1, "{written}");
    assert_eq!(Map::parse(&written).unwrap(), map);
    // Anything but true or false is a problem at its path.
    let bad = text.replace(r#""see_through": false"#, r#""see_through": "no""#);
    let errors = Map::parse(&bad).unwrap_err();
    assert!(has(&errors, "grounds[1].see_through"), "{errors:#?}");
}

// --- insides: thin walls along a building's outline, and its door (decided Nov 15,
// `DECISIONS.md`, "map build 5, insides": "Thin walls along cell edges") ---

use engine_map::{Door, Side};

/// Six cells by five of grass, with a house of four by three at cells 1 to 4, rows 1 to 3,
/// that has an inside and a door in its south side, one cell along from its west end (so in
/// cell 2 of row 3); and a shed at cell 5 of row 0 that is solid as before. A door is written
/// by its side and how far along it, so it moves with its building.
const HOUSE: &str = r#"{ "tile": 32,
  "grounds": [ { "name": "grass", "letter": "g", "walk": true, "rank": 0 } ],
  "ground": ["gggggg", "gggggg", "gggggg", "gggggg", "gggggg"],
  "things": [
    { "name": "house_1", "kind": "house", "at": [1, 1], "size": [4, 3],
      "inside": { "door": ["south", 1] } },
    { "name": "shed", "kind": "shed", "at": [5, 0] }
  ] }"#;

fn house() -> Map {
    Map::parse(HOUSE).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

#[test]
fn a_building_may_have_an_inside_with_a_door() {
    let map = house();
    let house = &map.things()[map.thing_named("house_1").unwrap()];
    assert_eq!(
        house.inside,
        Some(Door {
            side: Side::South,
            along: 1,
            open: false,
        })
    );
    assert_eq!(map.things()[map.thing_named("shed").unwrap()].inside, None);
    assert_eq!(
        map.door_cell(map.thing_named("house_1").unwrap()),
        Some((2, 3))
    );
    assert_eq!(map.door_cell(map.thing_named("shed").unwrap()), None);
    // Its floor can be walked and seen across; the solid shed can be neither.
    for (x, y) in [(1, 1), (4, 3), (2, 2)] {
        assert!(map.walkable(x, y), "{x}, {y}");
        assert!(!map.blocks_sight(x, y), "{x}, {y}");
    }
    assert!(!map.walkable(5, 0));
}

#[test]
fn its_outline_is_walled_but_for_its_door() {
    let map = house();
    // Across the west wall, the north wall and the east wall.
    assert!(map.wall_between((0, 2), (1, 2)));
    assert!(map.wall_between((2, 0), (2, 1)));
    assert!(map.wall_between((4, 2), (5, 2)));
    // Either way round.
    assert!(map.wall_between((1, 2), (0, 2)));
    // Through the door, and nowhere else on the south side.
    assert!(!map.wall_between((2, 3), (2, 4)));
    assert!(map.wall_between((3, 3), (3, 4)));
    assert!(map.wall_between((1, 3), (1, 4)));
    // Inside, and outside, no walls.
    assert!(!map.wall_between((1, 1), (2, 1)));
    assert!(!map.wall_between((2, 2), (2, 3)));
    assert!(!map.wall_between((0, 0), (1, 0)));
    // Cells that aren't side by side have no wall between them to speak of.
    assert!(!map.wall_between((0, 0), (1, 1)));
    assert!(!map.wall_between((0, 0), (3, 0)));
}

#[test]
fn a_door_writes_out_and_reads_back() {
    let map = house();
    let written = map.to_text();
    assert!(
        written.contains(r#""inside": { "door": ["south", 1] }"#),
        "{written}"
    );
    assert_eq!(Map::parse(&written).unwrap(), map);
    // A thing without one says nothing of it.
    assert_eq!(written.matches("inside").count(), 1, "{written}");
}

#[test]
fn every_problem_in_a_door_is_reported() {
    let bad = |inside: &str| {
        Map::parse(&HOUSE.replace(r#"{ "door": ["south", 1] }"#, inside)).unwrap_err()
    };
    // Further along than the side is long: the south side is four cells, the west side three.
    let errors = bad(r#"{ "door": ["south", 4] }"#);
    assert!(has(&errors, "things[0].inside.door"), "{errors:#?}");
    assert!(has(
        &bad(r#"{ "door": ["west", 3] }"#),
        "things[0].inside.door"
    ));
    assert!(Map::parse(&HOUSE.replace(r#"["south", 1]"#, r#"["west", 2]"#)).is_ok());
    // A side that isn't one of the four, and a door of the wrong shape.
    assert!(has(
        &bad(r#"{ "door": ["up", 1] }"#),
        "things[0].inside.door"
    ));
    assert!(has(&bad(r#"{ "door": [2, 3] }"#), "things[0].inside.door"));
    // Without a door, and with a key it doesn't know.
    assert!(has(&bad(r#"{ }"#), "things[0].inside.door"));
    assert!(has(
        &bad(r#"{ "door": ["south", 1], "roof": 1 }"#),
        "things[0].inside.roof"
    ));
    // Only something solid, a building, has an inside.
    let open = HOUSE.replace(r#""size": [4, 3],"#, r#""size": [4, 3], "solid": false,"#);
    assert!(has(&Map::parse(&open).unwrap_err(), "things[0].inside"));
}

#[test]
fn a_door_moves_with_its_building() {
    let mut map = house();
    let index = map.thing_named("house_1").unwrap();
    assert!(map.move_thing(index, (0, 0)));
    assert_eq!(map.door_cell(index), Some((1, 2)));
    assert!(!map.wall_between((1, 2), (1, 3)));
    assert!(map.wall_between((2, 2), (2, 3)));
}

#[test]
fn a_building_whose_door_is_off_its_side_is_not_put_down() {
    let mut map = house();
    let shed = Thing {
        name: "barn".into(),
        kind: "barn".into(),
        at: (0, 4),
        size: (2, 1),
        solid: true,
        inside: Some(Door {
            side: Side::South,
            along: 2,
            open: false,
        }),
        inside_map: None,
    };
    let problem = map.add_thing(shed.clone()).unwrap_err();
    assert!(problem.contains("along"), "{problem}");
    // At one cell along it fits.
    let fine = Thing {
        inside: Some(Door {
            side: Side::South,
            along: 1,
            open: false,
        }),
        ..shed
    };
    assert!(map.add_thing(fine).is_ok());
    // The same check reads a door as a document writes it.
    let read =
        engine_map::read_inside(&engine_core::json::parse(r#"{ "door": ["west", 0] }"#).unwrap());
    assert_eq!(
        read,
        Ok(Door {
            side: Side::West,
            along: 0,
            open: false,
        })
    );
    assert!(
        Door {
            side: Side::East,
            along: 3,
            open: false,
        }
        .off_side((4, 3))
        .is_some()
    );
    assert_eq!(
        Door {
            side: Side::East,
            along: 2,
            open: false,
        }
        .off_side((4, 3)),
        None
    );
}

/// A door is open or closed (decided Nov 15, `DECISIONS.md`, "what opens and shuts a door"):
/// the map says how it is when a world begins, closed unless it says otherwise.
#[test]
fn a_door_starts_closed_unless_the_map_says_it_is_open() {
    let map = house();
    let house = map.thing_named("house_1").unwrap();
    assert_eq!(
        map.things()[house].inside.map(|door| door.open),
        Some(false)
    );
    let open = Map::parse(&HOUSE.replace(
        r#""door": ["south", 1] }"#,
        r#""door": ["south", 1], "open": true }"#,
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(
        open.things()[house].inside.map(|door| door.open),
        Some(true)
    );
    // Written only when open, and read back.
    let written = open.to_text();
    assert!(
        written.contains(r#""inside": { "door": ["south", 1], "open": true }"#),
        "{written}"
    );
    assert_eq!(Map::parse(&written).unwrap(), open);
    assert!(!map.to_text().contains("\"open\""));
    // Anything but true or false is a problem at its path.
    let errors = Map::parse(&HOUSE.replace(
        r#""door": ["south", 1] }"#,
        r#""door": ["south", 1], "open": "wide" }"#,
    ))
    .unwrap_err();
    assert!(has(&errors, "things[0].inside.open"), "{errors:#?}");
}

// --- an inside on a map of its own (decided Nov 15, `DECISIONS.md`, "map build 5, insides": "A
// map document of its own"; the document's shape is mine) ---

use engine_map::Entrance;

/// The house of `HOUSE` with its inside on the map called "house_inside": it stays solid here,
/// its door on its outline leading there.
fn house_elsewhere() -> Map {
    Map::parse(&HOUSE.replace(
        r#""inside": { "door": ["south", 1] }"#,
        r#""inside": { "door": ["south", 1], "map": "house_inside" }"#,
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

#[test]
fn a_buildings_inside_may_be_on_a_map_of_its_own() {
    let map = house_elsewhere();
    let index = map.thing_named("house_1").unwrap();
    let building = &map.things()[index];
    assert_eq!(building.inside_map.as_deref(), Some("house_inside"));
    // Solid here, with no floor and no walls: its inside is elsewhere.
    assert!(!map.walkable(2, 2));
    assert!(map.blocks_sight(2, 2));
    assert!(!map.wall_between((2, 3), (2, 4)));
    // Its door is still on its outline, where one goes in.
    assert_eq!(map.door_cell(index), Some((2, 3)));
    // Written out and read back; written only where there is one.
    let written = map.to_text();
    assert!(written.contains(r#""map": "house_inside""#), "{written}");
    assert_eq!(Map::parse(&written).unwrap(), map);
    assert!(!house().to_text().contains("\"map\""));
    // Its name has to be a name.
    let errors = Map::parse(&HOUSE.replace(
        r#""inside": { "door": ["south", 1] }"#,
        r#""inside": { "door": ["south", 1], "map": 3 }"#,
    ))
    .unwrap_err();
    assert!(has(&errors, "things[0].inside.map"), "{errors:#?}");
}

/// A room of five cells by four with its entrance in the middle of its south side.
const ROOM: &str = r#"{ "tile": 32,
  "grounds": [ { "name": "floor", "letter": "f", "walk": true, "rank": 0 },
               { "name": "wall", "letter": "w", "walk": false, "rank": 1 } ],
  "ground": ["wwwww", "wfffw", "wfffw", "wwfww"],
  "entrance": { "at": [2, 3], "side": "south" } }"#;

#[test]
fn a_map_may_have_an_entrance_from_another() {
    let room = Map::parse(ROOM).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(
        room.entrance(),
        Some(Entrance {
            at: (2, 3),
            side: Side::South
        })
    );
    assert_eq!(Map::parse(&room.to_text()).unwrap(), room);
    assert_eq!(house().entrance(), None);
    assert!(!house().to_text().contains("entrance"));
    // Its cell has to be on the map and walkable, and its side one of the four.
    for (bad, why) in [
        (r#""at": [9, 3]"#, "off the map"),
        (r#""at": [0, 0]"#, "on a wall"),
    ] {
        let text = ROOM.replace(r#""at": [2, 3]"#, bad);
        let errors = Map::parse(&text).unwrap_err();
        assert!(has(&errors, "entrance.at"), "{why}: {errors:#?}");
    }
    let errors = Map::parse(&ROOM.replace(r#""side": "south""#, r#""side": "down""#)).unwrap_err();
    assert!(has(&errors, "entrance.side"), "{errors:#?}");
}

#[test]
fn a_map_may_be_given_an_entrance_where_it_can_be_walked() {
    let mut room = Map::parse(ROOM).unwrap();
    let entrance = room.entrance();
    assert!(room.set_entrance(None).is_ok());
    assert_eq!(room.entrance(), None);
    assert!(room.set_entrance(entrance).is_ok());
    assert_eq!(room.entrance(), entrance);
    // Not on a wall, nor off the map; unchanged when refused.
    let wall = Entrance {
        at: (0, 0),
        side: Side::West,
    };
    assert!(room.set_entrance(Some(wall)).is_err());
    let off = Entrance {
        at: (9, 9),
        side: Side::West,
    };
    assert!(room.set_entrance(Some(off)).is_err());
    assert_eq!(room.entrance(), entrance);
}
