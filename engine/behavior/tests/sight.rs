//! M13 step 7: sight. Zones (an all-round circle, a main cone, a long narrow cone), each with its
//! own detection rate, scaled by the target's movement, posture and visible fraction; and
//! staggered checks by a hash of the entity.
//!
//! The three occlusion rays that produce the visible fraction need `Solids::cast` (M9 step 3),
//! which this crate doesn't have yet, so here the fraction is given.

use core::f64::consts::PI;

use engine_behavior::sense::{Eye, SightSettings, SightZone, Sighting, Stagger, Target};
use engine_core::math::{cos, sin};
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const NEAR: SightZone = SightZone {
    range: 10.0,
    half_angle: PI,
    rate: 4.0,
};
const MAIN: SightZone = SightZone {
    range: 100.0,
    half_angle: PI / 3.0,
    rate: 1.0,
};
const FAR: SightZone = SightZone {
    range: 300.0,
    half_angle: PI / 12.0,
    rate: 0.25,
};

fn deer() -> SightSettings {
    SightSettings {
        zones: vec![NEAR, MAIN, FAR],
    }
}

/// An eye at the origin looking along +x.
fn eye() -> Eye {
    Eye {
        pos: Vec2::ZERO,
        facing: Vec2::new(1.0, 0.0),
    }
}

/// A plainly visible target at `distance` and `degrees` to the left of the facing direction.
fn at(distance: f64, degrees: f64) -> Target {
    let a = degrees * PI / 180.0;
    Target::plain(Vec2::new(distance * cos(a), distance * sin(a)))
}

fn rate(settings: &SightSettings, target: &Target) -> Option<f64> {
    settings.see(&eye(), target).map(|s| s.rate)
}

#[test]
fn the_main_cone_ends_at_its_half_angle() {
    let s = deer();
    assert_eq!(rate(&s, &at(50.0, 0.0)), Some(1.0));
    assert_eq!(rate(&s, &at(50.0, 59.9)), Some(1.0));
    assert_eq!(rate(&s, &at(50.0, -59.9)), Some(1.0));
    assert_eq!(rate(&s, &at(50.0, 60.1)), None);
    assert_eq!(rate(&s, &at(50.0, -60.1)), None);
    assert_eq!(rate(&s, &at(50.0, 180.0)), None);
}

#[test]
fn the_main_cone_ends_at_its_range_and_the_end_is_inside() {
    let s = deer();
    assert_eq!(rate(&s, &Target::plain(Vec2::new(100.0, 0.0))), Some(1.0));
    // Past the main cone, straight ahead is still in the long narrow cone.
    assert_eq!(rate(&s, &Target::plain(Vec2::new(100.5, 0.0))), Some(0.25));
    // Off to the side there is nothing beyond the main cone.
    assert_eq!(rate(&s, &at(99.9, 30.0)), Some(1.0));
    assert_eq!(rate(&s, &at(100.1, 30.0)), None);
}

#[test]
fn the_near_circle_sees_all_round() {
    let s = deer();
    for degrees in [0.0, 90.0, 135.0, 180.0, -90.0] {
        assert_eq!(rate(&s, &at(9.9, degrees)), Some(4.0), "{degrees} degrees");
    }
    assert_eq!(rate(&s, &Target::plain(Vec2::new(-10.0, 0.0))), Some(4.0));
    assert_eq!(rate(&s, &Target::plain(Vec2::new(-10.5, 0.0))), None);
}

#[test]
fn the_far_cone_is_long_and_narrow() {
    let s = deer();
    assert_eq!(rate(&s, &at(250.0, 14.9)), Some(0.25));
    assert_eq!(rate(&s, &at(250.0, 15.1)), None);
    assert_eq!(rate(&s, &Target::plain(Vec2::new(300.0, 0.0))), Some(0.25));
    assert_eq!(rate(&s, &Target::plain(Vec2::new(300.5, 0.0))), None);
}

#[test]
fn where_zones_overlap_the_highest_rate_counts_and_its_zone_is_named() {
    let s = deer();
    // Inside all three.
    let seen = s.see(&eye(), &at(5.0, 0.0)).unwrap();
    assert_eq!((seen.rate, seen.zone), (4.0, 0));
    // Inside the main and far cones.
    let seen = s.see(&eye(), &at(50.0, 5.0)).unwrap();
    assert_eq!((seen.rate, seen.zone), (1.0, 1));
    // Only the far cone.
    let seen = s.see(&eye(), &at(200.0, 5.0)).unwrap();
    assert_eq!((seen.rate, seen.zone), (0.25, 2));
    // Equal rates: the earlier zone is named.
    let twins = SightSettings {
        zones: vec![MAIN, MAIN],
    };
    assert_eq!(twins.see(&eye(), &at(50.0, 0.0)).unwrap().zone, 0);
}

