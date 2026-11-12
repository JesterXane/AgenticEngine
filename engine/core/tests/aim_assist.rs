//! Aim assist, the look side (track G, M10; `DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist"; design `docs/design/g-aim-assist.md`, whose proposed steps these follow).
//!
//! Step 1: candidates and the choice. The candidate at the smallest angle from
//! `EyePose::aim()` inside its window, the game's priority breaking ties, then the key; a
//! little stickiness to the current target; a window of fixed size in the world, never under a
//! minimum angle, fading past the weapon's range; cover as a flag the caller fills.
//!
//! Axes as `first_person`: x right, y forward, z up; yaw 0 looks along +y.
//!
//! Written before the code; not yet run.

use engine_core::aim_assist::{AimCandidate, AimWindow, AssistClass, AssistState, choose_target};
use engine_core::first_person::EyePose;
use engine_core::math::{atan2, cos, sin, sqrt};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec3;
use std::f64::consts::{FRAC_PI_4, PI};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-12, "{what}: {a} against {b}");
}

/// An eye at the origin, level, looking along +y.
fn eye() -> EyePose {
    EyePose::new(Vec3::ZERO)
}

/// A window of 0.5 units past the target's own size, no floor, a long range, no stickiness.
fn window() -> AimWindow {
    AimWindow {
        margin: 0.5,
        min_angle: 0.0,
        range: 1000.0,
        fade: 0.0,
        sticky: 0.0,
        tie: 0.0,
    }
}

fn at(key: u32, point: Vec3) -> AimCandidate<u32> {
    AimCandidate::new(key, point, 0.5)
}

fn chosen(
    pose: &EyePose,
    candidates: &[AimCandidate<u32>],
    window: &AimWindow,
    state: &mut AssistState<u32>,
) -> Option<u32> {
    choose_target(pose, candidates, window, state).map(|t| t.key)
}

#[test]
fn a_new_candidate_is_visible_still_and_of_no_priority() {
    let c = at(3, v(1.0, 2.0, 3.0));
    assert_eq!(c.key, 3);
    assert_eq!(c.point, v(1.0, 2.0, 3.0));
    assert_eq!(c.radius, 0.5);
    assert_eq!(c.velocity, Vec3::ZERO);
    assert_eq!(c.priority, 0);
    assert!(c.visible);
}

#[test]
fn a_target_dead_ahead_is_chosen_at_full_closeness() {
    let mut state = AssistState::new();
    let target =
        choose_target(&eye(), &[at(1, v(0.0, 10.0, 0.0))], &window(), &mut state).expect("chosen");
    assert_eq!(target.key, 1);
    assert_eq!(target.angle, 0.0);
    assert_eq!(target.closeness, 1.0);
    assert_eq!(target.reach, 1.0);
    assert_eq!(target.weight(), 1.0);
    close(target.distance, 10.0, "distance");
    assert_eq!(target.held, 0);
    assert_eq!(state.target, Some(1));
}

#[test]
fn the_window_is_the_targets_size_plus_the_margin() {
    // Radius 0.5 and margin 0.5 at 10 units: the window's edge is atan(1 / 10) off the aim,
    // its inner edge (the target itself) atan(0.5 / 10). The distance is the target's own
    // distance from the eye (`docs/spec/core.md`, "Aim assist"), so the targets sit on a
    // circle of radius 10 round the eye, `theta` off the aim.
    let level = |theta: f64| v(10.0 * sin(theta), 10.0 * cos(theta), 0.0);
    let edge = atan2(1.0, 10.0);
    let inner = atan2(0.5, 10.0);
    let theta = 0.75 * edge + 0.25 * inner;
    let mut state = AssistState::new();
    let t = choose_target(&eye(), &[at(1, level(theta))], &window(), &mut state)
        .expect("inside the window");
    close(t.distance, 10.0, "distance");
    close(t.angle, theta, "angle");
    close(t.outer, edge, "outer edge");
    close(t.inner, inner, "inner edge");
    // A straight ramp in angle between the edges: a quarter of the way in from the edge.
    close(t.closeness, 0.25, "the ramp");
    // Just inside the edge is chosen; past it is not.
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[at(1, level(edge - 1e-6))], &window(), &mut state),
        Some(1)
    );
    for theta in [edge + 1e-6, edge + 1e-4, -(edge + 1e-4), 0.5] {
        let mut state = AssistState::new();
        assert_eq!(
            chosen(&eye(), &[at(1, level(theta))], &window(), &mut state),
            None,
            "{theta}"
        );
    }
    // Exactly on the edge is out: a point target with no margin has a window of nothing, and
    // one dead ahead sits exactly on its edge.
    let bare = AimWindow {
        margin: 0.0,
        ..window()
    };
    let mut state = AssistState::new();
    assert_eq!(
        chosen(
            &eye(),
            &[AimCandidate::new(1, v(0.0, 10.0, 0.0), 0.0)],
            &bare,
            &mut state
        ),
        None
    );
    // Inside the target itself the closeness is full.
    let mut state = AssistState::new();
    let t = choose_target(&eye(), &[at(1, v(0.4, 10.0, 0.0))], &window(), &mut state).unwrap();
    assert_eq!(t.closeness, 1.0);
}

