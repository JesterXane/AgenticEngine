//! Track B1b, runtime tiles (`DECISIONS.md`, 2026-11-17, "Track B beside lanternfold's ECS port"):
//! tiles and slope tiles set or cleared through `Solids` while the game runs, without rebuilding
//! it, answering as solids built with the edited map would.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SlopeTile, SolidRef, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ALL: u32 = u32::MAX;

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

/// An empty 8 by 4 map of 16-unit tiles at (0, 0).
fn map() -> TileMap {
    TileMap::new(v(0, 0), v(16, 16), 8, 4, 1)
}

#[test]
fn a_tile_set_at_run_time_blocks_and_cleared_lets_through() {
    let mut solids = Solids::new(Vec::new(), Some(map()), 64);
    let probe = Aabb::new(v(36, 20), v(4, 4));
    assert!(!solids.collides(&probe, ALL));
    solids.set_tile(2, 1, true);
    assert_eq!(
        solids.query(&probe, ALL),
        [SolidRef::Tile { row: 1, col: 2 }]
    );
    assert!(solids.tiles().unwrap().is_solid(2, 1));
    solids.set_tile(2, 1, false);
    assert!(!solids.collides(&probe, ALL));
}

#[test]
fn a_slope_tile_set_at_run_time_is_walked() {
    // A floor along row 3 (its top at y 48); a walkable 1-in-2 slope across (3, 2) and (4, 2)
    // rising right; solid tiles beyond it (their top at y 32).
    let mut solids = Solids::new(Vec::new(), Some(map()), 64);
    for col in 0..8 {
        solids.set_tile(col, 3, true);
    }
    for col in 5..8 {
        solids.set_tile(col, 2, true);
    }
    solids.set_slope_tile(3, 2, SlopeTile::Rise2Low);
    solids.set_slope_tile(4, 2, SlopeTile::Rise2High);
    assert_eq!(
        solids.tiles().unwrap().slope(3, 2),
        Some(SlopeTile::Rise2Low)
    );
    let mut actor = Actor::new(v(16, 36), v(8, 12), 1, ALL);
    for _ in 0..80 {
        actor.walk_x(1.0, &solids);
    }
    assert_eq!(actor.pos, v(96, 20), "up the slope onto the tiles");
}

#[test]
#[should_panic(expected = "outside the map")]
fn a_tile_outside_the_map_is_an_error() {
    let mut solids = Solids::new(Vec::new(), Some(map()), 64);
    solids.set_tile(8, 0, true);
}

#[test]
#[should_panic(expected = "no tile map")]
fn solids_without_a_tile_map_have_no_tiles_to_set() {
    let mut solids = Solids::new(Vec::new(), None, 64);
    solids.set_tile(0, 0, true);
}

#[test]
fn random_tile_edits_answer_as_solids_built_with_the_edited_map() {
    let mut rng = Pcg32::new(5, 9);
    let mut solids = Solids::new(Vec::new(), Some(map()), 64);
    let mut edited = map();
    let slopes = [
        SlopeTile::Rise45,
        SlopeTile::Fall45,
        SlopeTile::Rise2Low,
        SlopeTile::Rise2High,
        SlopeTile::Fall2High,
        SlopeTile::Fall2Low,
    ];
    for edit in 0..500 {
        let (col, row) = (rng.below(8) as i32, rng.below(4) as i32);
        match rng.below(3) {
            0 => {
                let slope = slopes[rng.below(6) as usize];
                solids.set_slope_tile(col, row, slope);
                edited.set_slope(col, row, slope);
            }
            k => {
                solids.set_tile(col, row, k == 1);
                edited.set(col, row, k == 1);
            }
        }
        if edit % 10 != 0 {
            continue;
        }
        let rebuilt = Solids::new(Vec::new(), Some(edited.clone()), 64);
        for _ in 0..10 {
            let at = v(rng.below(140) as i32 - 6, rng.below(76) as i32 - 6);
            let probe = Aabb::new(at, v(5, 7));
            assert_eq!(
                solids.query(&probe, ALL),
                rebuilt.query(&probe, ALL),
                "edit {edit}"
            );
            let (mut a, mut b) = (
                Actor::new(at, v(5, 7), 1, ALL),
                Actor::new(at, v(5, 7), 1, ALL),
            );
            let hits = (a.walk_x(19.0, &solids), b.walk_x(19.0, &rebuilt));
            assert_eq!((a.pos, hits.0), (b.pos, hits.1), "edit {edit}");
        }
    }
}
