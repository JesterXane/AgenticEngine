//! M8 step 3: an actor's `move_x` and `move_y` with an f64 remainder (Thorson, "Celeste &
//! TowerFall Physics"), swept per axis and checked against unit-by-unit moves as the reference.

use engine_core::rng::Pcg32;
use engine_core::vec::{IVec2, Vec2};
use engine_physics::{Aabb, Actor, Hit, SolidBox, SolidId, SolidRef, Solids, TileMap, Touch};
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

fn random_solids(rng: &mut Pcg32) -> Solids {
    let mut map = TileMap::new(IVec2::new(0, 0), IVec2::new(8, 8), 16, 12, WALLS);
    for row in 0..12 {
        for col in 0..16 {
            map.set(col, row, rng.below(6) == 0);
        }
    }
    map.outside_solid = rng.below(2) == 0;
    let boxes = (0..12)
        .map(|i| SolidBox {
            aabb: b(
                range(rng, -10, 130),
                range(rng, -10, 100),
                range(rng, 0, 20),
                range(rng, 0, 20),
            ),
            layer: if i % 4 == 0 { GLASS } else { WALLS },
            height: None,
        })
        .collect();
    Solids::new(boxes, Some(map), [1, 5, 16, 64][rng.below(4) as usize])
}

fn random_actor(rng: &mut Pcg32) -> Actor {
    let mut actor = Actor::new(
        IVec2::new(range(rng, -20, 150), range(rng, -20, 120)),
        IVec2::new(range(rng, 0, 14), range(rng, 0, 14)),
        0,
        [WALLS, GLASS, WALLS | GLASS][rng.below(3) as usize],
    );
    actor.remainder = Vec2::new(rng.next_f64(), rng.next_f64());
    actor
}

/// Thorson's move: one unit at a time, stopping before the first unit that would overlap a
/// solid, which the hit names (the smallest when several are met at once).
fn reference_move(actor: &mut Actor, axis: usize, amount: f64, solids: &Solids) -> Option<Hit> {
    let remainder = if axis == 0 {
        &mut actor.remainder.x
    } else {
        &mut actor.remainder.y
    };
    *remainder += amount;
    let units = remainder.floor();
    *remainder -= units;
    let mut left = units as i64;
    let sign = left.signum() as i32;
    let step = if axis == 0 {
        IVec2::new(sign, 0)
    } else {
        IVec2::new(0, sign)
    };
    while left != 0 {
        let next = actor.aabb().shifted(step);
        if let Some(&solid) = solids.query(&next, actor.mask).first() {
            return Some(Hit { solid });
        }
        actor.pos += step;
        left -= sign as i64;
    }
    None
}

/// [`reference_move`], counting touch as the jitter fixes do (`DECISIONS.md`, 2026-11-15,
/// "Track G, the animals' jitter"): a move of no whole unit toward a solid the box already
/// touches is a hit on it.
fn reference_touching_move(
    actor: &mut Actor,
    axis: usize,
    amount: f64,
    solids: &Solids,
) -> Option<Hit> {
    let r = if axis == 0 {
        actor.remainder.x
    } else {
        actor.remainder.y
    };
    if (r + amount).floor() == 0.0 && amount != 0.0 {
        let unit = if amount > 0.0 { 1 } else { -1 };
        let next = actor.aabb().shifted(if axis == 0 {
            IVec2::new(unit, 0)
        } else {
            IVec2::new(0, unit)
        });
        let hit = solids
            .query(&next, actor.mask)
            .first()
            .map(|&solid| Hit { solid });
        reference_move(actor, axis, amount, solids);
        return hit;
    }
    reference_move(actor, axis, amount, solids)
}

/// Thorson's move, which [`Touch::Ignored`] keeps.
#[test]
fn swept_moves_equal_unit_by_unit_moves_on_seeded_cases() {
    let mut rng = Pcg32::new(83, 1);
    for case in 0..2_000 {
        let solids = random_solids(&mut rng);
        let mut swept = random_actor(&mut rng);
        let mut reference = swept;
        for turn in 0..10 {
            let amount = (rng.next_f64() - 0.5) * 120.0;
            let axis = rng.below(2) as usize;
            let got = if axis == 0 {
                swept.move_x_with(amount, &solids, Touch::Ignored)
            } else {
                swept.move_y_with(amount, &solids, Touch::Ignored)
            };
            let expected = reference_move(&mut reference, axis, amount, &solids);
            assert_eq!(got, expected, "case {case}, turn {turn}");
            assert_eq!(swept, reference, "case {case}, turn {turn}");
        }
    }
}

