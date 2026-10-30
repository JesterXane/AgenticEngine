//! The pacer: reads the clock each frame and pauses on focus loss without catching up.

use engine_platform::timing::{FixedStep, Frame, Pacer};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MS: u64 = 1_000_000;
const STEP_NS: u64 = 16_666_667;

fn pacer() -> Pacer {
    Pacer::new(FixedStep::new(60, 250 * MS, 8))
}

#[test]
fn the_first_frame_runs_no_steps() {
    let mut p = pacer();
    assert_eq!(
        p.frame(5_000 * MS),
        Frame {
            steps: 0,
            alpha: 0.0
        }
    );
}

#[test]
fn frames_step_by_the_time_since_the_last_frame() {
    let mut p = pacer();
    p.frame(1_000 * MS);
    assert_eq!(p.frame(1_000 * MS + STEP_NS).steps, 1);
    assert_eq!(p.frame(1_000 * MS + 3 * STEP_NS).steps, 2);
    assert_eq!(p.dt(), 1.0 / 60.0);
}

#[test]
fn a_clock_going_backward_counts_as_no_time() {
    let mut p = pacer();
    p.frame(1_000 * MS);
    assert_eq!(p.frame(900 * MS).steps, 0);
    assert_eq!(
        p.frame(900 * MS + STEP_NS).steps,
        1,
        "measured from the new time"
    );
}

#[test]
fn paused_frames_run_no_steps_and_keep_the_draw_fraction() {
    let mut p = pacer();
    p.frame(0);
    let before = p.frame(STEP_NS + STEP_NS / 2);
    assert!(p.is_running());
    p.pause();
    assert!(!p.is_running());
    let paused = p.frame(10 * STEP_NS);
    assert_eq!(paused.steps, 0);
    assert_eq!(paused.alpha, before.alpha);
}

#[test]
fn resuming_does_not_catch_up_the_paused_time() {
    let mut p = pacer();
    p.frame(0);
    p.pause();
    p.frame(100 * MS);
    p.resume();
    // Long after: the time while paused, and until the first frame after resuming, is dropped.
    assert_eq!(p.frame(5_000 * MS).steps, 0);
    assert_eq!(p.frame(5_000 * MS + STEP_NS).steps, 1);
}

#[test]
fn pausing_or_resuming_twice_changes_nothing() {
    let mut p = pacer();
    p.frame(0);
    p.resume();
    assert_eq!(
        p.frame(STEP_NS).steps,
        1,
        "resume while running keeps the time"
    );
    p.pause();
    p.pause();
    p.resume();
    p.frame(2 * STEP_NS);
    assert_eq!(p.frame(3 * STEP_NS).steps, 1);
}