#[test]
fn the_window_shrinks_with_distance_but_not_under_its_floor() {
    // At 100 units the same window is a tenth as wide in angle.
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[at(1, v(5.0, 100.0, 0.0))], &window(), &mut state),
        None,
        "5 across at 100 is outside a window of 1"
    );
    // With a floor of 0.06 rad, it is inside.
    let floored = AimWindow {
        min_angle: 0.06,
        ..window()
    };
    let mut state = AssistState::new();
    let t = choose_target(&eye(), &[at(1, v(5.0, 100.0, 0.0))], &floored, &mut state)
        .expect("inside the floor");
    assert_eq!(t.outer, 0.06);
    // Up close the world size wins over the floor.
    let mut state = AssistState::new();
    let t = choose_target(&eye(), &[at(1, v(0.0, 2.0, 0.0))], &floored, &mut state).unwrap();
    close(t.outer, atan2(1.0, 2.0), "the world size up close");
}

#[test]
fn strength_fades_past_the_range_and_ends_at_its_end() {
    let ranged = AimWindow {
        range: 50.0,
        fade: 10.0,
        min_angle: 0.1,
        ..window()
    };
    let reach = |y: f64| {
        let mut state = AssistState::new();
        choose_target(&eye(), &[at(1, v(0.0, y, 0.0))], &ranged, &mut state).map(|t| t.reach)
    };
    assert_eq!(reach(49.0), Some(1.0));
    assert_eq!(reach(50.0), Some(1.0));
    close(reach(55.0).unwrap(), 0.5, "half way through the fade");
    assert_eq!(reach(60.0), None, "the fade's end");
    assert_eq!(reach(61.0), None);
    // With no fade, the range is a hard edge, and its end is still in.
    let hard = AimWindow {
        fade: 0.0,
        ..ranged
    };
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[at(1, v(0.0, 50.0, 0.0))], &hard, &mut state),
        Some(1)
    );
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[at(1, v(0.0, 50.001, 0.0))], &hard, &mut state),
        None
    );
}

#[test]
fn the_smallest_angle_wins() {
    let mut state = AssistState::new();
    let list = [at(1, v(0.6, 10.0, 0.0)), at(2, v(0.0, 10.0, 0.3))];
    assert_eq!(chosen(&eye(), &list, &window(), &mut state), Some(2));
}

#[test]
fn ties_go_to_the_higher_priority_then_the_smaller_key() {
    // Mirror images: exactly the same angle.
    let left = at(7, v(-0.5, 10.0, 0.0));
    let right = at(4, v(0.5, 10.0, 0.0));
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[left, right], &window(), &mut state),
        Some(4),
        "equal priority: the smaller key"
    );
    let left = AimCandidate {
        priority: 2,
        ..left
    };
    for list in [[left, right], [right, left]] {
        let mut state = AssistState::new();
        assert_eq!(chosen(&eye(), &list, &window(), &mut state), Some(7));
    }
    // Priority only breaks ties: a nearer angle still wins.
    let nearer = at(9, v(0.2, 10.0, 0.0));
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[left, right, nearer], &window(), &mut state),
        Some(9)
    );
}

