//! M13 step 7, second half: occlusion of sight by scenery (M13-Q3 C). Three rays go from the
//! eye to the target's feet, middle and head through `Solids::cast`, and the fraction that get
//! there is the target's visible fraction, which scales sight's rate. Peeking over a fence
//! shows part of the hunter.
//!
//! Written before the code; not run yet.

use core::f64::consts::PI;

use engine_behavior::sense::{
    DEFAULT_RAY_HALF, Eye, SightRays, SightSettings, SightZone, Stature, Target, visible_fraction,
};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_physics::{Aabb, HeightSpan, SolidBox, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Layers: what blocks walking, and what blocks sight.
const WALK: u32 = 1 << 0;
const SIGHT: u32 = 1 << 1;
/// Sight rays on the sight layer, with the default thickness.
const RAYS: SightRays = SightRays::new(SIGHT);

/// A deer's eye, 10 units up, at the origin.
const EYE: Vec3 = Vec3::new(0.0, 0.0, 10.0);
/// A standing hunter is 18 tall; crouched, 9.
const STANDING: Stature = Stature {
    base: 0.0,
    height: 18.0,
};
const CROUCHED: Stature = Stature {
    base: 0.0,
    height: 9.0,
};
/// Where the hunter stands: 80 units along +x.
const HUNTER: Vec2 = Vec2::new(80.0, 0.0);

/// A fence across the way, half way to the hunter: x from 40 to 42, y from -50 to 50, from the
/// ground up to `top`, on `layer`.
fn fence(top: i32, layer: u32) -> Solids {
    Solids::new(
        vec![SolidBox {
            aabb: Aabb::new(IVec2::new(40, -50), IVec2::new(2, 100)),
            layer,
            height: Some(HeightSpan::new(0, top)),
        }],
        None,
        16,
    )
}

fn seen(solids: &Solids, stature: &Stature) -> f64 {
    visible_fraction(solids, &RAYS, EYE, HUNTER, stature)
}

#[test]
fn a_fence_of_known_height_hides_the_part_of_the_hunter_below_the_sight_line() {
    // The ray to the head (18 up) crosses the fence 14 to 14.2 up; to the middle (9 up) at 9.5
    // to 9.475; to the feet at 5 to 4.75.
    // A fence 4 high is under all three.
    assert_eq!(seen(&fence(4, SIGHT), &STANDING), 1.0);
    // 6 high: the feet are hidden.
    assert_eq!(seen(&fence(6, SIGHT), &STANDING), 2.0 / 3.0);
    // 12 high: only the head shows.
    assert_eq!(seen(&fence(12, SIGHT), &STANDING), 1.0 / 3.0);
    // 15 high: nothing shows.
    assert_eq!(seen(&fence(15, SIGHT), &STANDING), 0.0);
}

#[test]
fn crouching_behind_the_fence_hides_the_hunter() {
    // Crouched, the head is 9 up, and its ray crosses the fence 9.5 up.
    assert_eq!(seen(&fence(12, SIGHT), &CROUCHED), 0.0);
    // Over a fence 6 high, the crouched head (9.5 at the fence) and middle (4.5 up: its ray
    // crosses at 7.25 to 7.1) show and the feet don't.
    assert_eq!(seen(&fence(6, SIGHT), &CROUCHED), 2.0 / 3.0);
}

#[test]
fn with_nothing_in_the_way_everything_shows() {
    let open = Solids::new(Vec::new(), None, 16);
    assert_eq!(seen(&open, &STANDING), 1.0);
    // A hunter past the end of the fence is in plain view.
    let beside = Vec2::new(80.0, 130.0);
    assert_eq!(
        visible_fraction(&fence(15, SIGHT), &RAYS, EYE, beside, &STANDING),
        1.0
    );
    // And so is one on the near side of it.
    let near = Vec2::new(30.0, 0.0);
    assert_eq!(
        visible_fraction(&fence(15, SIGHT), &RAYS, EYE, near, &STANDING),
        1.0
    );
}

#[test]
fn only_solids_on_the_sight_layers_block_sight() {
    // A rail fence stops feet but not eyes.
    assert_eq!(seen(&fence(15, WALK), &STANDING), 1.0);
    // One that does both.
    assert_eq!(seen(&fence(15, WALK | SIGHT), &STANDING), 0.0);
    // And a mask with no layer sees through everything.
    assert_eq!(
        visible_fraction(
            &fence(15, SIGHT),
            &SightRays::new(0),
            EYE,
            HUNTER,
            &STANDING
        ),
        1.0
    );
}

#[test]
fn a_solid_with_no_height_span_blocks_at_every_height() {
    let wall = Solids::new(
        vec![SolidBox {
            aabb: Aabb::new(IVec2::new(40, -50), IVec2::new(2, 100)),
            layer: SIGHT,
            height: None,
        }],
        None,
        16,
    );
    assert_eq!(seen(&wall, &STANDING), 0.0);
    // Even a goose flying 200 up is behind it.
    let flying = Stature {
        base: 200.0,
        height: 4.0,
    };
    assert_eq!(seen(&wall, &flying), 0.0);
}

#[test]
fn a_bird_in_the_air_is_seen_over_the_fence() {
    // Its feet are 30 up: all three rays clear a fence 15 high.
    let flying = Stature {
        base: 30.0,
        height: 4.0,
    };
    assert_eq!(seen(&fence(15, SIGHT), &flying), 1.0);
}

#[test]
fn a_hunter_standing_in_a_thicket_is_hidden_and_an_eye_in_one_sees_nothing() {
    // A thicket from x = 70 to 90, as tall as anything.
    let thicket = Solids::new(
        vec![SolidBox {
            aabb: Aabb::new(IVec2::new(70, -10), IVec2::new(20, 20)),
            layer: SIGHT,
            height: Some(HeightSpan::new(0, 40)),
        }],
        None,
        16,
    );
    assert_eq!(seen(&thicket, &STANDING), 0.0);
    // Looking out of it is no better.
    let inside = Vec3::new(80.0, 0.0, 10.0);
    assert_eq!(
        visible_fraction(&thicket, &RAYS, inside, Vec2::new(0.0, 0.0), &STANDING),
        0.0
    );
}

#[test]
fn a_target_with_no_height_is_one_point() {
    let flat = Stature {
        base: 0.0,
        height: 0.0,
    };
    assert_eq!(seen(&fence(4, SIGHT), &flat), 1.0);
    assert_eq!(seen(&fence(6, SIGHT), &flat), 0.0);
}

#[test]
fn tile_walls_block_sight_by_their_height_too() {
    // A column of 16-unit tiles across the way, x from 32 to 48, 12 high, on the sight layer.
    // The map starts at y = -40 so the rays, along y = 0, run through the middle of a tile.
    let mut tiles = TileMap::from_rows(
        IVec2::new(0, -40),
        IVec2::new(16, 16),
        &["..#...", "..#...", "..#...", "..#...", "..#...", "..#..."],
        SIGHT,
    );
    tiles.height = Some(HeightSpan::new(0, 12));
    let walls = Solids::new(Vec::new(), Some(tiles), 16);
    // The ray to the head is 13.2 to 14.8 up over the tiles: clear. The middle's is below 12.
    assert_eq!(seen(&walls, &STANDING), 1.0 / 3.0);
    assert_eq!(seen(&walls, &CROUCHED), 0.0);
}

// Sight with scenery: zones first, then the rays.

fn deer_sight() -> SightSettings {
    SightSettings {
        zones: vec![SightZone {
            range: 100.0,
            half_angle: PI / 3.0,
            rate: 1.5,
        }],
    }
}

fn deer_eye() -> Eye {
    Eye {
        pos: Vec2::ZERO,
        facing: Vec2::new(1.0, 0.0),
    }
}

#[test]
fn the_visible_fraction_scales_the_sighting() {
    let sight = deer_sight();
    let hunter = Target::plain(HUNTER);
    let look = |solids: &Solids, target: &Target, stature: &Stature| {
        sight
            .see_among(&deer_eye(), 10.0, target, stature, solids, &RAYS)
            .map(|s| s.rate)
    };
    assert_eq!(look(&fence(4, SIGHT), &hunter, &STANDING), Some(1.5));
    assert_eq!(
        look(&fence(6, SIGHT), &hunter, &STANDING),
        Some(1.5 * (2.0 / 3.0))
    );
    assert_eq!(
        look(&fence(12, SIGHT), &hunter, &STANDING),
        Some(1.5 * (1.0 / 3.0))
    );
    // Fully hidden is not seen.
    assert_eq!(look(&fence(15, SIGHT), &hunter, &STANDING), None);
    assert_eq!(look(&fence(12, SIGHT), &hunter, &CROUCHED), None);
    // The game's own factors still count: creeping (movement 0.5) with only the head showing.
    let creeping = Target {
        movement: 0.5,
        ..hunter
    };
    assert_eq!(
        look(&fence(12, SIGHT), &creeping, &STANDING),
        Some(1.5 * 0.5 * (1.0 / 3.0))
    );
    // So does a visible fraction the game gives for a reason of its own (mist, say).
    let misty = Target {
        visible: 0.5,
        ..hunter
    };
    assert_eq!(
        look(&fence(12, SIGHT), &misty, &STANDING),
        Some(1.5 * (0.5 * (1.0 / 3.0)))
    );
}

#[test]
fn the_sighting_gives_the_distance_and_direction_as_without_scenery() {
    let sight = deer_sight();
    let hunter = Target::plain(Vec2::new(30.0, 40.0));
    let open = Solids::new(Vec::new(), None, 16);
    assert_eq!(
        sight.see_among(&deer_eye(), 10.0, &hunter, &STANDING, &open, &RAYS),
        sight.see(&deer_eye(), &hunter)
    );
}

#[test]
fn a_target_outside_every_zone_is_not_seen_whatever_the_scenery() {
    let sight = deer_sight();
    let open = Solids::new(Vec::new(), None, 16);
    // Behind the deer, and beyond its range.
    for pos in [Vec2::new(-50.0, 0.0), Vec2::new(150.0, 0.0)] {
        let target = Target::plain(pos);
        assert_eq!(
            sight.see_among(&deer_eye(), 10.0, &target, &STANDING, &open, &RAYS),
            None
        );
    }
}

// Seams. A sight ray is cast as a very thin box (`DECISIONS.md`, "Track G, the modules' second
// passes", Nov 11), so it cannot slip along the face two touching solids share. In M9's cast
// touching doesn't count, so a ray with no thickness that runs exactly along such a face meets
// neither solid.

/// Two walls from the ground to 30 up, on the sight layer, across the way from x = 40 to 42:
/// one from y = -50 up to `first_ends`, the other from `second_starts` to 50.
fn two_walls(first_ends: i32, second_starts: i32) -> Solids {
    let wall = |y0: i32, y1: i32| SolidBox {
        aabb: Aabb::new(IVec2::new(40, y0), IVec2::new(2, y1 - y0)),
        layer: SIGHT,
        height: Some(HeightSpan::new(0, 30)),
    };
    Solids::new(
        vec![wall(-50, first_ends), wall(second_starts, 50)],
        None,
        16,
    )
}

#[test]
fn the_default_ray_is_a_sixty_fourth_of_a_unit_to_each_side() {
    assert_eq!(DEFAULT_RAY_HALF, 1.0 / 64.0);
    assert_eq!(
        SightRays::new(SIGHT),
        SightRays {
            mask: SIGHT,
            half: DEFAULT_RAY_HALF,
        }
    );
}

#[test]
fn an_eye_and_a_target_both_on_the_seam_between_two_walls_do_not_see_each_other() {
    // The walls meet at y = 0, and the eye and the hunter are both exactly on y = 0: every ray
    // runs along the face the two walls share.
    let walls = two_walls(0, 0);
    assert_eq!(visible_fraction(&walls, &RAYS, EYE, HUNTER, &STANDING), 0.0);
    assert_eq!(visible_fraction(&walls, &RAYS, EYE, HUNTER, &CROUCHED), 0.0);
    // The same from the other side.
    let behind = Vec3::new(80.0, 0.0, 10.0);
    assert_eq!(
        visible_fraction(&walls, &RAYS, behind, Vec2::ZERO, &STANDING),
        0.0
    );
    // The control: a ray with no thickness touches both walls and meets neither, which is
    // M9's rule and the reason sight rays have a thickness.
    let bare = SightRays {
        mask: SIGHT,
        half: 0.0,
    };
    assert_eq!(visible_fraction(&walls, &bare, EYE, HUNTER, &STANDING), 1.0);
}

#[test]
fn a_seam_between_two_wall_tiles_is_closed_too() {
    // A column of 16-unit tiles across the way, 30 high. This map starts at y = -48, so y = 0
    // is the line where two of its tiles meet.
    let mut tiles = TileMap::from_rows(
        IVec2::new(0, -48),
        IVec2::new(16, 16),
        &["..#...", "..#...", "..#...", "..#...", "..#...", "..#..."],
        SIGHT,
    );
    tiles.height = Some(HeightSpan::new(0, 30));
    let walls = Solids::new(Vec::new(), Some(tiles), 16);
    assert_eq!(visible_fraction(&walls, &RAYS, EYE, HUNTER, &STANDING), 0.0);
}

#[test]
fn two_walls_that_meet_only_at_a_corner_leave_no_way_through() {
    // One wall ends at (50, 0) and the next starts there, a step to the side: they share only
    // that corner, and the ray along y = 0 runs along an edge of each.
    let corner = |x: i32, y: i32| SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(10, 10)),
        layer: SIGHT,
        height: Some(HeightSpan::new(0, 30)),
    };
    let walls = Solids::new(vec![corner(40, -10), corner(50, 0)], None, 16);
    assert_eq!(visible_fraction(&walls, &RAYS, EYE, HUNTER, &STANDING), 0.0);
}

