//! M9 step 3 (the design's X-Q1): solids gain an optional height span, and `Solids::cast` finds
//! the first solid a straight move meets. The cast walks the grids cell by cell; the tests
//! check it against every solid tested one by one, which must give the same answer bit for bit.
//!
//! Heights matter only to casts: boxes queries and actors' moves ignore them, so M8's own tests
//! (`solids.rs`, `moves.rs`, `replay.rs`) are unchanged apart from saying `height: None`.
//!
//! The projectile became a sphere on 2026-11-12 (`DECISIONS.md`, "Track G, choices revisited in
//! the M9, M3 and M13 demos", M9 item 6): `Solids::cast_sphere` is checked the same way, and its
//! tests at the end were written before it. The rest were first run on 2026-11-12.

use engine_core::rng::Pcg32;
use engine_core::vec::{IVec2, Vec3};
use engine_physics::{
    Aabb, Box3, CastHit, HeightSpan, SolidBox, SolidId, SolidRef, Solids, TileMap, sweep_box,
    sweep_sphere,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const BRUSH: u32 = 1 << 1;
const POINT: Vec3 = Vec3::ZERO;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn hit(solid: SolidRef, t: f64) -> Option<CastHit> {
    Some(CastHit { solid, t })
}

/// One wall from x = 10 to 12 across y = 0 to 20, with the height given.
fn wall(height: Option<HeightSpan>) -> Solids {
    let solid = SolidBox {
        aabb: b(10, 0, 2, 20),
        layer: WALLS,
        height,
    };
    Solids::new(vec![solid], None, 8)
}

const WALL: SolidRef = SolidRef::Box(SolidId(0));

#[test]
fn a_solid_with_no_height_span_blocks_at_every_height() {
    let solids = wall(None);
    for z in [-1.0e6, 0.0, 5.0, 1.0e6] {
        let got = solids.cast(v(0.0, 10.0, z), v(20.0, 10.0, z), WALLS);
        assert_eq!(got, hit(WALL, 0.5));
    }
    // From the other side it meets the far face.
    let got = solids.cast(v(20.0, 10.0, 3.0), v(4.0, 10.0, 3.0), WALLS);
    assert_eq!(got, hit(WALL, 0.5));
    // Short of it, past its end, or beside it: nothing.
    assert_eq!(
        solids.cast(v(0.0, 10.0, 0.0), v(9.0, 10.0, 0.0), WALLS),
        None
    );
    assert_eq!(
        solids.cast(v(0.0, 10.0, 0.0), v(10.0, 10.0, 0.0), WALLS),
        None
    );
    assert_eq!(
        solids.cast(v(0.0, 25.0, 0.0), v(20.0, 25.0, 0.0), WALLS),
        None
    );
}

#[test]
fn a_height_span_lets_casts_pass_over_and_under() {
    let solids = wall(Some(HeightSpan::new(0, 10)));
    let level = |z: f64| solids.cast(v(0.0, 10.0, z), v(20.0, 10.0, z), WALLS);
    assert_eq!(level(5.0), hit(WALL, 0.5));
    assert_eq!(level(9.999), hit(WALL, 0.5));
    assert_eq!(level(12.0), None);
    assert_eq!(level(-0.001), None);
    // The span is [z0, z1): level with its bottom is inside, level with its top is above.
    assert_eq!(level(0.0), hit(WALL, 0.5));
    assert_eq!(level(10.0), None);
    // A falling path that clears the wall, and one that comes down into its top.
    assert_eq!(
        solids.cast(v(0.0, 10.0, 24.0), v(20.0, 10.0, 4.0), WALLS),
        None
    );
    assert_eq!(
        solids.cast(v(0.0, 10.0, 21.0), v(20.0, 10.0, 1.0), WALLS),
        hit(WALL, 0.55)
    );
    // One that only touches the far top edge on its way down.
    assert_eq!(
        solids.cast(v(0.0, 10.0, 22.0), v(20.0, 10.0, 2.0), WALLS),
        None
    );
    // Straight down onto it from above.
    assert_eq!(
        solids.cast(v(11.0, 10.0, 30.0), v(11.0, 10.0, -10.0), WALLS),
        hit(WALL, 0.5)
    );
    // Heights don't touch M8's 2D answers.
    assert_eq!(solids.query(&b(9, 9, 2, 2), WALLS), [WALL]);
    assert!(solids.collides(&b(9, 9, 2, 2), WALLS));
}

#[test]
fn an_empty_height_span_is_never_hit() {
    let solids = wall(Some(HeightSpan::new(4, 4)));
    assert_eq!(
        solids.cast(v(0.0, 10.0, 4.0), v(20.0, 10.0, 4.0), WALLS),
        None
    );
    assert_eq!(
        solids.cast(v(11.0, 10.0, 30.0), v(11.0, 10.0, -10.0), WALLS),
        None
    );
}

#[test]
#[should_panic(expected = "height")]
fn a_height_span_the_wrong_way_up_is_refused() {
    let _ = HeightSpan::new(10, 0);
}

#[test]
fn the_mask_chooses_what_blocks() {
    // A bush (sight only) in front of a wall (everything).
    let bush = SolidBox {
        aabb: b(4, 0, 2, 20),
        layer: BRUSH,
        height: Some(HeightSpan::new(0, 3)),
    };
    let stone = SolidBox {
        aabb: b(10, 0, 2, 20),
        layer: WALLS,
        height: None,
    };
    let solids = Solids::new(vec![bush, stone], None, 4);
    let (from, to) = (v(0.0, 10.0, 1.0), v(20.0, 10.0, 1.0));
    assert_eq!(
        solids.cast(from, to, WALLS),
        hit(SolidRef::Box(SolidId(1)), 0.5)
    );
    assert_eq!(
        solids.cast(from, to, BRUSH),
        hit(SolidRef::Box(SolidId(0)), 0.2)
    );
    assert_eq!(
        solids.cast(from, to, WALLS | BRUSH),
        hit(SolidRef::Box(SolidId(0)), 0.2)
    );
    assert_eq!(solids.cast(from, to, 0), None);
    assert_eq!(solids.cast(from, to, 1 << 5), None);
}

#[test]
fn a_cast_that_starts_inside_a_solid_is_blocked_at_once() {
    let solids = wall(None);
    assert_eq!(
        solids.cast(v(11.0, 10.0, 0.0), v(30.0, 10.0, 0.0), WALLS),
        hit(WALL, 0.0)
    );
    // A cast of no length is a point test.
    let inside = v(11.0, 10.0, 0.0);
    assert_eq!(solids.cast(inside, inside, WALLS), hit(WALL, 0.0));
    let outside = v(9.0, 10.0, 0.0);
    assert_eq!(solids.cast(outside, outside, WALLS), None);
    // On a face, going in counts and going out doesn't.
    assert_eq!(
        solids.cast(v(10.0, 10.0, 0.0), v(11.0, 10.0, 0.0), WALLS),
        hit(WALL, 0.0)
    );
    assert_eq!(
        solids.cast(v(10.0, 10.0, 0.0), v(9.0, 10.0, 0.0), WALLS),
        None
    );
}

#[test]
fn tiles_block_casts_with_the_maps_layer_and_height() {
    let rows = ["....#", ".....", "..#.."];
    let mut map = TileMap::from_rows(IVec2::new(0, 0), IVec2::new(8, 8), &rows, WALLS);
    let solids = Solids::new(Vec::new(), Some(map.clone()), 8);
    // Along the top row, at y = 4: the tile at column 4 starts at x = 32.
    let (from, to) = (v(0.0, 4.0, 1.0), v(64.0, 4.0, 1.0));
    assert_eq!(
        solids.cast(from, to, WALLS),
        hit(SolidRef::Tile { row: 0, col: 4 }, 0.5)
    );
    assert_eq!(solids.cast(from, to, BRUSH), None);
    // Down the middle column, at x = 20: the tile at row 2 starts at y = 16.
    assert_eq!(
        solids.cast(v(20.0, 0.0, 1.0), v(20.0, 32.0, 1.0), WALLS),
        hit(SolidRef::Tile { row: 2, col: 2 }, 0.5)
    );
    // The empty middle row, between the two solid tiles, is clear.
    assert_eq!(
        solids.cast(v(0.0, 12.0, 1.0), v(40.0, 12.0, 1.0), WALLS),
        None
    );
    // The map's height span applies to every tile.
    map.height = Some(HeightSpan::new(0, 6));
    let solids = Solids::new(Vec::new(), Some(map), 8);
    assert_eq!(
        solids.cast(from, to, WALLS),
        hit(SolidRef::Tile { row: 0, col: 4 }, 0.5)
    );
    assert_eq!(
        solids.cast(v(0.0, 4.0, 7.0), v(64.0, 4.0, 7.0), WALLS),
        None
    );
}

#[test]
fn the_outside_of_a_map_blocks_casts_when_it_is_solid() {
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(8, 8), 4, 4, WALLS);
    let (from, to) = (v(16.0, 16.0, 1.0), v(48.0, 16.0, 1.0));
    let solids = Solids::new(Vec::new(), Some(map.clone()), 8);
    assert_eq!(solids.cast(from, to, WALLS), None);

    map.outside_solid = true;
    let solids = Solids::new(Vec::new(), Some(map.clone()), 8);
    // The map ends at x = 32, halfway along.
    assert_eq!(solids.cast(from, to, WALLS), hit(SolidRef::Outside, 0.5));
    assert_eq!(solids.cast(from, to, BRUSH), None);
    // Toward the other three sides.
    assert_eq!(
        solids.cast(from, v(-16.0, 16.0, 1.0), WALLS),
        hit(SolidRef::Outside, 0.5)
    );
    assert_eq!(
        solids.cast(from, v(16.0, 48.0, 1.0), WALLS),
        hit(SolidRef::Outside, 0.5)
    );
    assert_eq!(
        solids.cast(from, v(16.0, -16.0, 1.0), WALLS),
        hit(SolidRef::Outside, 0.5)
    );
    // Staying inside the map meets nothing; starting outside it is blocked at once.
    assert_eq!(solids.cast(from, v(30.0, 30.0, 1.0), WALLS), None);
    assert_eq!(
        solids.cast(v(40.0, 16.0, 1.0), from, WALLS),
        hit(SolidRef::Outside, 0.0)
    );
    // With a height span on the map, a cast can leave over the top.
    map.height = Some(HeightSpan::new(0, 5));
    let solids = Solids::new(Vec::new(), Some(map), 8);
    assert_eq!(solids.cast(from, to, WALLS), hit(SolidRef::Outside, 0.5));
    assert_eq!(
        solids.cast(v(16.0, 16.0, 8.0), v(48.0, 16.0, 8.0), WALLS),
        None
    );
}