#[test]
fn movement_posture_and_the_visible_fraction_scale_the_rate() {
    let s = deer();
    let pos = Vec2::new(50.0, 0.0);
    let target = |movement: f64, posture: f64, visible: f64| Target {
        pos,
        movement,
        posture,
        visible,
    };
    assert_eq!(rate(&s, &target(1.0, 1.0, 1.0)), Some(1.0));
    // Running doubles it, crouching halves it, a third of the body showing thirds it.
    assert_eq!(rate(&s, &target(2.0, 1.0, 1.0)), Some(2.0));
    assert_eq!(rate(&s, &target(1.0, 0.5, 1.0)), Some(0.5));
    assert_eq!(rate(&s, &target(2.0, 0.5, 0.25)), Some(0.25));
    // Standing dead still with a factor of 0 isn't seen at all, nor is a hidden target.
    assert_eq!(rate(&s, &target(0.0, 1.0, 1.0)), None);
    assert_eq!(rate(&s, &target(1.0, 0.0, 1.0)), None);
    assert_eq!(rate(&s, &target(1.0, 1.0, 0.0)), None);
    // The visible fraction is a fraction: above 1 counts as 1. Factors may exceed 1.
    assert_eq!(rate(&s, &target(1.0, 1.0, 7.0)), Some(1.0));
    // Nonsense factors read as not seen, never as a negative or NaN rate.
    assert_eq!(rate(&s, &target(-1.0, 1.0, 1.0)), None);
    assert_eq!(rate(&s, &target(1.0, f64::NAN, 1.0)), None);
    assert_eq!(rate(&s, &target(1.0, 1.0, -0.5)), None);
}

#[test]
fn a_sighting_gives_the_distance_and_the_direction() {
    let s = SightSettings {
        zones: vec![SightZone {
            range: 100.0,
            half_angle: PI,
            rate: 1.0,
        }],
    };
    let e = Eye {
        pos: Vec2::new(10.0, 20.0),
        facing: Vec2::new(0.0, 3.0),
    };
    assert_eq!(
        s.see(&e, &Target::plain(Vec2::new(40.0, 60.0))),
        Some(Sighting {
            rate: 1.0,
            distance: 50.0,
            direction: Vec2::new(0.6, 0.8),
            zone: 0,
        })
    );
}

#[test]
fn the_facing_need_not_be_unit_length() {
    let s = deer();
    let long = Eye {
        pos: Vec2::ZERO,
        facing: Vec2::new(250.0, 0.0),
    };
    for target in [at(50.0, 59.9), at(50.0, 60.1), at(250.0, 14.9)] {
        assert_eq!(s.see(&long, &target), s.see(&eye(), &target));
    }
}

#[test]
fn an_eye_with_no_facing_sees_only_all_round_zones() {
    let s = deer();
    let blind_ahead = Eye {
        pos: Vec2::ZERO,
        facing: Vec2::ZERO,
    };
    assert_eq!(
        s.see(&blind_ahead, &at(5.0, 0.0)).map(|x| x.rate),
        Some(4.0)
    );
    assert_eq!(s.see(&blind_ahead, &at(50.0, 0.0)), None);
}

#[test]
fn a_target_on_the_eye_is_in_every_zone() {
    let s = SightSettings {
        zones: vec![FAR, MAIN],
    };
    let seen = s.see(&eye(), &Target::plain(Vec2::ZERO)).unwrap();
    assert_eq!(seen.distance, 0.0);
    assert_eq!(seen.direction, Vec2::ZERO);
    assert_eq!((seen.rate, seen.zone), (1.0, 1));
}

#[test]
fn no_zones_see_nothing() {
    let s = SightSettings { zones: Vec::new() };
    assert_eq!(s.see(&eye(), &at(1.0, 0.0)), None);
    assert_eq!(s.reach(), 0.0);
}

#[test]
fn reach_is_the_longest_range() {
    assert_eq!(deer().reach(), 300.0);
}

#[test]
fn a_check_every_step_is_always_due() {
    for every in [0, 1] {
        let s = Stagger { every, seed: 7 };
        for step in 0..10 {
            assert!(s.due(3, step));
        }
        assert_eq!(s.elapsed(0.5), 0.5);
    }
}

#[test]
fn a_staggered_check_is_due_once_in_every_n_steps() {
    let s = Stagger { every: 6, seed: 7 };
    for entity in 0..200 {
        for start in [0u32, 1, 5, 1000] {
            let due = (start..start + 6).filter(|&t| s.due(entity, t)).count();
            assert_eq!(due, 1, "entity {entity} from step {start}");
        }
        // The same steps every time round.
        for step in 0..12 {
            assert_eq!(s.due(entity, step), s.due(entity, step + 6));
        }
    }
}

#[test]
fn staggering_spreads_entities_over_the_phases_by_hash() {
    let s = Stagger { every: 6, seed: 7 };
    let mut counts = [0u32; 6];
    for entity in 0..600 {
        let phase = (0..6).find(|&t| s.due(entity, t)).unwrap();
        counts[phase as usize] += 1;
    }
    // 100 each on average; a hash won't leave a phase near empty.
    assert!(counts.iter().all(|&c| c > 50), "{counts:?}");
    // Another seed gives another spread; the same seed gives the same one.
    let other = Stagger { every: 6, seed: 8 };
    assert!((0..600).any(|e| s.due(e, 0) != other.due(e, 0)));
    assert!((0..600).all(|e| s.due(e, 0) == Stagger { every: 6, seed: 7 }.due(e, 0)));
}

#[test]
fn a_staggered_check_covers_the_time_since_the_last_one() {
    let s = Stagger { every: 6, seed: 7 };
    assert_eq!(s.elapsed(0.25), 1.5);
}