#[test]
fn a_real_gap_between_two_walls_is_still_seen_through() {
    // A gap two units wide, from y = -1 to 1: the thin ray along y = 0 passes down its middle.
    let gap = two_walls(-1, 1);
    assert_eq!(visible_fraction(&gap, &RAYS, EYE, HUNTER, &STANDING), 1.0);
    // The thickness is a setting: a ray two units to each side doesn't fit through.
    let thick = SightRays {
        mask: SIGHT,
        half: 2.0,
    };
    assert_eq!(visible_fraction(&gap, &thick, EYE, HUNTER, &STANDING), 0.0);
}

#[test]
fn the_thickness_is_sideways_only_so_heights_are_judged_as_before() {
    // The ray to the head crosses the fence 14 up. A fence 13 high is under it and one 15
    // high is over it, with a thick ray as with a thin one: the ray has no thickness upward.
    let thick = SightRays {
        mask: SIGHT,
        half: 5.0,
    };
    for rays in [RAYS, thick] {
        let fraction =
            |top: i32| visible_fraction(&fence(top, SIGHT), &rays, EYE, HUNTER, &STANDING);
        assert_eq!(fraction(13), 1.0 / 3.0);
        assert_eq!(fraction(15), 0.0);
    }
    // And `see_among` passes the setting through.
    let seam = two_walls(0, 0);
    let hunter = Target::plain(HUNTER);
    assert_eq!(
        deer_sight().see_among(&deer_eye(), 10.0, &hunter, &STANDING, &seam, &RAYS),
        None
    );
}