#[test]
fn touching_moves_equal_the_touching_reference_on_seeded_cases() {
    let mut rng = Pcg32::new(85, 1);
    let mut touches = 0;
    for case in 0..2_000 {
        let solids = random_solids(&mut rng);
        let mut swept = random_actor(&mut rng);
        let mut reference = swept;
        for turn in 0..10 {
            // Small moves as well as long ones, so many are of no whole unit.
            let amount = if rng.below(2) == 0 {
                (rng.next_f64() - 0.5) * 120.0
            } else {
                (rng.next_f64() - 0.5) * 1.5
            };
            let axis = rng.below(2) as usize;
            let before = reference;
            let got = if axis == 0 {
                swept.move_x_with(amount, &solids, Touch::Hits)
            } else {
                swept.move_y_with(amount, &solids, Touch::Hits)
            };
            let expected = reference_touching_move(&mut reference, axis, amount, &solids);
            assert_eq!(got, expected, "case {case}, turn {turn}");
            assert_eq!(swept, reference, "case {case}, turn {turn}");
            let mut plain = before;
            if expected.is_some() && reference_move(&mut plain, axis, amount, &solids).is_none() {
                touches += 1;
            }
        }
    }
    // Enough moves that only touching makes a hit, for the comparison to mean something.
    assert!(touches > 100, "{touches}");
}

#[test]
fn the_plain_move_counts_touch() {
    let mut rng = Pcg32::new(86, 1);
    for case in 0..500 {
        let solids = random_solids(&mut rng);
        let mut plain = random_actor(&mut rng);
        let mut with = plain;
        for turn in 0..10 {
            let amount = (rng.next_f64() - 0.5) * 3.0;
            let (a, b) = if turn % 2 == 0 {
                (
                    plain.move_x(amount, &solids),
                    with.move_x_with(amount, &solids, Touch::Hits),
                )
            } else {
                (
                    plain.move_y(amount, &solids),
                    with.move_y_with(amount, &solids, Touch::Hits),
                )
            };
            assert_eq!(a, b, "case {case}, turn {turn}");
            assert_eq!(plain, with, "case {case}, turn {turn}");
        }
    }
    // The owner's answer of 2026-11-15: touching and pressing in is a hit by default.
    assert_eq!(Touch::default(), Touch::Hits);
}

/// A box from (10, 10) to (18, 18), with a wall touching each side: right (box 0), left (1),
/// far (2) and near (3).
fn boxed_in() -> (Solids, Actor) {
    let wall = |x: i32, y: i32, w: i32, h: i32| SolidBox {
        aabb: b(x, y, w, h),
        layer: WALLS,
        height: None,
    };
    let solids = Solids::new(
        vec![
            wall(18, 0, 5, 30),
            wall(5, 0, 5, 30),
            wall(0, 18, 30, 5),
            wall(0, 5, 30, 5),
        ],
        None,
        8,
    );
    let actor = Actor::new(IVec2::new(10, 10), IVec2::new(8, 8), 0, WALLS);
    (solids, actor)
}

/// The jitter harvest-1621's motion log found (`DECISIONS.md`, 2026-11-15, "Track G, the
/// animals' jitter"): a box flush against a wall, moving into it by less than a unit a step,
/// meets a right or far wall only on the steps its remainder rolls over a whole unit (3 of 12
/// here, with the remainder zeroed after each hit, as games do), while it meets a left or near
/// wall every step: a game reacting to the hit (stopping, turning along the wall) does so on
/// one side every step and on the other now and then.
#[test]
fn thorsons_move_into_a_right_or_far_wall_by_part_of_a_unit_hits_only_as_it_rolls_over() {
    let (solids, start) = boxed_in();
    for (axis, amount, hits) in [(0, 0.3, 3), (0, -0.3, 12), (1, 0.3, 3), (1, -0.3, 12)] {
        let mut actor = start;
        let mut count = 0;
        for _ in 0..12 {
            let got = if axis == 0 {
                actor.move_x_with(amount, &solids, Touch::Ignored)
            } else {
                actor.move_y_with(amount, &solids, Touch::Ignored)
            };
            if got.is_some() {
                count += 1;
                actor.remainder = Vec2::ZERO;
            }
        }
        assert_eq!(count, hits, "axis {axis}, {amount}");
    }
}

