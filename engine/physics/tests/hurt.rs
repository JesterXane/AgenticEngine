//! M9 step 4: hurt cards, hit zones and the order of hits.
//!
//! A target is hit on a card: a thin slab standing on the plane, facing the camera as the
//! target's billboard does, with named zones drawn on it in (across, up) units. A zone's box
//! can change on a frame of a clip (a head lowered to graze). `contacts` gives everything one
//! straight piece of a flight meets, in order: by time, a solid before a target, then by key,
//! with the zone of highest priority where zones overlap.
//!
//! Written before the code; not run yet.

use engine_core::animation::ClipId;
use engine_core::math;
use engine_core::rng::Pcg32;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_physics::{
    Aabb, Chord, Contact, HurtCard, HurtShape, HurtTarget, SolidBox, SolidId, SolidRef, Solids,
    Struck, Zone, ZoneHit, card_right, contacts,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const GAME: u32 = 1 << 0;
const BIRDS: u32 = 1 << 1;
const BODY: u32 = 0;
const HEAD: u32 = 1;
const GRAZE: ClipId = ClipId(2);

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// A deer: a body from 0.6 to 1.4 up and 0.8 to either side, and a head high on its right
/// that overlaps the body's corner and wins there. Grazing (clip 2, frame 3) lowers the head.
fn deer() -> HurtShape {
    HurtShape::new(vec![
        Zone {
            name: "body",
            min: v2(-0.8, 0.6),
            max: v2(0.8, 1.4),
            multiplier: 1.0,
            priority: 0,
        },
        Zone {
            name: "head",
            min: v2(0.6, 1.3),
            max: v2(1.0, 1.8),
            multiplier: 3.0,
            priority: 1,
        },
    ])
    .with_frame(GRAZE, 3, HEAD, v2(0.6, 0.2), v2(1.0, 0.7))
}

/// A card standing still at (0, 16, 0), one unit thick, seen by a camera looking along +y.
fn card() -> HurtCard {
    HurtCard::facing(v(0.0, 16.0, 0.0), v(0.0, 16.0, 0.0), v2(0.0, 1.0), 0.5)
}

/// A level shot along +y from y = 0 to y = 31 at the given x and height: it reaches the card's
/// near face (y = 15.5) exactly halfway.
fn shot(x: f64, z: f64) -> (Vec3, Vec3) {
    (v(x, 0.0, z), v(x, 31.0, z))
}

fn zone_hit(zone: u32, t: f64) -> Option<ZoneHit> {
    Some(ZoneHit { zone, t })
}

#[test]
fn a_shape_names_its_zones() {
    let deer = deer();
    assert_eq!(deer.zones().len(), 2);
    assert_eq!(deer.zones()[HEAD as usize].name, "head");
    assert_eq!(deer.zones()[HEAD as usize].multiplier, 3.0);
    assert_eq!(deer.zone_named("body"), Some(BODY));
    assert_eq!(deer.zone_named("head"), Some(HEAD));
    assert_eq!(deer.zone_named("tail"), None);
}

#[test]
fn a_zones_box_follows_the_frame_it_is_given() {
    let deer = deer();
    let standing = (v2(0.6, 1.3), v2(1.0, 1.8));
    let grazing = (v2(0.6, 0.2), v2(1.0, 0.7));
    assert_eq!(deer.zone_box(HEAD, None), standing);
    assert_eq!(deer.zone_box(HEAD, Some((GRAZE, 3))), grazing);
    // Another frame, another clip, or a zone with no override: the zone's own box.
    assert_eq!(deer.zone_box(HEAD, Some((GRAZE, 2))), standing);
    assert_eq!(deer.zone_box(HEAD, Some((ClipId(1), 3))), standing);
    let body = (v2(-0.8, 0.6), v2(0.8, 1.4));
    assert_eq!(deer.zone_box(BODY, Some((GRAZE, 3))), body);
    // A later override of the same zone and frame replaces the earlier one.
    let again = deer.with_frame(GRAZE, 3, HEAD, v2(0.0, 0.0), v2(0.5, 0.5));
    assert_eq!(
        again.zone_box(HEAD, Some((GRAZE, 3))),
        (v2(0.0, 0.0), v2(0.5, 0.5))
    );
}

#[test]
#[should_panic(expected = "zone")]
fn a_zone_with_its_corners_the_wrong_way_round_is_refused() {
    let _ = HurtShape::new(vec![Zone {
        name: "body",
        min: v2(0.8, 0.6),
        max: v2(-0.8, 1.4),
        multiplier: 1.0,
        priority: 0,
    }]);
}

#[test]
#[should_panic(expected = "zone")]
fn an_override_for_a_zone_the_shape_lacks_is_refused() {
    let _ = deer().with_frame(GRAZE, 0, 2, v2(0.0, 0.0), v2(1.0, 1.0));
}

#[test]
fn a_card_faces_the_camera() {
    // Looking along +y, the camera's right is +x; looking along +x, it is -y.
    assert_eq!(card_right(v2(0.0, 1.0)), v2(1.0, 0.0));
    assert_eq!(card_right(v2(1.0, 0.0)), v2(0.0, -1.0));
    assert_eq!(card_right(v2(0.0, -1.0)), v2(-1.0, 0.0));
    // The forward direction need not be a unit vector.
    assert_eq!(card_right(v2(3.0, 4.0)), v2(0.8, -0.6));
    let card = HurtCard::facing(v(1.0, 2.0, 3.0), v(0.0, 2.0, 3.0), v2(0.0, 5.0), 0.25);
    assert_eq!(card.right, v2(1.0, 0.0));
    assert_eq!(card.anchor, v(1.0, 2.0, 3.0));
    assert_eq!(card.previous, v(0.0, 2.0, 3.0));
    assert_eq!(card.half_depth, 0.25);
    // Without billboards a target is a box along the world's axes.
    let boxed = HurtCard::world_box(v(1.0, 2.0, 3.0), v(1.0, 2.0, 3.0), 0.75);
    assert_eq!(boxed.right, v2(1.0, 0.0));
    assert_eq!(boxed.half_depth, 0.75);
}

#[test]
#[should_panic(expected = "forward")]
fn a_camera_looking_nowhere_gives_no_facing() {
    let _ = card_right(v2(0.0, 0.0));
}

#[test]
fn a_shot_hits_the_zone_it_passes_through() {
    let (deer, card) = (deer(), card());
    let at = |x: f64, z: f64| {
        let (from, to) = shot(x, z);
        card.sweep(&deer, None, from, to, 0.0)
    };
    assert_eq!(at(0.0, 1.0), zone_hit(BODY, 0.5));
    assert_eq!(at(-0.7, 0.7), zone_hit(BODY, 0.5));
    assert_eq!(at(0.9, 1.6), zone_hit(HEAD, 0.5));
    // Over the back, under the belly, past either end: a miss.
    assert_eq!(at(0.0, 1.5), None);
    assert_eq!(at(0.0, 0.5), None);
    assert_eq!(at(-0.9, 1.0), None);
    assert_eq!(at(1.1, 1.6), None);
    // On a zone's edge: touching doesn't count.
    assert_eq!(at(0.0, 1.4), None);
    assert_eq!(at(-0.8, 1.0), None);
}

#[test]
fn where_zones_overlap_the_higher_priority_wins() {
    let (deer, card) = (deer(), card());
    let (from, to) = shot(0.7, 1.35);
    assert_eq!(card.sweep(&deer, None, from, to, 0.0), zone_hit(HEAD, 0.5));
    // With equal priorities the earlier zone in the list wins.
    let mut zones = deer.zones().to_vec();
    zones[HEAD as usize].priority = 0;
    let flat = HurtShape::new(zones);
    assert_eq!(card.sweep(&flat, None, from, to, 0.0), zone_hit(BODY, 0.5));
    // A zone entered sooner beats a higher priority entered later: from the side, along the
    // card, the shot is in the body before it reaches the head.
    let (from, to) = (v(-9.0, 16.0, 1.35), v(7.0, 16.0, 1.35));
    let hit = card.sweep(&deer, None, from, to, 0.0).unwrap();
    assert_eq!(hit.zone, BODY);
    assert!((hit.t - 8.2 / 16.0).abs() < 1.0e-12);
}

#[test]
fn a_lowered_head_is_hit_where_it_is_on_that_frame() {
    let (deer, card) = (deer(), card());
    let (high_from, high_to) = shot(0.9, 1.5);
    let (low_from, low_to) = shot(0.9, 0.5);
    let grazing = Some((GRAZE, 3));
    assert_eq!(
        card.sweep(&deer, None, high_from, high_to, 0.0),
        zone_hit(HEAD, 0.5)
    );
    assert_eq!(card.sweep(&deer, None, low_from, low_to, 0.0), None);
    assert_eq!(card.sweep(&deer, grazing, high_from, high_to, 0.0), None);
    assert_eq!(
        card.sweep(&deer, grazing, low_from, low_to, 0.0),
        zone_hit(HEAD, 0.5)
    );
    // The next frame is back to the standing box.
    assert_eq!(
        card.sweep(&deer, Some((GRAZE, 4)), high_from, high_to, 0.0),
        zone_hit(HEAD, 0.5)
    );
}

#[test]
fn a_projectile_with_size_reaches_a_little_further() {
    let (deer, card) = (deer(), card());
    // Past the body's end by 0.2: a point misses, and a pellet of radius 0.25 clips the body's
    // rounded edge (the projectile is a sphere since 2026-11-12) once its centre is within
    // sqrt(0.25^2 - 0.2^2) = 0.15 of the card's near face along y.
    let (from, to) = shot(-1.0, 1.0);
    assert_eq!(card.sweep(&deer, None, from, to, 0.0), None);
    let hit = card.sweep(&deer, None, from, to, 0.25).unwrap();
    assert_eq!(hit.zone, BODY);
    assert!((hit.t - 15.35 / 31.0).abs() < 1.0e-12, "{hit:?}");
    // Head on, it touches the card's near face a quarter of a unit sooner than a point.
    let (from, to) = shot(0.0, 1.0);
    assert_eq!(
        card.sweep(&deer, None, from, to, 0.25),
        zone_hit(BODY, 15.25 / 31.0)
    );
    // A card with no thickness can still be hit by a projectile with size, never by a point.
    let flat = HurtCard::facing(v(0.0, 16.0, 0.0), v(0.0, 16.0, 0.0), v2(0.0, 1.0), 0.0);
    let (from, to) = shot(0.0, 1.0);
    assert_eq!(flat.sweep(&deer, None, from, to, 0.0), None);
    assert_eq!(flat.sweep(&deer, None, from, to, 0.5), zone_hit(BODY, 0.5));
}

#[test]
fn a_sphere_slips_past_a_zones_corner_that_a_cube_would_clip() {
    let (deer, card) = (deer(), card());
    // 0.2 right of the head's right side and 0.2 above its top: 0.28 from its corner, which a
    // cube of half size 0.25 reaches and a sphere of radius 0.25 does not.
    let (from, to) = shot(1.2, 2.0);
    assert_eq!(card.sweep(&deer, None, from, to, 0.25), None);
    // A radius of 0.3 meets the corner's ball first, where the corner edge meets the near face:
    // 0.1 before the face along y (0.3^2 = 0.08 + 0.1^2).
    let hit = card.sweep(&deer, None, from, to, 0.3).unwrap();
    assert_eq!(hit.zone, HEAD);
    assert!((hit.t - 15.4 / 31.0).abs() < 1.0e-12, "{hit:?}");
}

#[test]
fn a_sphere_entering_two_zones_at_once_hits_the_higher_priority() {
    let (deer, card) = (deer(), card());
    // Through the corner the head and the body share, head on: both near faces at once.
    let (from, to) = shot(0.7, 1.35);
    assert_eq!(
        card.sweep(&deer, None, from, to, 0.25),
        zone_hit(HEAD, 15.25 / 31.0)
    );
}

#[test]
fn a_fast_sphere_cannot_tunnel_through_a_thin_card() {
    let deer = deer();
    // A card 0.02 thick and a shot crossing 2,000 units in one step.
    let thin = HurtCard::facing(v(0.0, 16.0, 0.0), v(0.0, 16.0, 0.0), v2(0.0, 1.0), 0.01);
    let (from, to) = (v(0.0, -1000.0, 1.0), v(0.0, 1000.0, 1.0));
    let hit = thin.sweep(&deer, None, from, to, 0.05).unwrap();
    assert_eq!(hit.zone, BODY);
    assert!((hit.t - 1015.94 / 2000.0).abs() < 1.0e-12, "{hit:?}");
}

#[test]
fn the_card_turns_with_the_camera() {
    let deer = deer();
    // The camera now looks along +x, so its right is -y: the head is on the -y side.
    let anchor = v(16.0, 0.0, 0.0);
    let card = HurtCard::facing(anchor, anchor, v2(1.0, 0.0), 0.5);
    let along_x = |y: f64, z: f64| card.sweep(&deer, None, v(0.0, y, z), v(31.0, y, z), 0.0);
    assert_eq!(along_x(0.0, 1.0), zone_hit(BODY, 0.5));
    assert_eq!(along_x(-0.9, 1.6), zone_hit(HEAD, 0.5));
    assert_eq!(along_x(0.9, 1.6), None);
    // A shot across the camera's view meets the card edge on: only inside its thickness.
    let across_view = |x: f64| card.sweep(&deer, None, v(x, -9.0, 1.0), v(x, 7.0, 1.0), 0.0);
    assert_eq!(across_view(14.0), None);
    assert_eq!(across_view(18.0), None);
    let hit = across_view(16.25).unwrap();
    assert_eq!(hit.zone, BODY);
    assert!((hit.t - 8.2 / 16.0).abs() < 1.0e-12);
}

#[test]
fn a_running_target_is_hit_where_it_is_when_the_shot_arrives() {
    let deer = deer();
    // The deer runs 8 units along +x during the step and crosses the line of fire halfway.
    let running = HurtCard::facing(v(4.0, 16.0, 0.0), v(-4.0, 16.0, 0.0), v2(0.0, 1.0), 0.5);
    let (from, to) = shot(0.0, 1.0);
    assert_eq!(
        running.sweep(&deer, None, from, to, 0.0),
        zone_hit(BODY, 0.5)
    );
    // Tested where it started, or where it ended, the same shot would miss.
    let start = HurtCard::facing(v(-4.0, 16.0, 0.0), v(-4.0, 16.0, 0.0), v2(0.0, 1.0), 0.5);
    let end = HurtCard::facing(v(4.0, 16.0, 0.0), v(4.0, 16.0, 0.0), v2(0.0, 1.0), 0.5);
    assert_eq!(start.sweep(&deer, None, from, to, 0.0), None);
    assert_eq!(end.sweep(&deer, None, from, to, 0.0), None);
    // A deer running away along the line of fire is caught later.
    let fleeing = HurtCard::facing(v(0.0, 24.0, 0.0), v(0.0, 16.0, 0.0), v2(0.0, 1.0), 0.5);
    let hit = fleeing.sweep(&deer, None, from, to, 0.0).unwrap();
    assert!((hit.t - 15.5 / 23.0).abs() < 1.0e-12);
}

/// Three zones for the seeded cases.
fn blocks() -> HurtShape {
    let zone = |name, min, max, priority| Zone {
        name,
        min,
        max,
        multiplier: 1.0,
        priority,
    };
    HurtShape::new(vec![
        zone("low", v2(-3.0, 0.0), v2(3.0, 2.0), 0),
        zone("mid", v2(-1.0, 1.5), v2(1.5, 4.0), 1),
        zone("top", v2(0.5, 3.5), v2(2.0, 5.0), 2),
    ])
}

#[test]
fn a_turned_card_gives_what_the_same_scene_gives_unturned() {
    // Build each case in the card's own frame (an axis-aligned world box at the origin), then
    // turn and move the whole scene to an arbitrary camera direction and place.
    let shape = blocks();
    let mut rng = Pcg32::new(1621, 14);
    let (mut hits, mut misses) = (0, 0);
    for case in 0..4_000 {
        let point = |rng: &mut Pcg32| {
            v(
                rng.range_f64(-6.0, 6.0),
                rng.range_f64(-6.0, 6.0),
                rng.range_f64(-1.0, 6.0),
            )
        };
        let (from, to) = (point(&mut rng), point(&mut rng));
        let moved = v(
            rng.range_f64(-2.0, 2.0),
            rng.range_f64(-2.0, 2.0),
            rng.range_f64(-0.5, 0.5),
        );
        let half = [0.0, 0.0, 0.3][case % 3];
        let half_depth = rng.range_f64(0.05, 0.6);
        let plain = HurtCard::world_box(moved, Vec3::ZERO, half_depth);
        let expected = plain.sweep(&shape, None, from, to, half);

        let angle = rng.range_f64(-3.1, 3.1);
        let forward = v2(-math::sin(angle), math::cos(angle));
        let right = card_right(forward);
        let place = v(
            rng.range_f64(-50.0, 50.0),
            rng.range_f64(-50.0, 50.0),
            rng.range_f64(0.0, 5.0),
        );
        // Across goes along the camera's right, depth along its forward.
        let turn = |p: Vec3| {
            let flat = right * p.x + forward * p.y;
            place + v(flat.x, flat.y, p.z)
        };
        let turned = HurtCard::facing(turn(moved), turn(Vec3::ZERO), forward, half_depth);
        let got = turned.sweep(&shape, None, turn(from), turn(to), half);
        match (got, expected) {
            (Some(a), Some(b)) => {
                hits += 1;
                assert!(
                    (a.t - b.t).abs() <= 1.0e-9,
                    "case {case}: {a:?} against {b:?}"
                );
                // Zones entered at the same instant are told apart by priority alone, which
                // rounding can't change; otherwise the zone must be the same one.
                assert_eq!(a.zone, b.zone, "case {case}");
            }
            (None, None) => misses += 1,
            _ => panic!("case {case}: {got:?} against {expected:?}"),
        }
    }
    assert!(hits >= 200 && misses >= 200, "{hits} hits, {misses} misses");
}

fn wall_at_y(y: i32) -> Solids {
    let wall = SolidBox {
        aabb: Aabb::new(IVec2::new(-50, y), IVec2::new(100, 2)),
        layer: WALLS,
        height: None,
    };
    Solids::new(vec![wall], None, 16)
}

/// A card across the line of fire whose near face is at `y`, one unit thick.
fn across_at(y: f64) -> HurtCard {
    HurtCard::facing(
        v(0.0, y + 0.5, 0.0),
        v(0.0, y + 0.5, 0.0),
        v2(0.0, 1.0),
        0.5,
    )
}

fn target(key: u32, layer: u32, card: HurtCard, shape: &HurtShape) -> HurtTarget<'_, u32> {
    HurtTarget {
        key,
        layer,
        card,
        shape,
        pose: None,
    }
}