#[test]
fn solids_met_at_the_same_time_name_the_smallest_ref() {
    // A tile, two boxes and the outside all begin at x = 8.
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(8, 8), 1, 1, WALLS);
    map.outside_solid = true;
    let boxes = |layers: [u32; 2]| {
        vec![
            SolidBox {
                aabb: b(8, 0, 4, 8),
                layer: layers[0],
                height: None,
            },
            SolidBox {
                aabb: b(8, 0, 9, 8),
                layer: layers[1],
                height: None,
            },
        ]
    };
    let (from, to) = (v(4.0, 4.0, 0.0), v(12.0, 4.0, 0.0));
    let solids = Solids::new(boxes([BRUSH, BRUSH]), Some(map.clone()), 8);
    assert_eq!(
        solids.cast(from, to, BRUSH),
        hit(SolidRef::Box(SolidId(0)), 0.5)
    );
    assert_eq!(
        solids.cast(from, to, WALLS | BRUSH),
        hit(SolidRef::Box(SolidId(0)), 0.5)
    );
    assert_eq!(solids.cast(from, to, WALLS), hit(SolidRef::Outside, 0.5));
    let solids = Solids::new(boxes([WALLS, BRUSH]), Some(map.clone()), 8);
    assert_eq!(
        solids.cast(from, to, BRUSH),
        hit(SolidRef::Box(SolidId(1)), 0.5)
    );
    // A solid tile beside the map's only tile can't exist, so put the cast inside a two-tile
    // map: the tile and a box share a face.
    let mut two = TileMap::new(IVec2::new(0, 0), IVec2::new(8, 8), 2, 1, WALLS);
    two.set(1, 0, true);
    let solids = Solids::new(boxes([WALLS, WALLS]), Some(two), 8);
    assert_eq!(
        solids.cast(from, to, WALLS),
        hit(SolidRef::Tile { row: 0, col: 1 }, 0.5)
    );
}