#[test]
fn counting_touch_moving_into_a_wall_by_part_of_a_unit_hits_on_every_side() {
    let (solids, start) = boxed_in();
    let hit = |id: u32| {
        Some(Hit {
            solid: SolidRef::Box(SolidId(id)),
        })
    };
    for (axis, amount, wall_id) in [(0, 0.3, 0), (0, -0.3, 1), (1, 0.3, 2), (1, -0.3, 3)] {
        let mut actor = start;
        for step in 0..12 {
            let got = if axis == 0 {
                actor.move_x_with(amount, &solids, Touch::Hits)
            } else {
                actor.move_y_with(amount, &solids, Touch::Hits)
            };
            assert_eq!(got, hit(wall_id), "axis {axis}, {amount}, step {step}");
            assert_eq!(actor.pos, start.pos, "axis {axis}, {amount}, step {step}");
            // As a game does on a hit.
            actor.remainder = Vec2::ZERO;
        }
    }
    // Without zeroing: still a hit every step, the remainder left to the game.
    let mut actor = start;
    assert_eq!(actor.move_x_with(0.3, &solids, Touch::Hits), hit(0));
    assert_eq!(actor.remainder.x, 0.3);
    for _ in 0..3 {
        assert_eq!(actor.move_x_with(0.3, &solids, Touch::Hits), hit(0));
    }
    assert_eq!(actor.pos, start.pos);
}

#[test]
fn counting_touch_moving_away_from_or_along_a_wall_is_no_hit() {
    let (solids, start) = boxed_in();
    // Only the right wall.
    let right = Solids::new(
        vec![SolidBox {
            aabb: b(18, 0, 5, 30),
            layer: WALLS,
            height: None,
        }],
        None,
        8,
    );
    let mut away = start;
    assert_eq!(away.move_x_with(-0.3, &right, Touch::Hits), None);
    let mut along = start;
    assert_eq!(along.move_y_with(0.3, &right, Touch::Hits), None);
    assert_eq!(along.move_y_with(-0.3, &right, Touch::Hits), None);
    let mut still = start;
    assert_eq!(still.move_x_with(0.0, &solids, Touch::Hits), None);
    // A wall on a layer the mask leaves out isn't touched.
    let mut ghost = Actor::new(IVec2::new(10, 10), IVec2::new(8, 8), 0, GLASS);
    assert_eq!(ghost.move_x_with(0.3, &solids, Touch::Hits), None);
}

#[test]
fn an_actor_that_starts_clear_never_ends_inside_a_solid() {
    let mut rng = Pcg32::new(84, 1);
    let mut checked = 0;
    while checked < 1_000 {
        let solids = random_solids(&mut rng);
        let mut actor = random_actor(&mut rng);
        if solids.collides(&actor.aabb(), actor.mask) {
            continue;
        }
        checked += 1;
        for _ in 0..20 {
            actor.move_x((rng.next_f64() - 0.5) * 80.0, &solids);
            actor.move_y((rng.next_f64() - 0.5) * 80.0, &solids);
            assert!(!solids.collides(&actor.aabb(), actor.mask), "{actor:?}");
        }
    }
}

#[test]
fn the_remainder_keeps_quarter_units_exactly() {
    let open = Solids::new(Vec::new(), None, 16);
    let mut actor = Actor::new(IVec2::ZERO, IVec2::new(4, 4), 0, WALLS);
    let mut xs = Vec::new();
    for _ in 0..8 {
        assert_eq!(actor.move_x(0.25, &open), None);
        xs.push(actor.pos.x);
    }
    assert_eq!(xs, [0, 0, 0, 1, 1, 1, 1, 2]);
    assert_eq!(actor.remainder.x, 0.0);

    let mut ys = Vec::new();
    for _ in 0..8 {
        actor.move_y(-0.25, &open);
        ys.push(actor.pos.y);
    }
    // The remainder is kept in [0, 1), so a move left of zero takes the next unit at once.
    assert_eq!(ys, [-1, -1, -1, -1, -2, -2, -2, -2]);
    assert_eq!(actor.remainder.y, 0.0);
}

#[test]
fn a_blocked_move_stops_flush_and_names_the_box() {
    let wall = SolidBox {
        aabb: b(20, -50, 10, 100),
        layer: WALLS,
        height: None,
    };
    let solids = Solids::new(vec![wall], None, 8);
    let mut actor = Actor::new(IVec2::new(0, 0), IVec2::new(8, 8), 0, WALLS);
    let hit = actor.move_x(100.0, &solids);
    assert_eq!(
        hit,
        Some(Hit {
            solid: SolidRef::Box(SolidId(0))
        })
    );
    assert_eq!(actor.pos, IVec2::new(12, 0), "flush: 12 + 8 = 20");
    // Thorson's move leaves the remainder to the game.
    assert_eq!(actor.remainder.x, 0.0);
    assert_eq!(
        actor.move_x(1.0, &solids),
        Some(Hit {
            solid: SolidRef::Box(SolidId(0))
        })
    );
    assert_eq!(actor.pos.x, 12);
    assert_eq!(actor.move_x(-5.0, &solids), None);
    assert_eq!(actor.pos.x, 7);
}