/// A level shot along +y from 0 to 32, a unit above the ground, that everything blocks.
fn chord() -> Chord {
    Chord {
        from: v(0.0, 0.0, 1.0),
        to: v(0.0, 32.0, 1.0),
        half: 0.0,
        solid_mask: WALLS,
        target_mask: GAME | BIRDS,
    }
}

fn struck_target(t: f64, key: u32, zone: u32) -> Contact<u32> {
    Contact {
        t,
        what: Struck::Target { key, zone },
    }
}

fn struck_solid(t: f64) -> Contact<u32> {
    Contact {
        t,
        what: Struck::Solid(SolidRef::Box(SolidId(0))),
    }
}

#[test]
fn contacts_come_in_order_of_time_and_stop_at_the_pierce_count() {
    let shape = deer();
    let solids = wall_at_y(24);
    // A turkey (key 7) at y = 8, a deer (key 3) at y = 16, the wall at y = 24.
    let targets = [
        target(3, GAME, across_at(16.0), &shape),
        target(7, BIRDS, across_at(8.0), &shape),
    ];
    let turkey = struck_target(0.25, 7, BODY);
    let deer_hit = struck_target(0.5, 3, BODY);
    let wall = struck_solid(0.75);

    let got = contacts(&chord(), &solids, targets, 0, &[]);
    assert_eq!((got.list, got.stopped), (vec![turkey], true));
    let got = contacts(&chord(), &solids, targets, 1, &[]);
    assert_eq!((got.list, got.stopped), (vec![turkey, deer_hit], true));
    let got = contacts(&chord(), &solids, targets, 2, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (vec![turkey, deer_hit, wall], true)
    );
    let got = contacts(&chord(), &solids, targets, 9, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (vec![turkey, deer_hit, wall], true)
    );
    // The order the targets are given in doesn't matter.
    let swapped = [targets[1], targets[0]];
    let got = contacts(&chord(), &solids, swapped, 1, &[]);
    assert_eq!((got.list, got.stopped), (vec![turkey, deer_hit], true));
}