#[test]
fn a_mover_with_size_is_blocked_sooner_and_by_things_a_point_slips_past() {
    let solids = wall(Some(HeightSpan::new(0, 10)));
    let (from, to) = (v(0.0, 10.0, 5.0), v(20.0, 10.0, 5.0));
    let half = v(1.0, 1.0, 1.0);
    assert_eq!(solids.cast_box(from, to, half, WALLS), hit(WALL, 0.45));
    assert_eq!(
        solids.cast_box(from, to, POINT, WALLS),
        solids.cast(from, to, WALLS)
    );
    // Past the wall's end at y = 20, half a unit clear.
    let (from, to) = (v(0.0, 20.5, 5.0), v(20.0, 20.5, 5.0));
    assert_eq!(solids.cast(from, to, WALLS), None);
    assert_eq!(solids.cast_box(from, to, half, WALLS), hit(WALL, 0.45));
    // Over its top, half a unit clear.
    let (from, to) = (v(0.0, 10.0, 10.5), v(20.0, 10.0, 10.5));
    assert_eq!(solids.cast(from, to, WALLS), None);
    assert_eq!(solids.cast_box(from, to, half, WALLS), hit(WALL, 0.45));
    // A mover with height resting exactly on the top only touches it.
    let (from, to) = (v(0.0, 10.0, 11.0), v(20.0, 10.0, 11.0));
    assert_eq!(solids.cast_box(from, to, half, WALLS), None);
}