#[test]
fn a_mask_without_the_solids_layer_passes_through() {
    let glass = SolidBox {
        aabb: b(20, -50, 10, 100),
        layer: GLASS,
        height: None,
    };
    let solids = Solids::new(vec![glass], None, 8);
    let mut actor = Actor::new(IVec2::ZERO, IVec2::new(8, 8), 0, WALLS);
    assert_eq!(actor.move_x(100.0, &solids), None);
    assert_eq!(actor.pos.x, 100);
}

#[test]
fn hits_name_tiles_and_the_outside() {
    let mut map = TileMap::from_rows(
        IVec2::ZERO,
        IVec2::new(10, 10),
        &["....", "...#", "....", "...."],
        WALLS,
    );
    map.outside_solid = true;
    let solids = Solids::new(Vec::new(), Some(map), 10);
    let mut actor = Actor::new(IVec2::new(2, 12), IVec2::new(6, 6), 0, WALLS);
    assert_eq!(
        actor.move_x(50.0, &solids),
        Some(Hit {
            solid: SolidRef::Tile { row: 1, col: 3 }
        })
    );
    assert_eq!(actor.pos, IVec2::new(24, 12));
    assert_eq!(
        actor.move_y(-50.0, &solids),
        Some(Hit {
            solid: SolidRef::Outside
        })
    );
    assert_eq!(actor.pos, IVec2::new(24, 0));
}

#[test]
fn moving_x_then_y_slides_along_a_wall() {
    let wall = SolidBox {
        aabb: b(20, -100, 10, 300),
        layer: WALLS,
        height: None,
    };
    let solids = Solids::new(vec![wall], None, 16);
    let mut actor = Actor::new(IVec2::new(10, 0), IVec2::new(8, 8), 0, WALLS);
    for _ in 0..5 {
        actor.move_x(3.0, &solids);
        actor.move_y(3.0, &solids);
    }
    assert_eq!(actor.pos, IVec2::new(12, 15), "stopped in x, slid on in y");
}

#[test]
fn an_actor_inside_a_solid_cant_move_into_it() {
    let solids = Solids::new(
        vec![SolidBox {
            aabb: b(0, 0, 100, 100),
            layer: WALLS,
            height: None,
        }],
        None,
        16,
    );
    let mut actor = Actor::new(IVec2::new(40, 40), IVec2::new(8, 8), 0, WALLS);
    assert!(actor.move_x(-5.0, &solids).is_some());
    assert_eq!(actor.pos, IVec2::new(40, 40));
    // A move under one unit tests the next unit too (Touch::Hits, the default since the owner's
    // answer of 2026-11-15), and inside the solid that is a hit, as a whole unit's move is.
    // Thorson's move doesn't test it at all.
    assert!(actor.move_y(0.5, &solids).is_some());
    assert_eq!(actor.pos, IVec2::new(40, 40));
    let mut thorson = Actor::new(IVec2::new(40, 40), IVec2::new(8, 8), 0, WALLS);
    assert_eq!(thorson.move_y_with(0.5, &solids, Touch::Ignored), None);
}

#[test]
fn long_moves_in_open_space_arrive_in_one_query() {
    let open = Solids::new(Vec::new(), None, 16);
    let mut actor = Actor::new(IVec2::ZERO, IVec2::new(1, 1), 0, WALLS);
    assert_eq!(actor.move_x(1_000_000.5, &open), None);
    assert_eq!(actor.pos.x, 1_000_000);
    assert_eq!(actor.remainder.x, 0.5);
}

#[test]
fn moves_stop_where_the_box_still_fits_in_the_i32_range() {
    let open = Solids::new(Vec::new(), None, 16);
    let mut actor = Actor::new(IVec2::new(i32::MAX - 10, 0), IVec2::new(4, 4), 0, WALLS);
    assert_eq!(actor.move_x(100.0, &open), None);
    assert_eq!(actor.pos.x, i32::MAX - 4);
    let mut actor = Actor::new(IVec2::new(i32::MIN + 3, 0), IVec2::new(4, 4), 0, WALLS);
    actor.move_x(-1e300, &open);
    assert_eq!(actor.pos.x, i32::MIN);
}
