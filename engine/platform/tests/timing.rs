//! Fixed-step timing on integer nanoseconds. The first ten tests port the behavior of Meat
//! Grinder's tests/loop.test.js (master, fefc334), with frame times in nanoseconds.

use engine_platform::timing::{FixedStep, FpsCounter, Frame};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MS: u64 = 1_000_000;
/// One 60 Hz step, rounded up to whole nanoseconds, as a host clock would report it.
const STEP_NS: u64 = 16_666_667;

fn timer() -> FixedStep {
    FixedStep::new(60, 250 * MS, 1_000)
}

fn total_steps(timer: &mut FixedStep, frames: &[u64]) -> u32 {
    frames.iter().map(|&ns| timer.advance(ns).steps).sum()
}

#[test]
fn runs_one_step_per_elapsed_step_each_with_the_fixed_dt() {
    let mut t = timer();
    assert_eq!(t.advance(50 * MS).steps, 3);
    assert_eq!(t.dt(), 1.0 / 60.0);
}

#[test]
fn runs_no_step_when_the_frame_is_shorter_than_one_step() {
    assert_eq!(timer().advance(8 * MS).steps, 0);
}

#[test]
fn carries_leftover_time_into_the_next_frame() {
    let mut t = timer();
    assert_eq!(t.advance(25 * MS).steps, 1);
    assert_eq!(t.advance(8_333_334).steps, 1);
}

#[test]
fn never_drops_or_gains_a_step_over_many_jittery_frames() {
    // Meat Grinder's case: 16 + 17.3 + 16.7 ms is exactly 3 steps, so 1000 rounds must give
    // exactly 3000. Its f64 version needed a 1e-9 fudge; integer time needs none.
    let jitter = [16 * MS, 17_300_000, 16_700_000];
    let frames: Vec<u64> = (0..3000).map(|i| jitter[i % 3]).collect();
    assert_eq!(total_steps(&mut timer(), &frames), 3000);
}

#[test]
fn an_hour_of_exact_frames_gives_exactly_one_step_each() {
    // 1/60 s is not a whole number of nanoseconds, so a host alternates 16_666_667 and
    // 16_666_666 ns frames; three of them total exactly 50 ms.
    let pattern = [16_666_667, 16_666_667, 16_666_666];
    let frames: Vec<u64> = (0..216_000).map(|i| pattern[i % 3]).collect();
    assert_eq!(total_steps(&mut timer(), &frames), 216_000);
}

#[test]
fn advance_returns_the_number_of_steps() {
    assert_eq!(timer().advance(2 * STEP_NS).steps, 2);
}

#[test]
fn clamps_a_long_stall_to_the_max_frame_time() {
    let mut t = timer();
    // A 10 s stall may only catch up 0.25 s = 15 steps, with nothing left over afterwards.
    assert_eq!(t.advance(10_000 * MS).steps, 15);
    assert_eq!(t.advance(0).steps, 0);
}

#[test]
fn a_zero_frame_runs_nothing() {
    let mut t = timer();
    assert_eq!(
        t.advance(0),
        Frame {
            steps: 0,
            alpha: 0.0
        }
    );
    assert_eq!(t.advance(STEP_NS).steps, 1);
}

#[test]
fn caps_steps_per_frame_and_keeps_the_fraction_of_a_step() {
    let mut t = FixedStep::new(60, 1_000 * MS, 4);
    // 258.3 ms is 15.5 steps; only 4 run. The remaining whole steps are dropped, but the
    // half-step fraction stays, so drawing still interpolates correctly.
    let frame = t.advance(250 * MS + 8_333_333);
    assert_eq!(frame.steps, 4);
    let next = t.advance(0);
    assert_eq!(next.steps, 0);
    assert!(next.alpha > 0.0 && next.alpha < 1.0, "alpha {}", next.alpha);
}

#[test]
fn alpha_is_the_fraction_of_a_step_left_over() {
    let mut t = timer();
    assert_eq!(t.advance(25 * MS).alpha, 0.5);
    assert_eq!(t.advance(0).alpha, 0.5);
    assert_eq!(t.advance(25 * MS).alpha, 0.0, "two halves make a step");
    let frame = t.advance(4_166_667);
    assert!((frame.alpha - 0.25).abs() < 1e-7, "alpha {}", frame.alpha);
}

#[test]
fn alpha_is_always_below_one() {
    let mut t = timer();
    for ns in [1, STEP_NS - 1, STEP_NS, STEP_NS + 1, 3, 250 * MS] {
        let frame = t.advance(ns);
        assert!(
            (0.0..1.0).contains(&frame.alpha),
            "{ns} ns: {}",
            frame.alpha
        );
    }
}

#[test]
fn other_rates_work_exactly() {
    let mut t = FixedStep::new(120, 250 * MS, 1_000);
    assert_eq!(t.dt(), 1.0 / 120.0);
    assert_eq!(t.advance(25 * MS).steps, 3);
    let mut t = FixedStep::new(30, 250 * MS, 1_000);
    assert_eq!(t.advance(100 * MS).steps, 3);
}

#[test]
fn huge_elapsed_times_do_not_overflow() {
    let mut t = timer();
    assert_eq!(t.advance(u64::MAX).steps, 15);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "rate")]
fn a_zero_rate_is_rejected() {
    FixedStep::new(0, 250 * MS, 10);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "max_steps")]
fn a_zero_step_cap_is_rejected() {
    FixedStep::new(60, 250 * MS, 0);
}

#[test]
fn fps_reads_0_until_the_first_sample_completes() {
    let mut fps = FpsCounter::new(500 * MS);
    for _ in 0..10 {
        fps.tick(STEP_NS);
    }
    assert_eq!(fps.value(), 0);
}

#[test]
fn fps_reports_60_for_half_a_second_of_60_hz_frames() {
    let mut fps = FpsCounter::new(500 * MS);
    for _ in 0..30 {
        fps.tick(STEP_NS);
    }
    assert_eq!(fps.value(), 60);
}

#[test]
fn fps_reports_30_for_half_a_second_of_30_hz_frames() {
    let mut fps = FpsCounter::new(500 * MS);
    for _ in 0..15 {
        fps.tick(33_333_334);
    }
    assert_eq!(fps.value(), 30);
}

#[test]
fn fps_starts_a_new_sample_after_each_report() {
    let mut fps = FpsCounter::new(500 * MS);
    for _ in 0..30 {
        fps.tick(STEP_NS);
    }
    for _ in 0..15 {
        fps.tick(33_333_334);
    }
    assert_eq!(fps.value(), 30);
}