const INF: f64 = f64::INFINITY;

/// The 3D box of a solid as the cast should see it for a move from `from` to `to`: the
/// footprint, times the height span or every height. A mover with no height moving level at
/// exactly `z0` is inside the half-open span, so the box has no bottom for it.
fn box3(aabb: &Aabb, height: Option<HeightSpan>, from: Vec3, to: Vec3, half: Vec3) -> Box3 {
    let (lo, hi) = (aabb.pos, aabb.max());
    let (mut z0, z1) = match height {
        Some(h) => (h.z0 as f64, h.z1 as f64),
        None => (-INF, INF),
    };
    if from.z == to.z && half.z == 0.0 && from.z == z0 {
        z0 = -INF;
    }
    Box3::new(
        v(lo.x as f64, lo.y as f64, z0),
        v(hi.x as f64, hi.y as f64, z1),
    )
}

/// Every solid tested one by one.
fn brute_force(solids: &Solids, from: Vec3, to: Vec3, half: Vec3, mask: u32) -> Option<CastHit> {
    brute_force_with(solids, from, to, half, mask, |shape| {
        sweep_box(from, to, half, shape, Vec3::ZERO)
    })
}

/// Every solid tested one by one with `sweep`; `half` is the mover's size as `box3` reads it.
fn brute_force_with(
    solids: &Solids,
    from: Vec3,
    to: Vec3,
    half: Vec3,
    mask: u32,
    sweep: impl Fn(&Box3) -> Option<f64>,
) -> Option<CastHit> {
    let mut best: Option<CastHit> = None;
    let mut offer = |solid: SolidRef, t: Option<f64>| {
        if let Some(t) = t
            && best.is_none_or(|b| t < b.t || (t == b.t && solid < b.solid))
        {
            best = Some(CastHit { solid, t });
        }
    };
    if let Some(map) = solids.tiles()
        && map.layer & mask != 0
    {
        for row in 0..map.rows() as i32 {
            for col in 0..map.cols() as i32 {
                if map.is_solid(col, row) {
                    let shape = box3(&map.tile_box(col, row), map.height, from, to, half);
                    offer(SolidRef::Tile { row, col }, sweep(&shape));
                }
            }
        }
        if map.outside_solid {
            let inside = box3(&map.bounds(), map.height, from, to, half);
            let (lo, hi) = (inside.min, inside.max);
            let sides = [
                Box3::new(v(-INF, -INF, lo.z), v(lo.x, INF, hi.z)),
                Box3::new(v(hi.x, -INF, lo.z), v(INF, INF, hi.z)),
                Box3::new(v(-INF, -INF, lo.z), v(INF, lo.y, hi.z)),
                Box3::new(v(-INF, hi.y, lo.z), v(INF, INF, hi.z)),
            ];
            for side in sides {
                offer(SolidRef::Outside, sweep(&side));
            }
        }
    }
    for (i, solid) in solids.boxes().iter().enumerate() {
        if solid.layer & mask != 0 {
            let shape = box3(&solid.aabb, solid.height, from, to, half);
            offer(SolidRef::Box(SolidId(i as u32)), sweep(&shape));
        }
    }
    best
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn random_height(rng: &mut Pcg32) -> Option<HeightSpan> {
    if rng.below(3) == 0 {
        None
    } else {
        let z0 = range(rng, -5, 15);
        Some(HeightSpan::new(z0, z0 + range(rng, 0, 20)))
    }
}

/// 40 boxes and a 10 by 8 map of 10-unit tiles at (-5, 3), as M8's solids tests use, with
/// height spans on two thirds of them.
fn random_solids(rng: &mut Pcg32, cell: i32, outside_solid: bool) -> Solids {
    let boxes = (0..40)
        .map(|i| SolidBox {
            aabb: b(
                range(rng, -40, 140),
                range(rng, -40, 140),
                range(rng, 0, 30),
                range(rng, 0, 30),
            ),
            layer: if i % 3 == 0 { BRUSH } else { WALLS },
            height: random_height(rng),
        })
        .collect();
    let mut map = TileMap::new(IVec2::new(-5, 3), IVec2::new(10, 10), 10, 8, WALLS);
    for row in 0..8 {
        for col in 0..10 {
            map.set(col, row, rng.below(6) == 0);
        }
    }
    map.outside_solid = outside_solid;
    map.height = random_height(rng);
    Solids::new(boxes, Some(map), cell)
}

/// A random move: usually anywhere, sometimes on whole units (so that it runs along cell edges
/// and through cell corners), sometimes level, sometimes of no length.
fn random_move(rng: &mut Pcg32) -> (Vec3, Vec3, Vec3) {
    let whole = rng.below(4) == 0;
    let point = |rng: &mut Pcg32| {
        if whole {
            v(
                range(rng, -60, 160) as f64,
                range(rng, -60, 160) as f64,
                range(rng, -10, 40) as f64,
            )
        } else {
            v(
                rng.range_f64(-60.0, 160.0),
                rng.range_f64(-60.0, 160.0),
                rng.range_f64(-10.0, 40.0),
            )
        }
    };
    let from = point(rng);
    let mut to = point(rng);
    match rng.below(8) {
        0 => to.z = from.z,
        1 => to = from,
        2 => to.x = from.x,
        3 => to.y = from.y,
        _ => {}
    }
    let half = match rng.below(4) {
        0 => v(
            rng.range_f64(0.0, 4.0),
            rng.range_f64(0.0, 4.0),
            rng.range_f64(0.0, 4.0),
        ),
        1 => v(1.0, 1.0, 1.0),
        _ => POINT,
    };
    (from, to, half)
}

fn same(a: Option<CastHit>, b: Option<CastHit>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.solid == b.solid && a.t.to_bits() == b.t.to_bits(),
        _ => false,
    }
}