#[test]
fn a_shot_that_passes_through_everything_is_not_stopped() {
    let shape = deer();
    let nothing = Solids::new(Vec::new(), None, 16);
    let targets = [
        target(3, GAME, across_at(16.0), &shape),
        target(7, BIRDS, across_at(8.0), &shape),
    ];
    let got = contacts(&chord(), &nothing, targets, 2, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (
            vec![struck_target(0.25, 7, BODY), struck_target(0.5, 3, BODY)],
            false
        )
    );
    let none: [HurtTarget<u32>; 0] = [];
    let got = contacts(&chord(), &nothing, none, 0, &[]);
    assert_eq!((got.list, got.stopped), (Vec::new(), false));
}

#[test]
fn masks_and_the_passed_list_leave_targets_out() {
    let shape = deer();
    let solids = wall_at_y(24);
    let targets = [
        target(3, GAME, across_at(16.0), &shape),
        target(7, BIRDS, across_at(8.0), &shape),
    ];
    // Only game animals: the turkey is not hit.
    let only_game = Chord {
        target_mask: GAME,
        ..chord()
    };
    let got = contacts(&only_game, &solids, targets, 0, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (vec![struck_target(0.5, 3, BODY)], true)
    );
    // No targets at all: the wall.
    let no_targets = Chord {
        target_mask: 0,
        ..chord()
    };
    let got = contacts(&no_targets, &solids, targets, 0, &[]);
    assert_eq!((got.list, got.stopped), (vec![struck_solid(0.75)], true));
    // Nothing solid: through both with pierce to spare.
    let no_solids = Chord {
        solid_mask: 0,
        ..chord()
    };
    let got = contacts(&no_solids, &solids, targets, 5, &[]);
    assert_eq!(got.list.len(), 2);
    assert!(!got.stopped);
    // A target already passed through on an earlier step is not hit again.
    let got = contacts(&chord(), &solids, targets, 0, &[7]);
    assert_eq!(
        (got.list, got.stopped),
        (vec![struck_target(0.5, 3, BODY)], true)
    );
    let got = contacts(&chord(), &solids, targets, 0, &[3, 7]);
    assert_eq!((got.list, got.stopped), (vec![struck_solid(0.75)], true));
}

