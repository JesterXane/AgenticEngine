//! M8 step 2: static solids (boxes and a tile map) behind a static grid, queried with a mask.
//! Results come back sorted, so neither iteration order nor cell size changes them.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, SolidId, SolidRef, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const GLASS: u32 = 1 << 1;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn random_box(rng: &mut Pcg32) -> Aabb {
    b(
        range(rng, -40, 140),
        range(rng, -40, 140),
        range(rng, 0, 30),
        range(rng, 0, 30),
    )
}

/// A 10 by 8 map of 10-unit tiles at (-5, 3), with a scattering of solid tiles.
fn tiles(rng: &mut Pcg32, outside_solid: bool) -> TileMap {
    let mut map = TileMap::new(IVec2::new(-5, 3), IVec2::new(10, 10), 10, 8, WALLS);
    for row in 0..8 {
        for col in 0..10 {
            map.set(col, row, rng.below(4) == 0);
        }
    }
    map.outside_solid = outside_solid;
    map
}

fn random_solids(rng: &mut Pcg32, cell: i32, outside_solid: bool) -> Solids {
    let boxes = (0..40)
        .map(|i| SolidBox {
            aabb: random_box(rng),
            layer: if i % 3 == 0 { GLASS } else { WALLS },
            height: None,
        })
        .collect();
    Solids::new(boxes, Some(tiles(rng, outside_solid)), cell)
}

/// Every solid checked one by one.
fn brute_force(solids: &Solids, aabb: &Aabb, mask: u32) -> Vec<SolidRef> {
    let mut out = Vec::new();
    if let Some(map) = solids.tiles()
        && map.layer & mask != 0
    {
        for row in 0..map.rows() as i32 {
            for col in 0..map.cols() as i32 {
                if map.is_solid(col, row) && map.tile_box(col, row).overlaps(aabb) {
                    out.push(SolidRef::Tile { row, col });
                }
            }
        }
    }
    for (i, solid) in solids.boxes().iter().enumerate() {
        if solid.layer & mask != 0 && solid.aabb.overlaps(aabb) {
            out.push(SolidRef::Box(SolidId(i as u32)));
        }
    }
    if let Some(map) = solids.tiles()
        && map.outside_solid
        && map.layer & mask != 0
    {
        let r = map.bounds();
        let (lo, hi) = (aabb.pos, aabb.max());
        if lo.x < r.pos.x || hi.x > r.max().x || lo.y < r.pos.y || hi.y > r.max().y {
            out.push(SolidRef::Outside);
        }
    }
    out
}

#[test]
fn queries_equal_brute_force_on_10000_seeded_cases() {
    let mut rng = Pcg32::new(81, 1);
    for case in 0..10_000 {
        let outside = case % 2 == 0;
        let cell = [1, 4, 16, 50][case % 4];
        let solids = random_solids(&mut rng, cell, outside);
        let query = random_box(&mut rng);
        let mask = [WALLS, GLASS, WALLS | GLASS, 0][rng.below(4) as usize];
        let got = solids.query(&query, mask);
        assert_eq!(got, brute_force(&solids, &query, mask), "case {case}");
        assert_eq!(
            solids.collides(&query, mask),
            !got.is_empty(),
            "case {case}"
        );
    }
}

#[test]
fn results_dont_change_with_cell_size() {
    let mut rng = Pcg32::new(82, 1);
    for case in 0..500 {
        let seed = rng.next_u32() as u64;
        let queries: Vec<Aabb> = (0..20).map(|_| random_box(&mut rng)).collect();
        let answers: Vec<Vec<Vec<SolidRef>>> = [1, 2, 7, 32, 1000]
            .iter()
            .map(|&cell| {
                let solids = random_solids(&mut Pcg32::new(seed, 3), cell, true);
                queries
                    .iter()
                    .map(|q| solids.query(q, WALLS | GLASS))
                    .collect()
            })
            .collect();
        for other in &answers[1..] {
            assert_eq!(other, &answers[0], "case {case}");
        }
    }
}

#[test]
fn results_are_sorted_tiles_then_boxes_then_outside() {
    let mut map = TileMap::new(IVec2::ZERO, IVec2::new(10, 10), 3, 3, WALLS);
    map.set(2, 0, true);
    map.set(0, 1, true);
    map.outside_solid = true;
    let boxes = vec![
        SolidBox {
            aabb: b(0, 0, 30, 30),
            layer: WALLS,
            height: None,
        },
        SolidBox {
            aabb: b(5, 5, 1, 1),
            layer: WALLS,
            height: None,
        },
    ];
    let solids = Solids::new(boxes, Some(map), 8);
    assert_eq!(
        solids.query(&b(-1, 0, 31, 20), WALLS),
        [
            SolidRef::Tile { row: 0, col: 2 },
            SolidRef::Tile { row: 1, col: 0 },
            SolidRef::Box(SolidId(0)),
            SolidRef::Box(SolidId(1)),
            SolidRef::Outside,
        ]
    );
}

#[test]
fn outside_the_map_counts_as_solid_only_when_set() {
    let mut map = TileMap::new(IVec2::ZERO, IVec2::new(16, 16), 4, 4, WALLS);
    let inside = b(0, 0, 64, 64);
    let past_the_right = b(60, 10, 5, 5);
    let far_away = b(-1000, -1000, 5, 5);
    let touching_from_outside = b(64, 0, 5, 5);
    let solids = Solids::new(Vec::new(), Some(map.clone()), 16);
    assert!(!solids.collides(&past_the_right, WALLS));
    assert!(!solids.collides(&far_away, WALLS));

    map.outside_solid = true;
    let solids = Solids::new(Vec::new(), Some(map), 16);
    assert!(!solids.collides(&inside, WALLS));
    assert_eq!(solids.query(&past_the_right, WALLS), [SolidRef::Outside]);
    assert_eq!(solids.query(&far_away, WALLS), [SolidRef::Outside]);
    assert_eq!(
        solids.query(&touching_from_outside, WALLS),
        [SolidRef::Outside],
        "a box wholly outside is in the outside"
    );
    assert!(!solids.collides(&past_the_right, GLASS), "the map's layer");
}

#[test]
fn tile_maps_load_from_rows() {
    let map = TileMap::from_rows(
        IVec2::new(100, 0),
        IVec2::new(8, 4),
        &["#..", ".#.", "..#"],
        WALLS,
    );
    assert_eq!((map.cols(), map.rows()), (3, 3));
    assert!(map.is_solid(0, 0) && map.is_solid(1, 1) && map.is_solid(2, 2));
    assert!(!map.is_solid(1, 0) && !map.is_solid(-1, 0) && !map.is_solid(0, 3));
    assert_eq!(map.tile_box(1, 2), b(108, 8, 8, 4));
    assert_eq!(map.bounds(), b(100, 0, 24, 12));
}

#[test]
fn a_box_only_world_works_without_a_tile_map() {
    let solids = Solids::new(
        vec![SolidBox {
            aabb: b(10, 10, 10, 10),
            layer: WALLS,
            height: None,
        }],
        None,
        4,
    );
    assert_eq!(
        solids.query(&b(15, 15, 1, 1), WALLS),
        [SolidRef::Box(SolidId(0))]
    );
    assert!(solids.query(&b(20, 10, 5, 5), WALLS).is_empty());
    assert!(
        Solids::new(Vec::new(), None, 4)
            .query(&b(0, 0, 5, 5), u32::MAX)
            .is_empty()
    );
}

#[test]
#[should_panic(expected = "cell")]
fn a_cell_size_below_1_is_refused() {
    let _ = Solids::new(Vec::new(), None, 0);
}