#[test]
fn casts_equal_brute_force_on_10000_seeded_cases() {
    let mut rng = Pcg32::new(1621, 11);
    let (mut hits, mut misses) = (0, 0);
    for case in 0..10_000 {
        let outside = case % 4 == 0;
        let cell = [1, 4, 16, 50][case % 4];
        let solids = random_solids(&mut rng, cell, outside);
        let (from, to, half) = random_move(&mut rng);
        let mask = [WALLS, BRUSH, WALLS | BRUSH, WALLS | BRUSH, 0][rng.below(5) as usize];
        let got = solids.cast_box(from, to, half, mask);
        let expected = brute_force(&solids, from, to, half, mask);
        assert!(
            same(got, expected),
            "case {case}: {got:?} against {expected:?} for {from:?} to {to:?}, half {half:?}"
        );
        if half == POINT {
            assert!(same(solids.cast(from, to, mask), expected), "case {case}");
        }
        if let Some(h) = got {
            hits += 1;
            assert!((0.0..=1.0).contains(&h.t), "case {case}");
        } else {
            misses += 1;
        }
    }
    assert!(hits >= 500 && misses >= 500, "{hits} hits, {misses} misses");
}

#[test]
fn casts_dont_change_with_cell_size() {
    let mut rng = Pcg32::new(1621, 12);
    for case in 0..500 {
        let seed = rng.next_u32() as u64;
        let moves: Vec<(Vec3, Vec3, Vec3)> = (0..20).map(|_| random_move(&mut rng)).collect();
        let answers: Vec<Vec<Option<CastHit>>> = [1, 2, 7, 32, 1000]
            .iter()
            .map(|&cell| {
                let solids = random_solids(&mut Pcg32::new(seed, 3), cell, true);
                moves
                    .iter()
                    .map(|&(from, to, half)| solids.cast_box(from, to, half, WALLS | BRUSH))
                    .collect()
            })
            .collect();
        for other in &answers[1..] {
            for (a, b) in other.iter().zip(&answers[0]) {
                assert!(same(*a, *b), "case {case}: {a:?} against {b:?}");
            }
        }
    }
}

