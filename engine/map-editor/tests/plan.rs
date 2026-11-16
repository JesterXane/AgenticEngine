//! The map assistant's plans (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15,
//! "maps from a brief": the assistant lays out candidate maps from a written brief, shown as
//! small pictures on a sheet). A plan is what the assistant writes: a size, the grounds, and
//! steps that lay ground, mark named places and put things down. `lay_out` turns it into a
//! map; `picture` draws a map small.

use engine_map::{Door, Map, Side};
use engine_map_editor::plan::{Picture, lay_out, picture, sheet};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GROUNDS: &str = r#"[
    { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
    { "name": "path", "letter": "p", "walk": true, "rank": 1 },
    { "name": "woods", "letter": "t", "walk": false, "rank": 2 },
    { "name": "water", "letter": "w", "walk": false, "rank": 3 }
]"#;

/// A plan of 40 by 30 cells with these steps.
fn plan(steps: &str) -> String {
    format!(
        r#"{{ "size": [40, 30], "tile": 32, "grounds": {GROUNDS}, "fill": "grass",
             "steps": [ {steps} ] }}"#
    )
}

fn laid(steps: &str) -> Map {
    lay_out(&plan(steps)).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn ground(map: &Map, x: u32, y: u32) -> &str {
    &map.grounds()[usize::from(map.ground_at(x, y).unwrap())].name
}

fn count(map: &Map, name: &str) -> usize {
    (0..map.rows())
        .flat_map(|y| (0..map.cols()).map(move |x| (x, y)))
        .filter(|&(x, y)| ground(map, x, y) == name)
        .count()
}

// --- laying out ---

#[test]
fn a_plan_with_no_steps_is_a_map_of_its_fill() {
    let map = laid("");
    assert_eq!((map.cols(), map.rows(), map.tile()), (40, 30, 32));
    assert_eq!(count(&map, "grass"), 40 * 30);
    assert!(map.areas().is_empty() && map.things().is_empty());
}

#[test]
fn a_rect_lays_ground_and_what_falls_off_the_map_is_left_out() {
    let map = laid(
        r#"{ "do": "rect", "ground": "water", "at": [2, 3], "size": [4, 2] },
           { "do": "rect", "ground": "woods", "at": [38, 28], "size": [10, 10] }"#,
    );
    assert_eq!(count(&map, "water"), 8);
    assert_eq!(ground(&map, 2, 3), "water");
    assert_eq!(ground(&map, 5, 4), "water");
    assert_eq!(ground(&map, 6, 4), "grass");
    assert_eq!(count(&map, "woods"), 4);
}

#[test]
fn a_line_lays_a_band_of_ground_through_its_points() {
    // A path two cells wide from west to east, then turning south.
    let map = laid(
        r#"{ "do": "line", "ground": "path", "width": 2,
             "points": [[5, 10], [25, 10], [25, 22]] }"#,
    );
    // Every cell on the way is path, and so is its fellow across the width.
    for x in 5..=25 {
        assert_eq!(ground(&map, x, 10), "path", "cell {x}, 10");
    }
    for y in 10..=22 {
        assert_eq!(ground(&map, 25, y), "path", "cell 25, {y}");
    }
    assert!(
        count(&map, "path") >= 2 * (20 + 12),
        "{}",
        count(&map, "path")
    );
    assert!(
        count(&map, "path") <= 3 * (21 + 13),
        "{}",
        count(&map, "path")
    );
    // Well away from it the grass is untouched.
    assert_eq!(ground(&map, 15, 14), "grass");
    assert_eq!(ground(&map, 30, 10), "grass");
    // A line of one point is a dab of its width.
    let dab = laid(r#"{ "do": "line", "ground": "path", "width": 3, "points": [[10, 10]] }"#);
    assert!(
        count(&dab, "path") >= 5 && count(&dab, "path") <= 9,
        "{}",
        count(&dab, "path")
    );
    assert_eq!(ground(&dab, 10, 10), "path");
}

#[test]
fn a_blob_is_a_ragged_patch_that_comes_out_the_same_for_the_same_seed() {
    let step = |seed: u32| {
        format!(
            r#"{{ "do": "blob", "ground": "woods", "at": [20, 15], "radius": [8, 5], "seed": {seed} }}"#
        )
    };
    let map = laid(&step(1));
    // Its middle is woods, and far from it is not.
    assert_eq!(ground(&map, 20, 15), "woods");
    assert_eq!(ground(&map, 23, 16), "woods");
    assert_eq!(ground(&map, 20, 25), "grass");
    assert_eq!(ground(&map, 35, 15), "grass");
    // About the size of its ellipse, which is 126 cells: ragged, not wild.
    let cells = count(&map, "woods");
    assert!((80..=180).contains(&cells), "{cells}");
    // The same seed lays the same patch, and another seed a different one.
    assert_eq!(laid(&step(1)), map);
    assert_ne!(laid(&step(2)), map);
}

#[test]
fn later_steps_lay_over_earlier_ones() {
    let map = laid(
        r#"{ "do": "rect", "ground": "water", "at": [0, 10], "size": [40, 3] },
           { "do": "line", "ground": "path", "width": 2, "points": [[20, 5], [20, 20]] }"#,
    );
    // The path crosses the river: a ford.
    assert_eq!(ground(&map, 20, 11), "path");
    assert_eq!(ground(&map, 10, 11), "water");
}

#[test]
fn named_places_are_marked_and_things_put_down() {
    let map = laid(
        r#"{ "do": "area", "name": "mill", "at": [4, 4], "size": [10, 8] },
           { "do": "area", "name": "market", "at": [20, 4], "size": [12, 8] },
           { "do": "area", "name": "mill", "at": [4, 12], "size": [3, 2] },
           { "do": "thing", "kind": "house", "at": [5, 5], "size": [3, 2] },
           { "do": "thing", "kind": "house", "at": [22, 6], "size": [3, 2] },
           { "do": "thing", "kind": "bench", "at": [9, 9], "solid": false }"#,
    );
    let mill = map.area_named("mill").expect("the mill");
    let market = map.area_named("market").expect("the market");
    assert_eq!(map.areas().len(), 2, "the mill is one place, marked twice");
    assert_eq!(map.area_at(4, 4), Some(mill));
    assert_eq!(map.area_at(13, 11), Some(mill));
    assert_eq!(map.area_at(5, 13), Some(mill));
    assert_eq!(map.area_at(14, 4), None);
    assert_eq!(map.area_at(25, 8), Some(market));
    // Things are named by their kind in the order they are put down.
    let names: Vec<&str> = map
        .things()
        .iter()
        .map(|thing| thing.name.as_str())
        .collect();
    assert_eq!(names, ["house_1", "house_2", "bench_1"]);
    assert!(!map.walkable(6, 5), "a house is solid");
    assert!(map.walkable(9, 9), "a bench is not");
}

#[test]
fn a_thing_may_be_given_its_own_name() {
    // A game's own names for what its minds already know: the bakery is a stall.
    let map = laid(
        r#"{ "do": "thing", "kind": "stall", "name": "bakery", "at": [5, 5], "size": [3, 2] },
           { "do": "thing", "kind": "stall", "at": [10, 5] }"#,
    );
    let names: Vec<&str> = map
        .things()
        .iter()
        .map(|thing| thing.name.as_str())
        .collect();
    assert_eq!(names, ["bakery", "stall_1"]);
    assert_eq!(map.things()[0].kind, "stall");
    // A name can't be used twice, or be empty.
    let twice = plan(
        r#"{ "do": "thing", "kind": "stall", "name": "bakery", "at": [5, 5] },
           { "do": "thing", "kind": "stall", "name": "bakery", "at": [9, 5] },
           { "do": "thing", "kind": "stall", "name": "", "at": [12, 5] }"#,
    );
    let errors = lay_out(&twice).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "steps[1].name"),
        "{errors:#?}"
    );
    assert!(
        errors.iter().any(|error| error.path == "steps[2].name"),
        "{errors:#?}"
    );
}