#[test]
fn hidden_candidates_are_left_out() {
    let hidden = AimCandidate {
        visible: false,
        ..at(1, v(0.0, 10.0, 0.0))
    };
    let other = at(2, v(0.6, 10.0, 0.0));
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[hidden, other], &window(), &mut state),
        Some(2)
    );
    let mut state = AssistState::new();
    assert_eq!(chosen(&eye(), &[hidden], &window(), &mut state), None);
}

#[test]
fn a_candidate_at_the_eye_or_behind_it_is_not_chosen() {
    let mut state = AssistState::new();
    let list = [at(1, Vec3::ZERO), at(2, v(0.0, -10.0, 0.0))];
    assert_eq!(chosen(&eye(), &list, &window(), &mut state), None);
}

#[test]
fn no_candidates_chooses_nothing_and_clears_the_state() {
    let mut state = AssistState::new();
    chosen(&eye(), &[at(1, v(0.0, 10.0, 0.0))], &window(), &mut state);
    assert_eq!(state.target, Some(1));
    assert_eq!(chosen(&eye(), &[], &window(), &mut state), None);
    assert_eq!(state, AssistState::new());
}

#[test]
fn the_order_candidates_come_in_does_not_matter() {
    let mut rng = Pcg32::new(10, 1);
    for case in 0..200 {
        let mut list: Vec<AimCandidate<u32>> = (0..12)
            .map(|k| AimCandidate {
                priority: rng.below(3) as i32,
                visible: rng.below(5) != 0,
                ..AimCandidate::new(
                    k,
                    v(
                        rng.range_f64(-2.0, 2.0),
                        rng.range_f64(5.0, 40.0),
                        rng.range_f64(-1.0, 1.0),
                    ),
                    rng.range_f64(0.1, 1.0),
                )
            })
            .collect();
        // Some exact ties: a mirror image of the first candidate.
        let mirror = AimCandidate {
            key: 100,
            point: v(0.0 - list[0].point.x, list[0].point.y, list[0].point.z),
            ..list[0]
        };
        list.push(mirror);
        let mut first = AssistState::new();
        let want = choose_target(&eye(), &list, &window(), &mut first);
        for _ in 0..4 {
            for i in (1..list.len()).rev() {
                list.swap(i, rng.below(i as u32 + 1) as usize);
            }
            let mut state = AssistState::new();
            let got = choose_target(&eye(), &list, &window(), &mut state);
            assert_eq!(got, want, "case {case}");
            assert_eq!(state, first, "case {case}");
        }
    }
}

#[test]
fn the_current_target_is_sticky_and_lets_go() {
    let sticky = AimWindow {
        sticky: 0.02,
        ..window()
    };
    let mut state = AssistState::new();
    // A alone is chosen.
    let a = at(1, v(0.3, 10.0, 0.0));
    assert_eq!(chosen(&eye(), &[a], &sticky, &mut state), Some(1));
    // B comes a little nearer the aim than A (by about 0.01 rad, under the stickiness): A holds.
    let b = at(2, v(0.2, 10.0, 0.0));
    assert_eq!(chosen(&eye(), &[a, b], &sticky, &mut state), Some(1));
    assert_eq!(chosen(&eye(), &[b, a], &sticky, &mut state), Some(1));
    // Without stickiness B would win at once.
    let mut fresh = AssistState::new();
    assert_eq!(chosen(&eye(), &[a, b], &window(), &mut fresh), Some(2));
    // B nearer by more than the stickiness (about 0.03 rad): B takes over.
    let b = at(2, v(0.0, 10.0, 0.0));
    assert_eq!(chosen(&eye(), &[a, b], &sticky, &mut state), Some(2));
    // A leaves its window: however sticky, it is let go.
    let mut state = AssistState::new();
    let very = AimWindow {
        sticky: 1.0,
        ..window()
    };
    assert_eq!(chosen(&eye(), &[a], &very, &mut state), Some(1));
    let gone = at(1, v(3.0, 10.0, 0.0));
    let other = at(2, v(-0.9, 10.0, 0.0));
    assert_eq!(chosen(&eye(), &[gone, other], &very, &mut state), Some(2));
    // And a target that is hidden is let go.
    let hidden = AimCandidate {
        visible: false,
        ..at(2, v(-0.9, 10.0, 0.0))
    };
    assert_eq!(chosen(&eye(), &[hidden], &very, &mut state), None);
    assert_eq!(state.target, None);
}