#[test]
fn long_casts_across_a_big_map_equal_brute_force() {
    // A 60 by 40 map of 5-unit tiles and 200 boxes spread over it: casts cross many cells.
    let mut rng = Pcg32::new(1621, 13);
    let mut map = TileMap::new(IVec2::new(-20, -30), IVec2::new(5, 5), 60, 40, WALLS);
    for row in 0..40 {
        for col in 0..60 {
            map.set(col, row, rng.below(40) == 0);
        }
    }
    map.outside_solid = true;
    map.height = Some(HeightSpan::new(0, 12));
    let boxes = (0..200)
        .map(|_| SolidBox {
            aabb: b(
                range(&mut rng, -40, 300),
                range(&mut rng, -50, 190),
                range(&mut rng, 0, 9),
                range(&mut rng, 0, 9),
            ),
            layer: BRUSH,
            height: random_height(&mut rng),
        })
        .collect();
    let solids = Solids::new(boxes, Some(map), 6);
    for case in 0..2_000 {
        let whole = case % 3 == 0;
        let point = |rng: &mut Pcg32| {
            let p = v(
                rng.range_f64(-60.0, 320.0),
                rng.range_f64(-70.0, 210.0),
                rng.range_f64(-2.0, 16.0),
            );
            if whole {
                v(p.x.floor(), p.y.floor(), p.z.floor())
            } else {
                p
            }
        };
        let (from, to) = (point(&mut rng), point(&mut rng));
        let half = if case % 5 == 0 {
            v(0.5, 0.5, 0.5)
        } else {
            POINT
        };
        let mask = [WALLS, BRUSH, WALLS | BRUSH][case % 3];
        let got = solids.cast_box(from, to, half, mask);
        let expected = brute_force(&solids, from, to, half, mask);
        assert!(
            same(got, expected),
            "case {case}: {got:?} against {expected:?} for {from:?} to {to:?}"
        );
    }
}