/// A building with an inside (map build 5; `DECISIONS.md`, Nov 15, "map build 5, insides": "Thin
/// walls along cell edges"): its footprint is floor, walled along its outline but for its door.
#[test]
fn a_thing_may_have_an_inside_with_a_door() {
    let map = laid(
        r#"{ "do": "thing", "kind": "house", "at": [5, 5], "size": [3, 2],
             "inside": { "door": ["south", 1] } },
           { "do": "thing", "kind": "inn", "name": "inn", "at": [20, 10], "size": [4, 3],
             "inside": { "door": ["west", 2] } },
           { "do": "thing", "kind": "house", "at": [30, 5], "size": [3, 2] }"#,
    );
    let things = map.things();
    assert_eq!(
        things[0].inside,
        Some(Door {
            side: Side::South,
            along: 1,
            open: false,
        })
    );
    assert_eq!(
        things[1].inside,
        Some(Door {
            side: Side::West,
            along: 2,
            open: false,
        })
    );
    assert_eq!(things[2].inside, None, "a thing without one has none");
    // The first house's door opens from the middle of its south row, and it is walked inside.
    assert_eq!(map.door_cell(0), Some((6, 6)));
    assert_eq!(map.door_cell(1), Some((20, 12)));
    assert!(map.walkable(6, 5) && map.walkable(6, 6));
    assert!(!map.walkable(31, 5), "a house without an inside is solid");
    assert!(map.wall_between((6, 5), (6, 4)), "its north side is walled");
    assert!(
        map.wall_between((5, 6), (5, 7)),
        "so is its south side, but for the door"
    );
    assert!(!map.wall_between((6, 6), (6, 7)), "the door");
    assert!(!map.wall_between((19, 12), (20, 12)), "the inn's door");
    // The map writes the insides out and reads them back.
    let read = Map::parse(&map.to_text()).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(read, map);
}