#[test]
fn held_counts_the_steps_a_target_is_kept() {
    let mut state = AssistState::new();
    let a = at(1, v(0.3, 10.0, 0.0));
    let b = at(2, v(0.0, 10.0, 0.0));
    for want in 0..5 {
        let t = choose_target(&eye(), &[a], &window(), &mut state).unwrap();
        assert_eq!(t.held, want);
        assert_eq!(state.held, want);
    }
    let t = choose_target(&eye(), &[a, b], &window(), &mut state).unwrap();
    assert_eq!((t.key, t.held), (2, 0), "a new target starts again");
    // It saturates rather than wrapping.
    let mut state = AssistState {
        target: Some(1),
        held: u32::MAX,
        ..AssistState::new()
    };
    let t = choose_target(&eye(), &[a], &window(), &mut state).unwrap();
    assert_eq!(t.held, u32::MAX);
}

#[test]
fn the_offset_is_the_turn_that_would_centre_the_target() {
    // Up and to the right at 45°: a yaw of π/4 and a pitch of atan(z / floor distance).
    let wide = AimWindow {
        min_angle: 1.5,
        ..window()
    };
    let mut state = AssistState::new();
    let t = choose_target(&eye(), &[at(1, v(10.0, 10.0, 2.0))], &wide, &mut state).unwrap();
    close(t.offset.x, FRAC_PI_4, "yaw");
    close(t.offset.y, atan2(2.0, sqrt(200.0)), "pitch");
    // From a turned and tilted eye, the offset is relative to where it looks.
    let pose = EyePose {
        yaw: 0.3,
        pitch: 0.1,
        ..eye()
    };
    let mut state = AssistState::new();
    let t = choose_target(&pose, &[at(1, v(10.0, 10.0, 2.0))], &wide, &mut state).unwrap();
    close(t.offset.x, FRAC_PI_4 - 0.3, "yaw from a turned eye");
    close(
        t.offset.y,
        atan2(2.0, sqrt(200.0)) - 0.1,
        "pitch from a tilted eye",
    );
    // Across the half turn the yaw offset takes the short way round.
    let pose = EyePose {
        yaw: PI - 0.05,
        ..eye()
    };
    let behind = v(0.0 - 10.0 * sin(0.05), -10.0 * cos(0.05), 0.0);
    let mut state = AssistState::new();
    let t = choose_target(&pose, &[at(1, behind)], &wide, &mut state).unwrap();
    close(t.offset.x, 0.1, "the short way round");
}

#[test]
fn the_state_hashes_its_target_and_how_long_it_is_held() {
    let none: AssistState<u32> = AssistState::new();
    let some = AssistState {
        target: Some(3),
        held: 4,
        ..AssistState::new()
    };
    let mut expected = StateHasher::new();
    true.hash_state(&mut expected);
    3u32.hash_state(&mut expected);
    4u32.hash_state(&mut expected);
    some.last_class.hash_state(&mut expected);
    assert_eq!(state_hash(&some), expected.finish());
    for other in [
        none,
        AssistState {
            target: Some(2),
            ..some
        },
        AssistState { held: 5, ..some },
        AssistState {
            last_class: AssistClass::Pad,
            ..some
        },
        AssistState {
            target: Some(0),
            held: 0,
            ..none
        },
    ] {
        assert_ne!(state_hash(&other), state_hash(&some), "{other:?}");
    }
    // No target is not the same as target 0.
    let zero = AssistState {
        target: Some(0u32),
        ..none
    };
    assert_ne!(state_hash(&zero), state_hash(&none));
}