#[test]
fn a_world_with_no_solids_blocks_nothing() {
    let solids = Solids::new(Vec::new(), None, 4);
    assert_eq!(
        solids.cast(v(0.0, 0.0, 0.0), v(100.0, 50.0, 3.0), u32::MAX),
        None
    );
}

// ---- The sphere (2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos") -----

#[test]
fn a_sphere_of_no_radius_casts_as_a_point_at_both_ends_of_a_span() {
    let solids = wall(Some(HeightSpan::new(0, 10)));
    let level = |z: f64| solids.cast_sphere(v(0.0, 10.0, z), v(20.0, 10.0, z), 0.0, WALLS);
    // [z0, z1): level with the bottom is blocked, level with the top passes over.
    assert_eq!(level(0.0), hit(WALL, 0.5));
    assert_eq!(level(10.0), None);
    assert_eq!(level(5.0), hit(WALL, 0.5));
    assert_eq!(level(-0.001), None);
}

#[test]
fn a_sphere_is_blocked_while_it_reaches_into_a_span() {
    let solids = wall(Some(HeightSpan::new(0, 10)));
    let level = |z: f64| solids.cast_sphere(v(0.0, 10.0, z), v(20.0, 10.0, z), 0.5, WALLS);
    // Its centre at either end of the span: half of it is in the wall.
    assert_eq!(level(0.0), hit(WALL, 0.475));
    assert_eq!(level(10.0), hit(WALL, 0.475));
    // A radius clear of either end it only touches; a little nearer, it meets the rounded edge.
    assert_eq!(level(-0.5), None);
    assert_eq!(level(10.5), None);
    let near = |gap: f64| (10.0 - (0.25 - gap * gap).sqrt()) / 20.0;
    let low = level(-0.4).unwrap();
    assert_eq!(low.solid, WALL);
    assert!((low.t - near(0.4)).abs() < 1.0e-15, "{low:?}");
    let high = level(10.4).unwrap();
    assert!((high.t - near(0.4)).abs() < 1.0e-15, "{high:?}");
}

#[test]
fn a_sphere_slips_past_corners_a_cube_is_caught_on() {
    let solids = wall(Some(HeightSpan::new(0, 10)));
    let r = 1.0;
    let cube = v(r, r, r);
    // Head on, as the cube.
    let (from, to) = (v(0.0, 10.0, 5.0), v(20.0, 10.0, 5.0));
    assert_eq!(solids.cast_sphere(from, to, r, WALLS), hit(WALL, 0.45));
    // Past the wall's end at y = 20, half a unit clear: the cube's corner catches at x = 9, the
    // sphere meets the rounded edge later.
    let edge = (10.0 - 0.75f64.sqrt()) / 20.0;
    let (from, to) = (v(0.0, 20.5, 5.0), v(20.0, 20.5, 5.0));
    assert_eq!(solids.cast_box(from, to, cube, WALLS), hit(WALL, 0.45));
    let got = solids.cast_sphere(from, to, r, WALLS).unwrap();
    assert!((got.t - edge).abs() < 1.0e-15, "{got:?}");
    // Over its top, half a unit clear: the same.
    let (from, to) = (v(0.0, 10.0, 10.5), v(20.0, 10.0, 10.5));
    let got = solids.cast_sphere(from, to, r, WALLS).unwrap();
    assert!((got.t - edge).abs() < 1.0e-15, "{got:?}");
    // Past the top corner of the wall's end, 0.8 clear on both: the cube is caught, and the
    // sphere, 0.8 * sqrt(2) = 1.13 from the edge, is not.
    let (from, to) = (v(0.0, 20.8, 10.8), v(20.0, 20.8, 10.8));
    assert!(solids.cast_box(from, to, cube, WALLS).is_some());
    assert_eq!(solids.cast_sphere(from, to, r, WALLS), None);
}