/// An inside is refused in a plan where a map's document would refuse it, at the step's path.
#[test]
fn every_problem_in_an_inside_is_reported_where_a_map_would_report_it() {
    let insides = [
        // On a thing that isn't solid.
        (
            r#""solid": false, "inside": { "door": ["south", 0] }"#,
            "inside",
        ),
        // Further along than its side is long: the house is 3 across.
        (r#""inside": { "door": ["south", 3] }"#, "inside.door"),
        // Further along than the west side, which is 2 down.
        (r#""inside": { "door": ["west", 2] }"#, "inside.door"),
        // A side that isn't one of the four.
        (r#""inside": { "door": ["up", 0] }"#, "inside.door"),
        // A door of another shape.
        (r#""inside": { "door": "south" }"#, "inside.door"),
        // An inside with no door.
        (r#""inside": {}"#, "inside.door"),
        // A key it doesn't know.
        (
            r#""inside": { "door": ["south", 0], "lock": true }"#,
            "inside.lock",
        ),
        // Not an object at all.
        (r#""inside": true"#, "inside"),
    ];
    for (inside, path) in insides {
        let step = format!(
            r#"{{ "do": "thing", "kind": "house", "at": [5, 5], "size": [3, 2], {inside} }}"#
        );
        let errors = lay_out(&plan(&step)).expect_err(inside);
        assert!(
            errors
                .iter()
                .any(|error| error.path == format!("steps[0].{path}")),
            "nothing at steps[0].{path} for {inside}: {errors:#?}"
        );
        // A map's document with the same thing is refused at the same place in it.
        let document = format!(
            r#"{{ "tile": 1, "grounds": [{{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }}],
                 "ground": ["gggggggggg", "gggggggggg", "gggggggggg", "gggggggggg", "gggggggggg",
                            "gggggggggg", "gggggggggg", "gggggggggg", "gggggggggg", "gggggggggg"],
                 "things": [{{ "name": "house_1", "kind": "house", "at": [5, 5], "size": [3, 2],
                               {inside} }}] }}"#
        );
        let refused = Map::parse(&document).expect_err(inside);
        assert!(
            refused
                .iter()
                .any(|error| error.path == format!("things[0].{path}")),
            "the map's document doesn't refuse {inside} at things[0].{path}: {refused:#?}"
        );
    }
}

// --- problems ---

#[test]
fn every_problem_in_a_plan_is_reported() {
    let bad = plan(
        r#"{ "do": "rect", "ground": "lava", "at": [0, 0], "size": [2, 2] },
           { "do": "line", "ground": "path", "width": 0, "points": [] },
           { "do": "blob", "ground": "woods", "at": [5, 5], "radius": [0, 3] },
           { "do": "area", "name": "", "at": [0, 0], "size": [2, 2] },
           { "do": "thing", "kind": "house", "at": [39, 29], "size": [3, 2] },
           { "do": "dig", "at": [1, 1] },
           { "do": "rect", "ground": "water", "at": [0, 0], "size": [2, 2], "deep": true }"#,
    );
    let errors = lay_out(&bad).unwrap_err();
    for path in [
        "steps[0].ground",
        "steps[1].width",
        "steps[1].points",
        "steps[2].radius",
        "steps[3].name",
        "steps[4].at",
        "steps[5].do",
        "steps[6].deep",
    ] {
        assert!(
            errors.iter().any(|error| error.path == path),
            "nothing at {path}: {errors:#?}"
        );
    }
    // The plan's own parts.
    let errors =
        lay_out(r#"{ "size": [0, 30], "tile": 32, "grounds": [], "fill": "grass" }"#).unwrap_err();
    for path in ["size", "grounds", "steps"] {
        assert!(
            errors.iter().any(|error| error.path == path),
            "nothing at {path}: {errors:#?}"
        );
    }
    let errors = lay_out(&plan("").replace(r#""fill": "grass""#, r#""fill": "sand""#)).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "fill"),
        "{errors:#?}"
    );
    assert!(lay_out("not json").is_err());
}

// --- small pictures ---

fn pixel(picture: &Picture, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * picture.width + x) * 4) as usize;
    picture.rgba[at..at + 4].try_into().unwrap()
}

#[test]
fn a_map_is_drawn_small_a_few_pixels_a_cell() {
    let map = laid(
        r#"{ "do": "rect", "ground": "water", "at": [10, 10], "size": [5, 5] },
           { "do": "thing", "kind": "house", "at": [2, 2], "size": [3, 2] },
           { "do": "area", "name": "mill", "at": [30, 20], "size": [6, 6] }"#,
    );
    let small = picture(&map, 3);
    assert_eq!((small.width, small.height), (120, 90));
    assert_eq!(small.rgba.len(), 120 * 90 * 4);
    // Grass, water and a house are each their own colour, and every pixel is solid.
    let grass = pixel(&small, 0, 0);
    let water = pixel(&small, 10 * 3 + 1, 10 * 3 + 1);
    let house = pixel(&small, 2 * 3 + 1, 2 * 3 + 1);
    assert!(grass != water && grass != house && water != house);
    assert!(
        grass[1] > grass[0] && grass[1] > grass[2],
        "grass is green: {grass:?}"
    );
    assert!(
        water[2] > water[0] && water[2] > water[1],
        "water is blue: {water:?}"
    );
    assert!(small.rgba.chunks(4).all(|pixel| pixel[3] == 255));
    // A cell is the same colour across its pixels.
    assert_eq!(
        pixel(&small, 12 * 3, 12 * 3),
        pixel(&small, 12 * 3 + 2, 12 * 3 + 2)
    );
    // A named place is edged, so its border cell differs from grass elsewhere.
    assert_ne!(pixel(&small, 30 * 3, 20 * 3), grass);
    assert_eq!(
        pixel(&small, 33 * 3 + 1, 23 * 3 + 1),
        grass,
        "inside it the ground shows"
    );
}

/// A building with an inside is drawn as its floor, with a dark line along each walled edge of
/// its outline and a gap at its door, so it reads differently from a solid block.
#[test]
fn a_building_with_an_inside_is_drawn_with_its_walls_and_its_door() {
    let map = laid(
        r#"{ "do": "thing", "kind": "house", "at": [5, 5], "size": [4, 3],
             "inside": { "door": ["south", 1] } },
           { "do": "thing", "kind": "house", "at": [20, 5], "size": [4, 3] }"#,
    );
    let scale = 4;
    let small = picture(&map, scale);
    let grass = pixel(&small, 0, 0);
    // A solid house is one block of its colour, and the walls are drawn in it.
    let wall = pixel(&small, 21 * scale + 1, 6 * scale + 1);
    assert_eq!(pixel(&small, 20 * scale, 5 * scale), wall);
    // Inside, away from the walls, is its floor: neither the block nor the grass.
    let floor = pixel(&small, 6 * scale + 2, 6 * scale + 2);
    assert!(floor != wall && floor != grass, "{floor:?}");
    // Each cell along the outline is edged by the wall on its outer side only.
    let (left, top, right, bottom) = (5 * scale, 5 * scale, 9 * scale - 1, 8 * scale - 1);
    assert_eq!(pixel(&small, 6 * scale + 2, top), wall, "the north wall");
    assert_eq!(
        pixel(&small, 6 * scale + 2, top + 1),
        floor,
        "the floor under it"
    );
    assert_eq!(pixel(&small, left, 6 * scale + 2), wall, "the west wall");
    assert_eq!(pixel(&small, left + 1, 6 * scale + 2), floor);
    assert_eq!(pixel(&small, right, 6 * scale + 2), wall, "the east wall");
    assert_eq!(pixel(&small, left, top), wall, "a corner");
    assert_eq!(pixel(&small, 8 * scale + 2, bottom), wall, "the south wall");
    // The door is a gap in the south wall: the floor runs to the building's edge there.
    for px in 6 * scale..7 * scale {
        assert_eq!(pixel(&small, px, bottom), floor, "the door at pixel {px}");
    }
    assert_eq!(
        pixel(&small, 5 * scale + 2, bottom),
        wall,
        "west of the door"
    );
    assert_eq!(
        pixel(&small, 7 * scale + 2, bottom),
        wall,
        "east of the door"
    );
    // Outside it the grass is untouched.
    assert_eq!(pixel(&small, 6 * scale + 2, bottom + 1), grass);
}

#[test]
fn candidates_are_set_side_by_side_on_a_sheet() {
    let one = picture(&laid(""), 2);
    let two = picture(
        &laid(r#"{ "do": "rect", "ground": "water", "at": [0, 0], "size": [40, 30] }"#),
        2,
    );
    let three = picture(&laid(""), 2);
    // Three pictures of 80 by 60, two to a row, with a gap of 8 and a border of 8.
    let page = sheet(&[one.clone(), two.clone(), three], 2, 8);
    assert_eq!(
        (page.width, page.height),
        (8 + 80 + 8 + 80 + 8, 8 + 60 + 8 + 60 + 8)
    );
    // The first is at the top left, the second beside it, the third below the first.
    assert_eq!(pixel(&page, 8, 8), pixel(&one, 0, 0));
    assert_eq!(pixel(&page, 8 + 80 + 8, 8), pixel(&two, 0, 0));
    assert_eq!(pixel(&page, 8, 8 + 60 + 8), pixel(&one, 0, 0));
    // Between them is the sheet's own dark ground, and the empty fourth place is too.
    let gap = pixel(&page, 0, 0);
    assert_eq!(pixel(&page, 8 + 80 + 4, 30), gap);
    assert_eq!(pixel(&page, 8 + 80 + 8 + 40, 8 + 60 + 8 + 30), gap);
    assert_ne!(gap, pixel(&one, 0, 0));
}

/// An inside's plan says where it is come into (map build 5): `"entrance"` beside its steps.
#[test]
fn a_plan_may_say_where_its_map_is_come_into() {
    let plan = r#"{ "size": [5, 4], "tile": 32,
        "grounds": [ { "name": "floor", "letter": "f", "walk": true, "rank": 0 },
                     { "name": "wall", "letter": "w", "walk": false, "rank": 1 } ],
        "fill": "wall",
        "steps": [ { "do": "rect", "ground": "floor", "at": [1, 1], "size": [3, 2] } ],
        "entrance": { "at": [2, 2], "side": "south" } }"#;
    let map = lay_out(plan).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(
        map.entrance(),
        Some(engine_map::Entrance {
            at: (2, 2),
            side: engine_map::Side::South
        })
    );
    // On a wall it is refused, at its path.
    let errors = lay_out(&plan.replace("[2, 2]", "[0, 0]")).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "entrance"),
        "{errors:#?}"
    );
}

/// A building's inside may be a map of its own (map build 5): the plan carries its name.
#[test]
fn a_plans_building_may_have_its_inside_on_a_map_of_its_own() {
    let plan = r#"{ "size": [8, 6], "tile": 32,
        "grounds": [ { "name": "grass", "letter": "g", "walk": true, "rank": 0 } ],
        "fill": "grass",
        "steps": [ { "do": "thing", "kind": "hearth", "name": "inn", "at": [2, 1], "size": [4, 3],
                     "inside": { "door": ["south", 1], "map": "inn" } } ] }"#;
    let map = lay_out(plan).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let inn = &map.things()[map.thing_named("inn").unwrap()];
    assert_eq!(inn.inside_map.as_deref(), Some("inn"));
    // Solid here: its inside is elsewhere.
    assert!(!map.walkable(3, 2));
}
