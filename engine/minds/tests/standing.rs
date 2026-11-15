//! Living Minds, the walkable village, map build 3, first part: where a mind stands and what
//! its eyes can see (decided Nov 15, `DECISIONS.md`, "map build 3, where a mind stands": open
//! country is no place; eyes see 120 degrees ahead to 12 tiles and 2 tiles all round, and walls
//! block). A [`Ground`] is a game's map as the minds read it; a [`Standing`] is a position on it
//! and the way its owner faces.

use engine_map::Map;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::standing::{Eyes, Ground, Standing};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Forty cells by thirty of grass: the mill's yard in the north-west with a mill house in it
/// (cells 6 to 9, rows 5 to 7), a pond (cells 18 to 21, rows 20 to 23), a market in the east,
/// a bench in it that isn't solid, and a wood in the south-west (cells 2 to 5, rows 25 to 28),
/// which can't be seen through. Written out as a map document.
fn map() -> Map {
    let mut rows = vec![vec!['g'; 40]; 30];
    for row in rows.iter_mut().skip(20).take(4) {
        for cell in row.iter_mut().skip(18).take(4) {
            *cell = 'w';
        }
    }
    for row in rows.iter_mut().skip(25).take(4) {
        for cell in row.iter_mut().skip(2).take(4) {
            *cell = 't';
        }
    }
    let mut areas = vec![vec!['.'; 40]; 30];
    for row in areas.iter_mut().skip(2).take(10) {
        for cell in row.iter_mut().skip(2).take(12) {
            *cell = 'm';
        }
        for cell in row.iter_mut().skip(26).take(12) {
            *cell = 'k';
        }
    }
    let lines = |grid: &[Vec<char>]| -> String {
        grid.iter()
            .map(|row| format!("\"{}\"", row.iter().collect::<String>()))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }},
                          {{ "name": "water", "letter": "w", "walk": false, "rank": 1 }},
                          {{ "name": "trees", "letter": "t", "walk": false, "rank": 2,
                             "see_through": false }} ],
             "ground": [{}],
             "areas": [ {{ "name": "mill", "letter": "m" }}, {{ "name": "market", "letter": "k" }} ],
             "area": [{}],
             "things": [ {{ "name": "millstones", "kind": "field", "at": [6, 5], "size": [4, 3] }},
                         {{ "name": "bench", "kind": "seat", "at": [30, 6], "solid": false }} ] }}"#,
        lines(&rows),
        lines(&areas)
    );
    Map::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "farm" } ],
             "links": [ { "between": ["mill", "market"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// The owner's eyes: 120 degrees ahead to 12 tiles, and 2 tiles all round.
const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

fn ground() -> Ground {
    Ground::from_map(&map(), &geography(), EYES).unwrap()
}

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);

/// Standing at a point, facing a way.
fn standing(at: (f32, f32), facing: (f32, f32)) -> Standing {
    Standing::new(at, facing)
}

const EAST: (f32, f32) = (1.0, 0.0);
const WEST: (f32, f32) = (-1.0, 0.0);
const SOUTH: (f32, f32) = (0.0, 1.0);

// --- the ground ---

#[test]
fn a_spot_is_in_the_named_place_marked_there_or_in_none() {
    let ground = ground();
    assert_eq!((ground.cols(), ground.rows()), (40, 30));
    // The map's areas are the geography's regions, by name.
    assert_eq!(ground.place_at((3.5, 3.5)), Some(MILL));
    assert_eq!(ground.place_at((30.0, 8.9)), Some(MARKET));
    // Open country is no place, and so is anywhere off the map.
    assert_eq!(ground.place_at((20.0, 6.0)), None);
    assert_eq!(ground.place_at((20.0, 25.0)), None);
    assert_eq!(ground.place_at((-1.0, 3.0)), None);
    assert_eq!(ground.place_at((45.0, 3.0)), None);
}

#[test]
fn a_map_whose_named_places_the_geography_does_not_have_is_refused() {
    let strange = Geography::parse(
        r#"{ "regions": [ { "name": "mill" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap();
    let error = Ground::from_map(&map(), &strange, EYES).unwrap_err();
    assert!(error.contains("market"), "{error}");
    // Eyes need a width, a reach and a nearness that make sense.
    for eyes in [
        Eyes {
            degrees: 0.0,
            ..EYES
        },
        Eyes {
            degrees: 400.0,
            ..EYES
        },
        Eyes {
            reach: -1.0,
            ..EYES
        },
        Eyes {
            near: f32::NAN,
            ..EYES
        },
    ] {
        assert!(
            Ground::from_map(&map(), &geography(), eyes).is_err(),
            "{eyes:?}"
        );
    }
}

#[test]
fn ground_can_be_walked_where_the_map_says_so() {
    let ground = ground();
    assert!(ground.walkable(0, 0));
    assert!(!ground.walkable(19, 21), "the pond");
    assert!(!ground.walkable(7, 6), "under the mill house");
    assert!(ground.walkable(30, 6), "a bench is not solid");
    assert!(
        !ground.walkable(40, 0) && !ground.walkable(0, 30),
        "off the map"
    );
}

// --- eyes ---

#[test]
fn eyes_see_a_third_of_a_circle_ahead_out_to_their_reach() {
    let ground = ground();
    let who = standing((20.0, 15.0), EAST);
    // Straight ahead, near and at the edge of the reach.
    assert!(ground.sees(&who, (25.0, 15.0)));
    assert!(ground.sees(&who, (31.9, 15.0)));
    assert!(!ground.sees(&who, (32.5, 15.0)), "past twelve tiles");
    // Sixty degrees to either side is the edge of the cone: fifty is in, seventy is out.
    let at = |degrees: f32, far: f32| {
        let turn = f64::from(degrees).to_radians();
        (
            20.0 + far * engine_core::math::cos(turn) as f32,
            15.0 + far * engine_core::math::sin(turn) as f32,
        )
    };
    assert!(ground.sees(&who, at(50.0, 8.0)));
    assert!(ground.sees(&who, at(-50.0, 8.0)));
    assert!(!ground.sees(&who, at(70.0, 8.0)));
    assert!(!ground.sees(&who, at(-70.0, 8.0)));
    // Behind is unseen.
    assert!(!ground.sees(&who, (14.0, 15.0)));
    // Turned round, what was behind is ahead.
    assert!(ground.sees(&standing((20.0, 15.0), WEST), (14.0, 15.0)));
}

#[test]
fn whoever_is_close_by_is_seen_whichever_way_the_eyes_face() {
    let ground = ground();
    let who = standing((20.0, 15.0), EAST);
    // Within two tiles, behind and beside.
    assert!(ground.sees(&who, (18.5, 15.0)));
    assert!(ground.sees(&who, (20.0, 13.2)));
    assert!(ground.sees(&who, (19.0, 16.0)));
    // A little over two tiles behind is out of sight.
    assert!(!ground.sees(&who, (17.5, 15.0)));
    // And a mind always sees where it stands.
    assert!(ground.sees(&who, (20.0, 15.0)));
}

#[test]
fn a_building_blocks_the_eyes_and_water_and_a_bench_do_not() {
    let ground = ground();
    // West of the mill house, looking east: the house (cells 6 to 9, rows 5 to 7) is in the way.
    let who = standing((3.5, 6.5), EAST);
    assert!(!ground.sees(&who, (12.5, 6.5)), "behind the mill house");
    assert!(ground.sees(&who, (5.5, 6.5)), "in front of it");
    // Two rows south of it the way east is clear.
    assert!(ground.sees(&standing((3.5, 9.5), EAST), (12.5, 9.5)));
    // A spot inside the house counts as the house, seen by its near side (map build 3, third
    // part): from beside it, whichever way the eyes face, since its wall is close by; and from
    // across the map, not.
    let beside = standing((5.5, 6.5), SOUTH);
    assert!(
        ground.sees(&beside, (7.4, 6.5)),
        "a point inside the house, its wall at hand"
    );
    assert!(!ground.sees(&standing((30.0, 6.5), EAST), (7.4, 6.5)));
    // Across the pond there is nothing to block.
    let shore = standing((16.5, 21.5), EAST);
    assert!(ground.sees(&shore, (23.5, 21.5)));
    // And a bench, which is not solid, hides nobody.
    let near_bench = standing((28.5, 6.5), EAST);
    assert!(ground.sees(&near_bench, (33.5, 6.5)));
}

#[test]
fn a_thing_is_seen_when_any_of_its_near_side_is() {
    let ground = ground();
    // The mill house is solid, so its middle is behind its own wall. It is seen all the same
    // from the west: the nearest point of it is in view.
    let who = standing((3.5, 6.5), EAST);
    assert!(ground.sees_thing(&who, (6, 5), (4, 3)));
    // Facing away it is not, unless close by.
    assert!(!ground.sees_thing(&standing((3.5, 6.5), WEST), (6, 5), (4, 3)));
    assert!(ground.sees_thing(&standing((5.5, 6.5), WEST), (6, 5), (4, 3)));
    // From far across the map it is out of reach.
    assert!(!ground.sees_thing(&standing((30.0, 6.5), WEST), (6, 5), (4, 3)));
}

#[test]
fn a_standing_keeps_its_facing_a_unit_long() {
    let slanted = standing((1.0, 1.0), (3.0, 4.0));
    let (x, y) = slanted.facing();
    assert!((x - 0.6).abs() < 1.0e-6 && (y - 0.8).abs() < 1.0e-6);
    // Told to face nowhere, it keeps the way it faced.
    let mut turned = slanted;
    turned.face((0.0, 0.0));
    assert_eq!(turned.facing(), slanted.facing());
    turned.face((0.0, -2.0));
    assert_eq!(turned.facing(), (0.0, -1.0));
    // A new standing told to face nowhere faces south.
    assert_eq!(standing((1.0, 1.0), (0.0, 0.0)).facing(), SOUTH);
    assert_eq!(slanted.at(), (1.0, 1.0));
}

/// Trees block sight (decided Nov 15, `DECISIONS.md`, "trees block sight").
#[test]
fn a_wood_blocks_the_eyes() {
    let ground = ground();
    assert!(!ground.walkable(3, 26));
    // Looking east along row 26 from the map's west edge, across the wood.
    let who = standing((0.5, 26.5), EAST);
    assert!(!ground.sees(&who, (8.5, 26.5)), "beyond the wood");
    assert!(!ground.sees(&who, (4.5, 26.5)), "deep in it");
    assert!(
        ground.sees(&who, (2.5, 26.5)),
        "its edge, the cell looked at"
    );
    // A row north of it the way east is clear.
    assert!(ground.sees(&standing((0.5, 24.5), EAST), (8.5, 24.5)));
    // Water, which can't be walked on either, is still seen across (the pond, above).
    let shore = standing((16.5, 21.5), EAST);
    assert!(ground.sees(&shore, (23.5, 21.5)));
}
