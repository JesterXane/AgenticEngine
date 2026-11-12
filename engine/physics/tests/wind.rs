//! The wind helper (`DECISIONS.md`, "Track G, M13 wind and scent, and M13 as built", Nov 11):
//! one wind for the whole field, computed from settings, a seed and the step number, with no
//! stored state. It holds a direction for a while with a small drift, then swings to a new one
//! over a few seconds. There are no gusts.
//!
//! Written before the code; not run yet.

use core::f64::consts::PI;

use engine_core::math::{cos, sin};
use engine_core::vec::Vec2;
use engine_physics::{Wind, WindSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SEED: u64 = 1621;

/// A westerly that may sit up to 60 degrees either side, holding 5 to 15 seconds at 60 steps a
/// second and swinging over 2 seconds, with no drift.
fn steady_holds() -> WindSettings {
    WindSettings {
        prevailing: 0.0,
        spread: PI / 3.0,
        min_speed: 50.0,
        max_speed: 300.0,
        min_hold: 300,
        max_hold: 900,
        swing: 120,
        drift: 0.0,
        drift_period: 240,
    }
}

/// The same with a drift of up to 0.1 radians.
fn drifting() -> WindSettings {
    WindSettings {
        drift: 0.1,
        ..steady_holds()
    }
}

/// The wind over `steps` steps, split into runs of holding and swinging: `(swinging, first
/// step, length)`.
fn runs(settings: &WindSettings, steps: u32) -> Vec<(bool, u32, u32)> {
    let mut out: Vec<(bool, u32, u32)> = Vec::new();
    for step in 0..steps {
        let swinging = settings.at(step, SEED).swinging;
        match out.last_mut() {
            Some((kind, _, length)) if *kind == swinging => *length += 1,
            _ => out.push((swinging, step, 1)),
        }
    }
    out
}

#[test]
fn the_same_step_and_seed_give_the_same_wind() {
    let s = drifting();
    for step in [0, 1, 59, 60, 1_000, 123_456] {
        assert_eq!(s.at(step, SEED), s.at(step, SEED));
        assert_eq!(s.vector(step, SEED), s.at(step, SEED).velocity);
    }
    // Another seed is another day's weather.
    assert!((0..5_000).any(|step| s.at(step, SEED) != s.at(step, SEED + 1)));
}

#[test]
fn any_step_can_be_asked_in_any_order() {
    // No stored state: a scan backwards, or a jump straight to a late step, gives what a scan
    // forwards gives.
    let s = drifting();
    let forwards: Vec<Wind> = (0..3_000).map(|step| s.at(step, SEED)).collect();
    let mut backwards: Vec<Wind> = (0..3_000).rev().map(|step| s.at(step, SEED)).collect();
    backwards.reverse();
    assert_eq!(forwards, backwards);
    assert_eq!(s.at(2_999, SEED), forwards[2_999]);
    // The far end of the step counter is as cheap as the start, and still a wind.
    for step in [u32::MAX - 1, u32::MAX, 4_000_000_000] {
        let w = s.at(step, SEED);
        assert!(w.velocity.x.is_finite() && w.velocity.y.is_finite());
        assert!(w.speed >= 50.0 - 1e-9 && w.speed <= 300.0 + 1e-9);
    }
}

#[test]
fn the_vector_is_the_speed_along_the_angle() {
    let s = drifting();
    for step in (0..20_000).step_by(37) {
        let w = s.at(step, SEED);
        assert_eq!(w.direction, Vec2::new(cos(w.angle), sin(w.angle)));
        assert_eq!(w.velocity, w.direction * w.speed);
        assert!((w.velocity.length() - w.speed).abs() <= 1e-9);
    }
}

#[test]
fn a_hold_keeps_one_direction_and_speed_within_the_settings() {
    let s = steady_holds();
    let runs = runs(&s, 100_000);
    let mut holds = 0;
    for &(swinging, first, length) in &runs {
        if swinging {
            continue;
        }
        holds += 1;
        let start = s.at(first, SEED);
        // The direction it blows toward stays within the spread of the prevailing one.
        assert!(
            start.angle.abs() <= PI / 3.0 + 1e-12,
            "angle {} at step {first}",
            start.angle
        );
        assert!(start.speed >= 50.0 - 1e-9 && start.speed <= 300.0 + 1e-9);
        // With no drift, nothing at all changes during a hold: there are no gusts.
        for step in first..first + length {
            assert_eq!(
                s.at(step, SEED),
                start,
                "step {step} of the hold at {first}"
            );
        }
    }
    assert!(holds > 100, "{holds} holds in 100,000 steps");
}

#[test]
fn holds_last_between_the_shortest_and_the_longest_and_swings_take_their_time() {
    let s = steady_holds();
    let runs = runs(&s, 100_000);
    // The first and last runs are cut off by the ends of the scan.
    let whole = &runs[1..runs.len() - 1];
    let mut hold_lengths: Vec<u32> = Vec::new();
    for &(swinging, first, length) in whole {
        if swinging {
            assert_eq!(length, 120, "the swing at step {first}");
        } else {
            assert!(
                (300..=900).contains(&length),
                "a hold of {length} steps at step {first}"
            );
            hold_lengths.push(length);
        }
    }
    // Holds and swings take turns.
    for pair in whole.windows(2) {
        assert_ne!(pair[0].0, pair[1].0);
    }
    // The holds are not all the same length: some are short and some long.
    let shortest = hold_lengths.iter().min().unwrap();
    let longest = hold_lengths.iter().max().unwrap();
    assert!(*shortest < 450 && *longest > 750, "{shortest} to {longest}");
}

#[test]
fn equal_shortest_and_longest_holds_give_a_regular_wind() {
    let s = WindSettings {
        min_hold: 600,
        max_hold: 600,
        ..steady_holds()
    };
    let runs = runs(&s, 20_000);
    for &(swinging, first, length) in &runs[1..runs.len() - 1] {
        assert_eq!(length, if swinging { 120 } else { 600 }, "at step {first}");
    }
}

#[test]
fn a_swing_turns_smoothly_from_the_old_direction_to_the_new() {
    let s = steady_holds();
    let runs = runs(&s, 100_000);
    let mut swings = 0;
    let mut left = false;
    let mut right = false;
    for &(swinging, first, length) in &runs[1..runs.len() - 1] {
        if !swinging {
            continue;
        }
        swings += 1;
        let before = s.at(first - 1, SEED);
        let after = s.at(first + length, SEED);
        let turn = after.angle - before.angle;
        left |= turn > 0.0;
        right |= turn < 0.0;
        // Each step turns the same way, never by more than one and a half times an even share
        // (the steepest part of the ease), and the speed changes alongside.
        let mut last = before;
        for step in first..=first + length {
            let now = s.at(step, SEED);
            let moved = now.angle - last.angle;
            assert!(
                moved * turn >= -1e-12,
                "step {step} turns back: {moved} in a turn of {turn}"
            );
            assert!(
                moved.abs() <= 1.5 * turn.abs() / 120.0 + 1e-12,
                "step {step} jumps by {moved} in a turn of {turn}"
            );
            let low = before.speed.min(after.speed) - 1e-9;
            let high = before.speed.max(after.speed) + 1e-9;
            assert!(now.speed >= low && now.speed <= high);
            last = now;
        }
        assert_eq!(last, after);
    }
    assert!(swings > 100);
    assert!(left && right, "the wind only ever turned one way");
}

#[test]
fn the_wind_never_jumps() {
    // Step to step, the vector changes a little at most: a swing's steepest step, at top
    // speed, plus the drift's.
    let s = drifting();
    let turn = 1.5 * (2.0 * PI / 3.0) / 120.0 + 1.5 * 0.2 / 240.0;
    let most = 300.0 * turn + 1.5 * 250.0 / 120.0 + 1e-9;
    let mut last = s.at(0, SEED).velocity;
    for step in 1..100_000 {
        let now = s.at(step, SEED).velocity;
        assert!(
            (now - last).length() <= most,
            "step {step}: {last:?} to {now:?}"
        );
        last = now;
    }
}

#[test]
fn the_drift_stays_small_and_does_move() {
    let s = drifting();
    let still = steady_holds();
    let mut most: f64 = 0.0;
    let mut least: f64 = 0.0;
    for step in 0..100_000 {
        let with = s.at(step, SEED);
        let without = still.at(step, SEED);
        // The drift only turns the wind: holds, swings and speeds are as without it.
        assert_eq!(with.swinging, without.swinging);
        assert_eq!(with.speed, without.speed);
        let off = with.angle - without.angle;
        assert!(off.abs() <= 0.1 + 1e-12, "step {step}: {off}");
        most = most.max(off);
        least = least.min(off);
        // And slowly: 240 steps from one drift point to the next.
        if step > 0 {
            let before = s.at(step - 1, SEED).angle - still.at(step - 1, SEED).angle;
            assert!((off - before).abs() <= 1.5 * 0.2 / 240.0 + 1e-12);
        }
    }
    // It wanders both ways, most of the way to its limit.
    assert!(most > 0.05 && least < -0.05, "{least} to {most}");
}

#[test]
fn directions_and_speeds_vary_from_hold_to_hold() {
    let s = steady_holds();
    let runs = runs(&s, 100_000);
    let holds: Vec<Wind> = runs
        .iter()
        .filter(|run| !run.0)
        .map(|run| s.at(run.1, SEED))
        .collect();
    let angles: Vec<f64> = holds.iter().map(|w| w.angle).collect();
    let speeds: Vec<f64> = holds.iter().map(|w| w.speed).collect();
    let span = |values: &[f64]| {
        let low = values.iter().copied().fold(f64::INFINITY, f64::min);
        let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (low, high)
    };
    // Over a hundred holds, both sides of the prevailing direction and both ends of the speed
    // range are visited.
    let (low, high) = span(&angles);
    assert!(low < -0.5 && high > 0.5, "angles {low} to {high}");
    let (low, high) = span(&speeds);
    assert!(low < 100.0 && high > 250.0, "speeds {low} to {high}");
}

#[test]
fn settings_with_nothing_to_vary_give_a_constant_wind() {
    let s = WindSettings {
        prevailing: PI / 2.0,
        spread: 0.0,
        min_speed: 80.0,
        max_speed: 80.0,
        drift: 0.0,
        ..steady_holds()
    };
    let first = s.at(0, SEED);
    assert_eq!(first.speed, 80.0);
    assert_eq!(first.angle, PI / 2.0);
    assert!((first.velocity - Vec2::new(0.0, 80.0)).length() <= 1e-9);
    for step in (0..50_000).step_by(7) {
        let w = s.at(step, SEED);
        assert_eq!(
            (w.velocity, w.speed, w.angle),
            (first.velocity, 80.0, PI / 2.0)
        );
    }
}

#[test]
fn still_air_is_a_wind_of_no_speed_that_still_has_a_direction() {
    let s = WindSettings {
        min_speed: 0.0,
        max_speed: 0.0,
        ..steady_holds()
    };
    for step in (0..5_000).step_by(11) {
        let w = s.at(step, SEED);
        assert_eq!(w.speed, 0.0);
        assert_eq!(w.velocity, Vec2::ZERO);
        assert!((w.direction.length() - 1.0).abs() <= 1e-12);
    }
}

#[test]
fn a_swing_of_no_steps_changes_the_wind_at_once() {
    let s = WindSettings {
        swing: 0,
        ..steady_holds()
    };
    let mut changes = 0;
    let mut last = s.at(0, SEED);
    for step in 1..50_000 {
        let now = s.at(step, SEED);
        assert!(!now.swinging);
        if now != last {
            changes += 1;
        }
        last = now;
    }
    // Holds average 600 steps.
    assert!((50..=120).contains(&changes), "{changes} changes");
}

#[test]
fn settings_that_leave_no_time_at_all_still_give_a_wind() {
    let s = WindSettings {
        min_hold: 0,
        max_hold: 0,
        swing: 0,
        drift_period: 0,
        drift: 0.1,
        ..steady_holds()
    };
    for step in 0..100 {
        let w = s.at(step, SEED);
        assert!(w.velocity.x.is_finite() && w.velocity.y.is_finite());
        assert!(w.angle.abs() <= PI / 3.0 + 1e-12);
    }
}
