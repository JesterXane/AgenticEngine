//! M9 step 5: shot spread. A `Spread` is a setting: either a fixed table of offsets or a disc
//! filled by hashed offsets with a centre-weight exponent, scaled by the cone's radius, with an
//! optional pellet straight down the aim. Offsets come from `hash3(shot, pellet, _, seed)`, so
//! there is no random-number state: the same shot always throws the same pattern.
//!
//! Written before the code; not run yet.

use engine_core::vec::{Vec2, Vec3};
use engine_physics::{Spread, aim_axes};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn v2(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

const FORWARD: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const RIGHT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// A three by three grid, as a fixed pattern.
fn grid() -> Vec<Vec2> {
    let mut offsets = Vec::new();
    for y in [-1.0, 0.0, 1.0] {
        for x in [-1.0, 0.0, 1.0] {
            offsets.push(v2(x * 0.5, y * 0.5));
        }
    }
    offsets
}

#[test]
fn a_table_gives_its_offsets_exactly_whatever_the_shot_or_seed() {
    let spread = Spread::table(grid(), 0.1);
    assert_eq!(spread.pellets(), 9);
    assert_eq!(spread.radius(), 0.1);
    for (shot, seed) in [(0, 0), (7, 1621), (u32::MAX, u64::MAX)] {
        for (i, &offset) in grid().iter().enumerate() {
            assert_eq!(spread.offset(shot, i as u32, seed), offset);
        }
    }
}

#[test]
fn a_centre_pellet_is_pellet_zero_and_the_rest_follow() {
    let spread = Spread::table(grid(), 0.1).with_centre_pellet();
    assert_eq!(spread.pellets(), 10);
    assert_eq!(spread.offset(3, 0, 5), Vec2::ZERO);
    for (i, &offset) in grid().iter().enumerate() {
        assert_eq!(spread.offset(3, i as u32 + 1, 5), offset);
    }
    // On a disc the count stays as given: one of the pellets is the centre one.
    let disc = Spread::disc(12, 0.5, 0.1).with_centre_pellet();
    assert_eq!(disc.pellets(), 12);
    for shot in 0..50 {
        assert_eq!(disc.offset(shot, 0, 99), Vec2::ZERO);
        assert_eq!(disc.direction(FORWARD, RIGHT, UP, shot, 0, 99), FORWARD);
    }
    // Without the flag, pellet 0 is thrown like the others.
    let plain = Spread::disc(12, 0.5, 0.1);
    assert!((0..50).any(|shot| plain.offset(shot, 0, 99) != Vec2::ZERO));
}

#[test]
fn the_same_shot_and_seed_throw_the_same_pellets() {
    let spread = Spread::disc(40, 0.5, 0.05);
    let pattern = |shot: u32, seed: u64| -> Vec<Vec2> {
        (0..spread.pellets())
            .map(|pellet| spread.offset(shot, pellet, seed))
            .collect()
    };
    assert_eq!(pattern(3, 1621), pattern(3, 1621));
    assert_ne!(pattern(3, 1621), pattern(4, 1621));
    assert_ne!(pattern(3, 1621), pattern(3, 1622));
    // Pellets of one shot differ from each other.
    let one = pattern(3, 1621);
    for (i, a) in one.iter().enumerate() {
        for b in &one[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

/// The share of 100,000 pellets (2,500 shots of 40) whose offset passes `test`.
fn share(spread: &Spread, test: impl Fn(Vec2) -> bool) -> f64 {
    let mut inside = 0;
    for shot in 0..2_500 {
        for pellet in 0..40 {
            if test(spread.offset(shot, pellet, 1621)) {
                inside += 1;
            }
        }
    }
    inside as f64 / 100_000.0
}

#[test]
fn an_even_disc_puts_a_quarter_of_its_pellets_inside_half_the_radius() {
    // Radius = sqrt(u) fills the disc evenly (MathWorld, "Disk Point Picking",
    // https://mathworld.wolfram.com/DiskPointPicking.html, as read for the design document),
    // so the share inside half the radius is the area's share, 1/4.
    let even = Spread::disc(40, 0.5, 0.1);
    assert_eq!(even.pellets(), 40);
    let quarter = share(&even, |o| o.length() < 0.5);
    assert!((quarter - 0.25).abs() < 0.01, "{quarter}");
    // Every pellet is inside the disc, and they fall evenly around the centre.
    assert_eq!(share(&even, |o| o.length() <= 1.0 + 1.0e-12), 1.0);
    for (name, part, expected) in [
        ("right", share(&even, |o| o.x > 0.0), 0.5),
        ("upper", share(&even, |o| o.y > 0.0), 0.5),
        (
            "upper right",
            share(&even, |o| o.x > 0.0 && o.y > 0.0),
            0.25,
        ),
        ("lower left", share(&even, |o| o.x < 0.0 && o.y < 0.0), 0.25),
    ] {
        assert!((part - expected).abs() < 0.01, "{name}: {part}");
    }
    // A share inside radius r is r^2: check the outer ring too.
    let ring = share(&even, |o| o.length() > 0.9);
    assert!((ring - 0.19).abs() < 0.01, "{ring}");
}

#[test]
fn a_larger_exponent_weights_the_centre() {
    // With radius = u^e the share inside radius r is r^(1/e).
    let heavy = Spread::disc(40, 1.0, 0.1);
    let half = share(&heavy, |o| o.length() < 0.5);
    assert!((half - 0.5).abs() < 0.01, "{half}");
    let heavier = Spread::disc(40, 2.0, 0.1);
    let most = share(&heavier, |o| o.length() < 0.25);
    assert!((most - 0.5).abs() < 0.01, "{most}");
}

#[test]
fn directions_are_unit_vectors_built_from_the_aim_and_the_offset() {
    // One offset to the right by the whole radius, one up: 3-4-5 triangles with radius 0.75.
    let spread = Spread::table(vec![v2(1.0, 0.0), v2(0.0, 1.0), v2(0.0, 0.0)], 0.75);
    assert_eq!(
        spread.direction(FORWARD, RIGHT, UP, 0, 0, 0),
        v(0.6, 0.8, 0.0)
    );
    assert_eq!(
        spread.direction(FORWARD, RIGHT, UP, 0, 1, 0),
        v(0.0, 0.8, 0.6)
    );
    assert_eq!(spread.direction(FORWARD, RIGHT, UP, 0, 2, 0), FORWARD);
    // A radius of zero sends every pellet down the aim.
    let tight = Spread::disc(8, 0.5, 0.0);
    for pellet in 0..8 {
        assert_eq!(tight.direction(FORWARD, RIGHT, UP, 5, pellet, 5), FORWARD);
    }
}

#[test]
fn every_pellet_stays_inside_the_cone() {
    let radius = 0.2;
    let spread = Spread::disc(40, 0.5, radius);
    let (forward, right, up) = {
        let forward = v(3.0, 4.0, 1.0).normalized_or_zero();
        let (right, up) = aim_axes(forward);
        (forward, right, up)
    };
    // The cone's half angle has tangent `radius`, so its cosine is 1 / sqrt(1 + radius^2).
    let edge = 1.0 / (1.0 + radius * radius).sqrt();
    let mut widest: f64 = 1.0;
    for shot in 0..500 {
        for pellet in 0..40 {
            let d = spread.direction(forward, right, up, shot, pellet, 7);
            assert!((d.length() - 1.0).abs() < 1.0e-14);
            let along = d.dot(forward);
            assert!(
                along >= edge - 1.0e-12,
                "shot {shot} pellet {pellet}: {along}"
            );
            widest = widest.min(along);
        }
    }
    // Some pellets get close to the cone's edge.
    assert!(widest < edge + 0.002, "{widest} against {edge}");
}

#[test]
fn the_aim_axes_are_the_shooters_right_and_up() {
    assert_eq!(aim_axes(FORWARD), (RIGHT, UP));
    assert_eq!(aim_axes(v(1.0, 0.0, 0.0)), (v(0.0, -1.0, 0.0), UP));
    // Aiming upward tips "up" backward; right stays level.
    assert_eq!(aim_axes(v(0.0, 0.6, 0.8)), (RIGHT, v(0.0, -0.8, 0.6)));
    // Straight up there is no level right to find: +x is used.
    assert_eq!(aim_axes(UP), (RIGHT, v(0.0, -1.0, 0.0)));
    // For any aim the three are unit vectors at right angles.
    for aim in [v(3.0, -4.0, 2.0), v(-1.0, -1.0, -5.0), v(0.2, 0.1, 0.0)] {
        let forward = aim.normalized_or_zero();
        let (right, up) = aim_axes(forward);
        assert!((right.length() - 1.0).abs() < 1.0e-14);
        assert!((up.length() - 1.0).abs() < 1.0e-14);
        assert!(right.dot(forward).abs() < 1.0e-14);
        assert!(up.dot(forward).abs() < 1.0e-14);
        assert!(right.dot(up).abs() < 1.0e-14);
        assert_eq!(right.z, 0.0);
        assert!(up.z >= 0.0);
    }
}

#[test]
#[should_panic(expected = "pellet")]
fn a_pellet_past_the_count_is_refused() {
    let _ = Spread::table(grid(), 0.1).offset(0, 9, 0);
}

#[test]
#[should_panic(expected = "exponent")]
fn an_exponent_that_is_not_above_zero_is_refused() {
    let _ = Spread::disc(8, 0.0, 0.1);
}

#[test]
#[should_panic(expected = "radius")]
fn a_negative_radius_is_refused() {
    let _ = Spread::table(grid(), -0.1);
}