#[test]
fn a_fast_sphere_cannot_tunnel_through_a_thin_wall() {
    // A wall one unit thick and a shot crossing 400 units in one cast.
    let thin = SolidBox {
        aabb: b(0, -5, 1, 10),
        layer: WALLS,
        height: None,
    };
    let solids = Solids::new(vec![thin], None, 8);
    let got = solids.cast_sphere(v(-200.0, 0.0, 1.0), v(200.0, 0.0, 1.0), 0.05, WALLS);
    assert_eq!(got, hit(WALL, (-0.05 + 200.0) / 400.0));
}

/// Every solid tested one by one, for a sphere.
fn brute_force_sphere(
    solids: &Solids,
    from: Vec3,
    to: Vec3,
    radius: f64,
    mask: u32,
) -> Option<CastHit> {
    // The level rule of `box3` is for movers of no height, and a sphere has none only at zero.
    let flat = if radius == 0.0 {
        POINT
    } else {
        v(0.0, 0.0, 1.0)
    };
    brute_force_with(solids, from, to, flat, mask, |shape| {
        sweep_sphere(from, to, radius, shape, Vec3::ZERO)
    })
}

#[test]
fn sphere_casts_equal_brute_force_on_10000_seeded_cases() {
    let mut rng = Pcg32::new(1621, 14);
    let (mut hits, mut misses) = (0, 0);
    for case in 0..10_000 {
        let outside = case % 4 == 0;
        let cell = [1, 4, 16, 50][case % 4];
        let solids = random_solids(&mut rng, cell, outside);
        let (from, to, _) = random_move(&mut rng);
        let radius = match rng.below(4) {
            0 => 0.0,
            1 => 1.0,
            _ => rng.range_f64(0.0, 4.0),
        };
        let mask = [WALLS, BRUSH, WALLS | BRUSH, WALLS | BRUSH, 0][rng.below(5) as usize];
        let got = solids.cast_sphere(from, to, radius, mask);
        let expected = brute_force_sphere(&solids, from, to, radius, mask);
        assert!(
            same(got, expected),
            "case {case}: {got:?} against {expected:?} for {from:?} to {to:?}, radius {radius}"
        );
        if radius == 0.0 {
            assert!(same(solids.cast(from, to, mask), got), "case {case}");
        }
        if let Some(h) = got {
            hits += 1;
            assert!((0.0..=1.0).contains(&h.t), "case {case}");
        } else {
            misses += 1;
        }
    }
    assert!(hits >= 500 && misses >= 500, "{hits} hits, {misses} misses");
}

#[test]
fn sphere_casts_dont_change_with_cell_size() {
    let mut rng = Pcg32::new(1621, 15);
    for case in 0..300 {
        let seed = rng.next_u32() as u64;
        let moves: Vec<(Vec3, Vec3, f64)> = (0..20)
            .map(|_| {
                let (from, to, _) = random_move(&mut rng);
                (from, to, rng.range_f64(0.0, 4.0))
            })
            .collect();
        let answers: Vec<Vec<Option<CastHit>>> = [1, 2, 7, 32, 1000]
            .iter()
            .map(|&cell| {
                let solids = random_solids(&mut Pcg32::new(seed, 3), cell, true);
                moves
                    .iter()
                    .map(|&(from, to, r)| solids.cast_sphere(from, to, r, WALLS | BRUSH))
                    .collect()
            })
            .collect();
        for other in &answers[1..] {
            for (a, b) in other.iter().zip(&answers[0]) {
                assert!(same(*a, *b), "case {case}: {a:?} against {b:?}");
            }
        }
    }
}
