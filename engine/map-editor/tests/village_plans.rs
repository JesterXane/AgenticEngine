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

/// Every cell that can be walked to from `from`, stepping across sides, with the grounds in
/// `shut` counted as not walkable. (A walker may also step diagonally, but never across a
/// corner, so what it can reach is the same.)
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
        if x > 0 {
            waiting.push((x - 1, y));
        }
        if y > 0 {
            waiting.push((x, y - 1));
        }
        if x + 1 < map.cols() {
            waiting.push((x + 1, y));
        }
        if y + 1 < map.rows() {
            waiting.push((x, y + 1));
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
