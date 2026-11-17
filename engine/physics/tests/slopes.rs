//! Slopes: ground lines and slope tiles (`docs/spec/physics.md`, "Slopes"; `DECISIONS.md`,
//! 2026-11-16 and 2026-11-17, "Track G, M8: slopes"). y grows downward.

use engine_core::rng::Pcg32;
use engine_core::vec::IVec2;
use engine_physics::{
    Actor, GroundLine, SlopeTile, SolidBox, SolidId, SolidRef, Solids, TileMap, walkable,
};

const ALL: u32 = u32::MAX;

fn v(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

/// A floor of 16-unit tiles along row 4 (y 64 to 80), with `slopes` set on row 3 and solid tiles
/// under any higher ground.
fn tiles(slopes: &[(i32, SlopeTile)], solid: &[(i32, i32)]) -> Solids {
    let mut map = TileMap::new(v(0, 0), v(16, 16), 20, 6, 1);
    for col in 0..20 {
        map.set(col, 4, true);
    }
    for &(col, row) in solid {
        map.set(col, row, true);
    }
    for &(col, slope) in slopes {
        map.set_slope(col, 3, slope);
    }
    Solids::new(Vec::new(), Some(map), 32)
}

#[test]
fn thirty_degrees_is_the_walkable_limit_exactly() {
    assert!(walkable(v(2, 1)), "1 in 2, 26.6°");
    assert!(walkable(v(3, -1)), "1 in 3, falling");
    assert!(walkable(v(1, 0)), "flat");
    assert!(!walkable(v(1, 1)), "45°");
    // tan 30° is 0.57735: 1000 over 1732 is just steeper, over 1733 just gentler.
    assert!(!walkable(v(1732, 1000)));
    assert!(walkable(v(1733, 1000)));
}

#[test]
fn a_one_in_two_slope_is_walked_up_without_a_hit() {
    // Rising over columns 5 and 6 to a ledge of solid tiles on row 3 from column 7.
    let ledge: Vec<(i32, i32)> = (7..20).map(|c| (c, 3)).collect();
    let solids = tiles(
        &[(5, SlopeTile::Rise2Low), (6, SlopeTile::Rise2High)],
        &ledge,
    );
    let mut actor = Actor::new(v(16, 48), v(8, 16), 1, ALL);
    let start_y = actor.pos.y;
    for _ in 0..150 {
        assert_eq!(actor.walk_x(1.0, &solids), None, "at {:?}", actor.pos);
        assert!(!solids.collides(&actor.aabb(), ALL));
    }
    assert!(actor.pos.x >= 150, "the same speed as on the flat");
    assert_eq!(actor.pos.y, start_y - 16, "one tile up, on the ledge");
    assert!(actor.ground(&solids).is_some_and(|g| g.steep.is_none()));
}

#[test]
fn a_45_degree_slope_stops_a_walk_and_is_slid_down() {
    let solids = tiles(&[(5, SlopeTile::Rise45)], &[]);
    let mut actor = Actor::new(v(60, 48), v(8, 16), 1, ALL);
    let mut hit = None;
    for _ in 0..40 {
        hit = hit.or(actor.walk_x(1.0, &solids));
    }
    assert!(
        matches!(hit, Some(h) if h.solid == SolidRef::Tile { row: 3, col: 5 }),
        "{hit:?}"
    );
    // Standing on its face: it rises toward +x, so down it is toward -x.
    let mut on = Actor::new(v(85, 0), v(8, 16), 1, ALL);
    on.move_y(200.0, &solids);
    let ground = on.ground(&solids).expect("stands on the slope");
    let down = ground.steep.expect("too steep to stand");
    assert!(down.x < 0 && down.y > 0, "{down:?}");
}

#[test]
fn a_ground_line_is_walked_down_and_up_keeping_the_feet_on_it() {
    // A valley: down 1 in 3 from x 0 to 300, then up 1 in 2 to 400, all walkable.
    let line = GroundLine::new(vec![v(0, 100), v(300, 200), v(400, 150)], 1);
    let solids = Solids::new(Vec::new(), None, 32).with_lines(vec![line]);
    let mut actor = Actor::new(v(10, 0), v(10, 20), 1, ALL);
    actor.move_y(500.0, &solids);
    assert!(actor.ground(&solids).is_some());
    for _ in 0..370 {
        assert_eq!(actor.walk_x(1.0, &solids), None, "at {:?}", actor.pos);
        assert!(!solids.collides(&actor.aabb(), ALL));
        assert!(
            actor.ground(&solids).is_some(),
            "left the ground at {:?}",
            actor.pos
        );
    }
}

#[test]
fn a_ground_line_is_solid_below_and_a_wall_from_the_side() {
    // A step up: flat at 100, then a 60° rise to 50, then flat.
    let line = GroundLine::new(vec![v(0, 100), v(100, 100), v(130, 48), v(300, 48)], 1);
    let solids = Solids::new(Vec::new(), None, 32).with_lines(vec![line]);
    let mut actor = Actor::new(v(60, 80), v(10, 20), 1, ALL);
    let mut hit = None;
    for _ in 0..80 {
        hit = hit.or(actor.walk_x(1.0, &solids));
    }
    assert!(
        matches!(hit, Some(h) if matches!(h.solid, SolidRef::Line { line: 0, .. })),
        "{hit:?}"
    );
    // Deep below the line is solid too.
    assert!(solids.collides(&engine_physics::Aabb::new(v(200, 400), v(4, 4)), ALL));
    assert!(!solids.collides(&engine_physics::Aabb::new(v(200, 20), v(4, 4)), ALL));
}

#[test]
fn lines_sort_after_boxes_and_before_the_outside() {
    let floor = SolidBox {
        aabb: engine_physics::Aabb::new(v(0, 100), v(50, 10)),
        layer: 1,
        height: None,
    };
    let line = GroundLine::new(vec![v(0, 95), v(50, 95)], 1);
    let solids = Solids::new(vec![floor], None, 32).with_lines(vec![line]);
    let found = solids.query(&engine_physics::Aabb::new(v(10, 90), v(10, 20)), ALL);
    assert_eq!(
        found,
        [
            SolidRef::Box(SolidId(0)),
            SolidRef::Line {
                line: 0,
                segment: 0
            }
        ]
    );
}

#[test]
fn moves_and_walks_never_end_inside_a_slope() {
    let line = GroundLine::new(
        vec![
            v(0, 300),
            v(120, 260),
            v(200, 300),
            v(260, 200),
            v(400, 240),
        ],
        1,
    );
    let mut map = TileMap::new(v(0, 300), v(16, 16), 25, 3, 1);
    let kinds = [
        SlopeTile::Rise45,
        SlopeTile::Fall45,
        SlopeTile::Rise2Low,
        SlopeTile::Rise2High,
        SlopeTile::Fall2High,
        SlopeTile::Fall2Low,
    ];
    for col in 0..25 {
        map.set(col, 2, true);
        map.set_slope(col, 1, kinds[col as usize % kinds.len()]);
    }
    let solids = Solids::new(Vec::new(), Some(map), 32).with_lines(vec![line]);
    let mut rng = Pcg32::new(0x51_09e5, 1);
    let mut cases = 0;
    while cases < 1000 {
        let pos = v((rng.next_u32() % 380) as i32, (rng.next_u32() % 320) as i32);
        let mut actor = Actor::new(pos, v(8, 14), 1, ALL);
        if solids.collides(&actor.aabb(), ALL) {
            continue;
        }
        cases += 1;
        for _ in 0..10 {
            let dx = (rng.next_u32() % 2001) as f64 / 100.0 - 10.0;
            let dy = (rng.next_u32() % 2001) as f64 / 100.0 - 10.0;
            if rng.next_u32().is_multiple_of(2) {
                actor.walk_x(dx, &solids);
            } else {
                actor.move_x(dx, &solids);
            }
            actor.move_y(dy, &solids);
            assert!(
                !solids.collides(&actor.aabb(), ALL),
                "inside a solid at {:?}",
                actor.pos
            );
        }
    }
}

#[test]
fn a_slope_tiles_outline_runs_along_its_bottom_up_its_sides_and_across_its_top() {
    // Track A step 2: the debug overlay draws slope tiles from this outline.
    let mut map = TileMap::new(v(0, 0), v(16, 16), 4, 2, 1);
    map.set_slope(1, 1, SlopeTile::Rise45);
    map.set_slope(2, 1, SlopeTile::Rise2Low);
    // Bottom left, the top at the left side, the top at the right side, bottom right.
    assert_eq!(
        map.slope_outline(1, 1),
        Some([(16.0, 32.0), (16.0, 32.0), (32.0, 16.0), (32.0, 32.0)])
    );
    assert_eq!(
        map.slope_outline(2, 1),
        Some([(32.0, 32.0), (32.0, 32.0), (48.0, 24.0), (48.0, 32.0)])
    );
    assert_eq!(map.slope_outline(0, 1), None, "not a slope tile");
    assert_eq!(map.slope_outline(9, 9), None, "outside the map");
}
