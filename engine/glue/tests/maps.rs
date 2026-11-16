//! Glue, maps (the walkable village, map build 2; `docs/spec/map.md`; `DECISIONS.md`,
//! 2026-11-15, "map build 2, the map as data"): a game's map read into the parts that use it:
//! the renderer's tile grid, collision, and the grid paths are found on.

use engine_behavior::path::{WALL, astar};
use engine_core::vec::IVec2;
use engine_glue::{map_nav, map_ranks, map_solids, map_tiles};
use engine_map::Map;
use engine_physics::Aabb;
use engine_render::tiles::{EAST, SOUTH, WEST, sides};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Grass with a path across it and a pond, a stall on the path's north side, and a bench that
/// isn't solid.
const VILLAGE: &str = r#"{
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
  "things": [
    { "name": "bakery", "kind": "stall", "at": [1, 0], "size": [2, 1] },
    { "name": "bench", "kind": "seat", "at": [4, 3], "solid": false }
  ]
}"#;

fn village() -> Map {
    Map::parse(VILLAGE).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

#[test]
fn a_maps_ground_is_the_tile_layers_grid() {
    let map = village();
    let tiles = map_tiles(&map);
    assert_eq!((tiles.cols(), tiles.rows()), (6, 4));
    for y in 0..4 {
        for x in 0..6 {
            assert_eq!(tiles.get(x, y), map.ground_at(x, y), "cell {x}, {y}");
        }
    }
    // A ground's rank goes with its index, so the layer cuts the path against the grass.
    let ranks = map_ranks(&map);
    assert_eq!(ranks, [0, 1, 2]);
    assert_eq!(sides(&tiles, &ranks, 4, 1), EAST | WEST);
    // Where the pond lies south of the path the path runs on under it: water ranks above.
    assert_eq!(sides(&tiles, &ranks, 2, 1), EAST | SOUTH | WEST);
}

#[test]
fn what_cannot_be_walked_is_solid() {
    let map = village();
    let solids = map_solids(&map, 1);
    let tiles = solids.tiles().expect("the map's cells");
    for y in 0..4i32 {
        for x in 0..6i32 {
            assert_eq!(
                tiles.is_solid(x, y),
                !map.walkable(x as u32, y as u32),
                "cell {x}, {y}"
            );
        }
    }
    // The pond, and under the stall; not under the bench.
    assert!(tiles.is_solid(2, 2) && tiles.is_solid(1, 0));
    assert!(!tiles.is_solid(4, 3) && !tiles.is_solid(0, 0));
    // A cell is the map's tile across, in world units, from the map's corner.
    assert_eq!(
        tiles.tile_box(2, 2),
        Aabb::new(IVec2 { x: 64, y: 64 }, IVec2 { x: 32, y: 32 })
    );
    assert_eq!(
        tiles.bounds(),
        Aabb::new(IVec2 { x: 0, y: 0 }, IVec2 { x: 192, y: 128 })
    );
}

#[test]
fn paths_are_found_round_what_cannot_be_walked() {
    let map = village();
    let nav = map_nav(&map);
    assert_eq!((nav.width(), nav.height()), (6, 4));
    for y in 0..4u32 {
        for x in 0..6u32 {
            let cost = nav.cost(i64::from(x), i64::from(y));
            if map.walkable(x, y) {
                assert_eq!(cost, 1, "everything open walks the same: {x}, {y}");
            } else {
                assert_eq!(cost, WALL, "cell {x}, {y}");
            }
        }
    }
    // From the south-west corner to the south-east, the pond lies between: the way is up to
    // the path and along it.
    let path = astar(&nav, nav.index(0, 3), nav.index(5, 3), 1_000).expect("a way round");
    assert_eq!(path.nodes.first(), Some(&nav.index(0, 3)));
    assert_eq!(path.nodes.last(), Some(&nav.index(5, 3)));
    let cells: Vec<(u32, u32)> = path.nodes.iter().map(|&node| nav.cell(node)).collect();
    assert!(cells.iter().all(|&(x, y)| map.walkable(x, y)), "{cells:?}");
    assert!(cells.iter().any(|&(_, y)| y == 1), "by the path: {cells:?}");
    // Into the pond there is no way.
    assert!(astar(&nav, nav.index(0, 3), nav.index(2, 2), 1_000).is_err());
}

// --- the view following the player (the walkable village, map build 6; decided Nov 15,
// `DECISIONS.md`: "Close in following the player character that you are moving", a 480 by 270
// view, 15 tiles by about 8 at 32-pixel tiles) ---

use engine_glue::view_following;

#[test]
fn the_view_is_centred_on_the_player_and_kept_within_the_map() {
    // 15 tiles by 8.4375, the owner's view, on the village's 256 by 192.
    let view = (15.0, 8.4375);
    let map = (256, 192);
    // In the middle: centred on the player.
    assert_eq!(view_following((100.0, 50.0), view, map), (92.5, 45.78125));
    // At the map's corners: the view stops at its edges.
    assert_eq!(view_following((1.0, 1.0), view, map), (0.0, 0.0));
    assert_eq!(view_following((255.5, 191.5), view, map), (241.0, 183.5625));
    // On a map smaller than the view, as an inside may be, the map is centred in it.
    assert_eq!(view_following((3.0, 3.0), view, (12, 6)), (-1.5, -1.21875));
}
