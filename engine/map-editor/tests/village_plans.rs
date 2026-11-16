//! The showcase village's candidate maps keep their brief (`examples/minds-village/map/brief.md`;
//! `DECISIONS.md`, 2026-11-15, "maps from a brief"): every place can be walked to, and the river
//! is crossed at the ford and at the mill's bridge and nowhere else.

use engine_map::Map;
use engine_map_editor::plan::lay_out;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PLANS: [(&str, &str); 2] = [
    (
        "village-a",
        include_str!("../../../examples/minds-village/map/plans/village-a.json"),
    ),
    (
        "village-b",
        include_str!("../../../examples/minds-village/map/plans/village-b.json"),
    ),
];

/// The map the owner kept on Nov 15 (candidate A), as the showcase will load it. It may be
/// painted on after this, and has to go on keeping the brief.
const KEPT: &str = include_str!("../../../examples/minds-village/map/village.map.json");

/// Each candidate laid out from its plan, and the kept map read from its file.
fn maps() -> Vec<(&'static str, Map)> {
    let mut maps: Vec<(&'static str, Map)> = PLANS
        .iter()
        .map(|(name, plan)| {
            (
                *name,
                lay_out(plan).unwrap_or_else(|errors| panic!("{name}: {errors:#?}")),
            )
        })
        .collect();
    maps.push((
        "the kept map",
        Map::parse(KEPT).unwrap_or_else(|errors| panic!("the kept map: {errors:#?}")),
    ));
    maps
}

#[test]
fn the_kept_map_is_candidate_a_as_it_was_laid_out() {
    // True on the day it was kept; when the map is first painted on, this test goes and the
    // three below go on holding it to the brief.
    let kept = Map::parse(KEPT).unwrap();
    assert_eq!(kept, lay_out(PLANS[0].1).unwrap());
}

/// Every cell that can be walked to from `from`, stepping across sides but not through a thin
/// wall (since insides, Nov 15), with the grounds in `shut` counted as not walkable. (A walker
/// may also step diagonally, but never across a corner nor past a wall's end, so what it can
/// reach is the same.)
fn reach(map: &Map, from: (u32, u32), shut: &[&str]) -> Vec<bool> {
    let open = |x: u32, y: u32| {
        map.walkable(x, y)
            && map.ground_at(x, y).is_some_and(|ground| {
                !shut.contains(&map.grounds()[usize::from(ground)].name.as_str())
            })
    };
    let mut seen = vec![false; map.cols() as usize * map.rows() as usize];
    let mut waiting = vec![from];
    while let Some((x, y)) = waiting.pop() {
        let at = y as usize * map.cols() as usize + x as usize;
        if x >= map.cols() || y >= map.rows() || seen[at] || !open(x, y) {
            continue;
        }
        seen[at] = true;
        let mut step = |to: (u32, u32)| {
            if !map.wall_between((x, y), to) {
                waiting.push(to);
            }
        };
        if x > 0 {
            step((x - 1, y));
        }
        if y > 0 {
            step((x, y - 1));
        }
        if x + 1 < map.cols() {
            step((x + 1, y));
        }
        if y + 1 < map.rows() {
            step((x, y + 1));
        }
    }
    seen
}

/// A cell to stand on beside a thing: just below the middle of its south side.
fn beside(map: &Map, name: &str) -> (u32, u32) {
    let thing = &map.things()[map.thing_named(name).unwrap_or_else(|| panic!("no {name}"))];
    (thing.at.0 + thing.size.0 / 2, thing.at.1 + thing.size.1)
}

fn reaches(map: &Map, seen: &[bool], cell: (u32, u32)) -> bool {
    seen[cell.1 as usize * map.cols() as usize + cell.0 as usize]
}

#[test]
fn each_candidate_is_the_size_the_owner_chose_with_the_nine_places() {
    for (name, map) in maps() {
        assert_eq!(
            (map.cols(), map.rows(), map.tile()),
            (256, 192, 32),
            "{name}"
        );
        let mut places: Vec<&str> = map.areas().iter().map(|area| area.name.as_str()).collect();
        places.sort_unstable();
        assert_eq!(
            places,
            [
                "chapel", "farm", "ford", "green", "market", "mill", "orchard", "smithy", "wood"
            ],
            "{name}"
        );
        // What the minds already know by name stands on the map.
        for thing in [
            "farmhouse",
            "inn",
            "almshouse",
            "bakery",
            "grocer",
            "forge",
            "millstones",
            "barley_field",
            "orchard_rows",
        ] {
            assert!(map.thing_named(thing).is_some(), "{name} has no {thing}");
        }
        let houses = map
            .things()
            .iter()
            .filter(|thing| thing.kind == "house")
            .count();
        assert_eq!(houses, 15, "{name}");
        // Trees block sight (decided Nov 15); every other ground is seen across.
        for ground in map.grounds() {
            assert_eq!(
                ground.see_through,
                ground.name != "trees",
                "{name}: {}",
                ground.name
            );
        }
    }
}

#[test]
fn every_place_can_be_walked_to() {
    for (name, map) in maps() {
        let start = beside(&map, "farmhouse");
        assert!(map.walkable(start.0, start.1), "{name}: {start:?}");
        let seen = reach(&map, start, &[]);
        for thing in map.things() {
            if !thing.solid {
                assert!(
                    reaches(&map, &seen, thing.at),
                    "{name}: {} can't be reached",
                    thing.name
                );
                continue;
            }
            let door = beside(&map, &thing.name);
            assert!(
                reaches(&map, &seen, door),
                "{name}: the south side of {} at {door:?} can't be reached",
                thing.name
            );
        }
        // Some cell of every named place.
        for (index, area) in map.areas().iter().enumerate() {
            let any = (0..map.rows()).any(|y| {
                (0..map.cols())
                    .any(|x| map.area_at(x, y) == Some(index as u8) && reaches(&map, &seen, (x, y)))
            });
            assert!(any, "{name}: nowhere in the {} can be reached", area.name);
        }
    }
}

#[test]
fn the_river_is_crossed_at_the_ford_and_the_bridge_and_nowhere_else() {
    for (name, map) in maps() {
        let (west, east) = (beside(&map, "farmhouse"), beside(&map, "inn"));
        // With both shut, the east bank can't be reached from the west.
        let neither = reach(&map, west, &["ford", "bridge"]);
        assert!(
            !reaches(&map, &neither, east),
            "{name}: the river can be walked round"
        );
        // Either one alone is a way across.
        let by_bridge = reach(&map, west, &["ford"]);
        assert!(
            reaches(&map, &by_bridge, east),
            "{name}: no way by the bridge"
        );
        let by_ford = reach(&map, west, &["bridge"]);
        assert!(reaches(&map, &by_ford, east), "{name}: no way by the ford");
    }
}

/// The small buildings lift their roofs and have an inside; the inn, the farmhouse, the
/// almshouse and the forge open into a scene of their own (decided Nov 15, `DECISIONS.md`, "map
/// build 5, insides"), which comes with more than one map, so they stay solid here. Every inside
/// is walked into by its door, which opens onto ground that can be walked from the green.
#[test]
fn the_small_buildings_have_an_inside_walked_into_by_its_door() {
    for (name, map) in maps() {
        let start = beside(&map, "farmhouse");
        let seen = reach(&map, start, &[]);
        let mut insides = 0;
        for (index, thing) in map.things().iter().enumerate() {
            let small = thing.kind == "house" || thing.kind == "stall";
            // The four big buildings' insides are maps of their own, in the kept candidate (since
            // Nov 16); in candidate B they have none.
            let big = ["inn", "farmhouse", "almshouse", "forge"].contains(&thing.name.as_str());
            if big && name != "village-b" {
                assert_eq!(
                    thing.inside_map.as_deref(),
                    Some(thing.name.as_str()),
                    "{name}"
                );
                continue;
            }
            assert_eq!(thing.inside.is_some(), small, "{name}: {}", thing.name);
            let Some(door) = map.door_cell(index) else {
                continue;
            };
            insides += 1;
            // Every cell of its floor is reached, so by its door.
            for y in thing.at.1..thing.at.1 + thing.size.1 {
                for x in thing.at.0..thing.at.0 + thing.size.0 {
                    assert!(
                        reaches(&map, &seen, (x, y)),
                        "{name}: {} at {x}, {y} can't be reached",
                        thing.name
                    );
                }
            }
            assert!(reaches(&map, &seen, door), "{name}: {}", thing.name);
        }
        assert_eq!(
            insides, 17,
            "{name}: fifteen houses, the bakery and the grocer"
        );
    }
}

// --- the four insides on maps of their own (decided Nov 15, `DECISIONS.md`, "map build 5,
// insides": the inn, the farmhouse, the almshouse and the forge; each its own place) ---

/// Each inside's plan, and the side its building's door is on in the village (as plan A will
/// have them).
const INSIDES: [(&str, &str, &str); 4] = [
    (
        "inn",
        include_str!("../../../examples/minds-village/map/insides/inn.json"),
        "south",
    ),
    (
        "farmhouse",
        include_str!("../../../examples/minds-village/map/insides/farmhouse.json"),
        "north",
    ),
    (
        "almshouse",
        include_str!("../../../examples/minds-village/map/insides/almshouse.json"),
        "west",
    ),
    (
        "forge",
        include_str!("../../../examples/minds-village/map/insides/forge.json"),
        "north",
    ),
];

#[test]
fn each_inside_is_its_own_place_come_into_by_its_door_and_all_of_it_walked_to() {
    for (name, plan, side) in INSIDES {
        let map = lay_out(plan).unwrap_or_else(|errors| panic!("{name}: {errors:#?}"));
        let entrance = map
            .entrance()
            .unwrap_or_else(|| panic!("{name}: no entrance"));
        // Gone out by the side its building's door is on in the village.
        assert_eq!(entrance.side.name(), side, "{name}");
        // Its one named place is its own, and covers every cell that can be walked.
        assert_eq!(map.areas().len(), 1, "{name}");
        // Named apart from its building, since a place and a thing can't share a name.
        let place = match name {
            "inn" => "taproom",
            "farmhouse" => "kitchen",
            "almshouse" => "hall",
            _ => "workshop",
        };
        assert_eq!(map.areas()[0].name, place);
        let seen = reach(&map, entrance.at, &[]);
        let mut floor = 0;
        for y in 0..map.rows() {
            for x in 0..map.cols() {
                if map.walkable(x, y) {
                    floor += 1;
                    assert_eq!(
                        map.area_at(x, y),
                        Some(0),
                        "{name}: {x}, {y} is in no place"
                    );
                    assert!(
                        reaches(&map, &seen, (x, y)),
                        "{name}: {x}, {y} can't be walked to"
                    );
                }
            }
        }
        assert!(floor >= 60, "{name}: {floor} cells of floor");
        // Its entrance is on its edge: the next cell out is a wall or off the map.
        let (x, y) = (i64::from(entrance.at.0), i64::from(entrance.at.1));
        let (ox, oy) = match side {
            "north" => (x, y - 1),
            "south" => (x, y + 1),
            "west" => (x - 1, y),
            _ => (x + 1, y),
        };
        assert!(
            ox < 0 || oy < 0 || !map.walkable(ox as u32, oy as u32),
            "{name}: its entrance isn't on its edge"
        );
    }
}

/// The four insides the owner kept (Nov 16) are their plans as laid out, until first painted on.
#[test]
fn the_kept_insides_are_their_plans_as_laid_out() {
    let kept = [
        include_str!("../../../examples/minds-village/map/insides/inn.map.json"),
        include_str!("../../../examples/minds-village/map/insides/farmhouse.map.json"),
        include_str!("../../../examples/minds-village/map/insides/almshouse.map.json"),
        include_str!("../../../examples/minds-village/map/insides/forge.map.json"),
    ];
    for ((name, plan, _), kept) in INSIDES.into_iter().zip(kept) {
        let map = Map::parse(kept).unwrap_or_else(|errors| panic!("{name}: {errors:#?}"));
        assert_eq!(map, lay_out(plan).unwrap(), "{name}");
    }
}