#[test]
fn a_solid_met_at_the_same_time_as_a_target_comes_first_and_stops_the_shot() {
    let shape = deer();
    // The deer's near face and the wall's are both at y = 16.
    let solids = wall_at_y(16);
    let targets = [target(3, GAME, across_at(16.0), &shape)];
    for pierce in [0, 1, 5] {
        let got = contacts(&chord(), &solids, targets, pierce, &[]);
        assert_eq!((got.list, got.stopped), (vec![struck_solid(0.5)], true));
    }
    // A target in front of the wall by any margin is hit first.
    let targets = [target(3, GAME, across_at(15.0), &shape)];
    let got = contacts(&chord(), &solids, targets, 0, &[]);
    assert_eq!(got.list, vec![struck_target(15.0 / 32.0, 3, BODY)]);
    // A target behind the wall is never reached.
    let targets = [target(3, GAME, across_at(20.0), &shape)];
    let got = contacts(&chord(), &solids, targets, 5, &[]);
    assert_eq!(got.list, vec![struck_solid(0.5)]);
}

#[test]
fn targets_met_at_the_same_time_come_in_key_order() {
    let shape = deer();
    let nothing = Solids::new(Vec::new(), None, 16);
    let targets = [
        target(9, GAME, across_at(16.0), &shape),
        target(2, GAME, across_at(16.0), &shape),
        target(5, GAME, across_at(16.0), &shape),
    ];
    let got = contacts(&chord(), &nothing, targets, 0, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (vec![struck_target(0.5, 2, BODY)], true)
    );
    let got = contacts(&chord(), &nothing, targets, 1, &[]);
    assert_eq!(
        got.list,
        vec![struck_target(0.5, 2, BODY), struck_target(0.5, 5, BODY)]
    );
    let got = contacts(&chord(), &nothing, targets, 9, &[]);
    assert_eq!(
        (got.list, got.stopped),
        (
            vec![
                struck_target(0.5, 2, BODY),
                struck_target(0.5, 5, BODY),
                struck_target(0.5, 9, BODY)
            ],
            false
        )
    );
}

#[test]
fn each_target_is_hit_in_its_best_zone_only() {
    let shape = deer();
    let nothing = Solids::new(Vec::new(), None, 16);
    let targets = [target(3, GAME, across_at(16.0), &shape)];
    // Through the overlap of body and head: one contact, the head.
    let through_both = Chord {
        from: v(0.7, 0.0, 1.35),
        to: v(0.7, 32.0, 1.35),
        ..chord()
    };
    let got = contacts(&through_both, &nothing, targets, 5, &[]);
    assert_eq!(got.list, vec![struck_target(0.5, 3, HEAD)]);
    // A target's pose picks the frame its zones are read on.
    let grazing = [HurtTarget {
        pose: Some((GRAZE, 3)),
        ..targets[0]
    }];
    let low = Chord {
        from: v(0.9, 0.0, 0.5),
        to: v(0.9, 32.0, 0.5),
        ..chord()
    };
    assert_eq!(contacts(&low, &nothing, targets, 0, &[]).list, Vec::new());
    assert_eq!(
        contacts(&low, &nothing, grazing, 0, &[]).list,
        vec![struck_target(0.5, 3, HEAD)]
    );
}
