//! The scaled clock: real and scaled time, a base time scale, and queued hit-stops split
//! exactly at their edges (Meat Grinder's dual clock, `death.js` `updateDeath`).

use engine_core::scaled_clock::ScaledClock;
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn it_runs_at_its_base_scale() {
    let mut clock = ScaledClock::new();
    assert_eq!(clock.advance(0.5), 0.5);
    clock.set_scale(0.5);
    assert_eq!(clock.scale(), 0.5);
    assert_eq!(clock.advance(1.0), 0.5);
    clock.set_scale(0.0);
    assert_eq!(clock.advance(1.0), 0.0, "scale 0 pauses scaled time");
    assert_eq!(clock.real(), 2.5);
    assert_eq!(clock.scaled(), 1.0);
}

#[test]
fn a_hit_stop_slows_time_and_a_step_crossing_its_end_is_split() {
    let mut clock = ScaledClock::new();
    clock.hit_stop(0.25, 0.5);
    assert!(clock.in_hit_stop());
    assert_eq!(clock.advance(0.125), 0.0625);
    // 0.125 s left of the stop at half speed, then 0.375 s at full speed.
    assert_eq!(clock.advance(0.5), 0.0625 + 0.375);
    assert!(!clock.in_hit_stop());
    assert_eq!(clock.advance(0.25), 0.25);
}

#[test]
fn queued_hit_stops_run_back_to_back() {
    let mut clock = ScaledClock::new();
    clock.hit_stop(0.25, 0.5);
    clock.hit_stop(0.25, 0.0);
    assert_eq!(clock.advance(1.0), 0.125 + 0.0 + 0.5);
}

#[test]
fn a_hit_stop_replaces_the_base_scale_while_it_lasts() {
    let mut clock = ScaledClock::new();
    clock.set_scale(0.5);
    clock.hit_stop(0.25, 0.25);
    assert_eq!(clock.advance(0.5), 0.25 * 0.25 + 0.25 * 0.5);
}

#[test]
fn small_steps_and_one_big_step_agree() {
    let mut big = ScaledClock::new();
    big.hit_stop(0.375, 0.25);
    let mut small = big.clone();
    let total = big.advance(1.0);
    let mut sum = 0.0;
    for _ in 0..16 {
        sum += small.advance(0.0625);
    }
    assert_eq!(total, sum);
    assert_eq!(state_hash(&big), state_hash(&small));
}

#[test]
fn it_says_how_much_real_time_until_a_scaled_time() {
    let mut clock = ScaledClock::new();
    clock.hit_stop(0.25, 0.5);
    assert_eq!(clock.real_until(0.0), Some(0.0));
    assert_eq!(clock.real_until(0.0625), Some(0.125));
    assert_eq!(clock.real_until(0.5), Some(0.25 + 0.375));
    clock.advance(0.125);
    assert_eq!(clock.real_until(0.0625), Some(0.0), "already reached");
    assert_eq!(clock.real_until(0.125), Some(0.125));
    clock.set_scale(0.0);
    assert_eq!(clock.real_until(10.0), None, "paused after the stop: never");
}

#[test]
fn real_until_matches_meat_grinders_real_after() {
    // death.js realAfter, with config.js's hitStopTime 0.3 and slowMo 0.15.
    let (hit_stop_time, slow_mo) = (0.3, 0.15);
    let real_after = |anim: f64| {
        let slow_part = hit_stop_time * slow_mo;
        if anim <= slow_part {
            anim / slow_mo
        } else {
            anim + hit_stop_time - slow_part
        }
    };
    let mut clock = ScaledClock::new();
    clock.hit_stop(hit_stop_time, slow_mo);
    for anim in [0.0, 0.01, 0.045, 0.05, 0.4, 2.0] {
        let ours = clock.real_until(anim).unwrap();
        assert!((ours - real_after(anim)).abs() < 1e-12, "{anim}: {ours}");
    }
}

#[test]
fn the_state_hash_covers_times_scale_and_stops() {
    let a = ScaledClock::new();
    let mut b = ScaledClock::new();
    b.hit_stop(0.1, 0.5);
    let mut c = ScaledClock::new();
    c.set_scale(0.5);
    assert_ne!(state_hash(&a), state_hash(&b));
    assert_ne!(state_hash(&a), state_hash(&c));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn bad_inputs_are_rejected() {
    assert!(std::panic::catch_unwind(|| ScaledClock::new().set_scale(-1.0)).is_err());
    assert!(std::panic::catch_unwind(|| ScaledClock::new().hit_stop(-0.1, 0.5)).is_err());
    assert!(std::panic::catch_unwind(|| ScaledClock::new().hit_stop(0.1, -0.5)).is_err());
    assert!(std::panic::catch_unwind(|| ScaledClock::new().advance(-0.1)).is_err());
    assert!(std::panic::catch_unwind(|| ScaledClock::new().set_scale(f64::NAN)).is_err());
}