#[test]
fn a_window_checks_its_numbers() {
    assert!(window().check().is_ok());
    for bad in [
        AimWindow {
            margin: -1.0,
            ..window()
        },
        AimWindow {
            min_angle: f64::NAN,
            ..window()
        },
        AimWindow {
            min_angle: PI,
            ..window()
        },
        AimWindow {
            range: -1.0,
            ..window()
        },
        AimWindow {
            fade: f64::INFINITY,
            ..window()
        },
        AimWindow {
            sticky: -0.1,
            ..window()
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

// The tie band (`DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist as built", answer 2):
// angles within a small band of the smallest count as tied, and then the game's priority
// decides.

fn banded(tie: f64) -> AimWindow {
    AimWindow { tie, ..window() }
}

fn with_priority(c: AimCandidate<u32>, priority: i32) -> AimCandidate<u32> {
    AimCandidate { priority, ..c }
}

#[test]
fn inside_the_tie_band_priority_wins() {
    // A at about 0.02 rad, priority 0; B at about 0.025, priority 1: within a band of 0.01.
    let a = at(1, v(0.2, 10.0, 0.0));
    let b = with_priority(at(2, v(0.25, 10.0, 0.0)), 1);
    for list in [[a, b], [b, a]] {
        let mut state = AssistState::new();
        assert_eq!(chosen(&eye(), &list, &banded(0.01), &mut state), Some(2));
    }
}

#[test]
fn outside_the_tie_band_the_smaller_angle_wins() {
    // B at about 0.04 rad: 0.02 past A, outside a band of 0.01.
    let a = at(1, v(0.2, 10.0, 0.0));
    let b = with_priority(at(2, v(0.4, 10.0, 0.0)), 1);
    for list in [[a, b], [b, a]] {
        let mut state = AssistState::new();
        assert_eq!(chosen(&eye(), &list, &banded(0.01), &mut state), Some(1));
    }
}

#[test]
fn within_the_band_at_equal_priority_the_smaller_angle_then_the_key_wins() {
    let a = at(5, v(0.25, 10.0, 0.0));
    let b = at(6, v(0.2, 10.0, 0.0));
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[a, b], &banded(0.01), &mut state),
        Some(6),
        "the smaller angle"
    );
    let mirror = at(3, v(-0.2, 10.0, 0.0));
    let mut state = AssistState::new();
    assert_eq!(
        chosen(&eye(), &[b, mirror], &banded(0.01), &mut state),
        Some(3),
        "then the smaller key"
    );
}

#[test]
fn a_band_of_zero_is_exact_ties_only() {
    // A hair apart, priority can't win with no band...
    let a = at(1, v(0.2, 10.0, 0.0));
    let b = with_priority(at(2, v(0.2000001, 10.0, 0.0)), 5);
    let mut state = AssistState::new();
    assert_eq!(chosen(&eye(), &[a, b], &banded(0.0), &mut state), Some(1));
    // ...but does at an exact tie.
    let b = with_priority(at(2, v(-0.2, 10.0, 0.0)), 5);
    let mut state = AssistState::new();
    assert_eq!(chosen(&eye(), &[a, b], &banded(0.0), &mut state), Some(2));
}

#[test]
fn with_a_band_the_order_candidates_come_in_still_does_not_matter() {
    let mut rng = Pcg32::new(11, 3);
    let band = banded(0.005);
    for case in 0..200 {
        let mut list: Vec<AimCandidate<u32>> = (0..12)
            .map(|k| AimCandidate {
                priority: rng.below(3) as i32,
                ..AimCandidate::new(
                    k,
                    v(
                        rng.range_f64(-1.0, 1.0),
                        rng.range_f64(8.0, 30.0),
                        rng.range_f64(-0.5, 0.5),
                    ),
                    rng.range_f64(0.3, 1.0),
                )
            })
            .collect();
        let mut first = AssistState::new();
        let want = choose_target(&eye(), &list, &band, &mut first);
        for _ in 0..4 {
            for i in (1..list.len()).rev() {
                list.swap(i, rng.below(i as u32 + 1) as usize);
            }
            let mut state = AssistState::new();
            assert_eq!(
                choose_target(&eye(), &list, &band, &mut state),
                want,
                "case {case}"
            );
        }
    }
}

#[test]
fn a_window_checks_its_tie_band() {
    assert!(banded(0.01).check().is_ok());
    assert!(banded(-0.01).check().is_err());
    assert!(banded(f64::NAN).check().is_err());
}
