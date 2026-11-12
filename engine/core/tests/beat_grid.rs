//! The beat grid in simulation time (3d step 3; `DECISIONS.md`, "3d's remaining parts, the
//! design questions", Q4; checklist trait 30: "an audio-driven event reaches the simulation
//! deterministically").

use engine_core::beat_grid::{Beat, BeatGrid};
use engine_core::events::Outbox;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

#[test]
fn a_grid_needs_a_real_tempo_bar_and_start() {
    assert!(BeatGrid::new(120.0, 4, 0.0).is_some());
    assert!(BeatGrid::new(0.0, 4, 0.0).is_none());
    assert!(BeatGrid::new(f64::NAN, 4, 0.0).is_none());
    assert!(BeatGrid::new(120.0, 0, 0.0).is_none());
    assert!(BeatGrid::new(120.0, 4, f64::INFINITY).is_none());
}

#[test]
fn beats_count_bars_and_downbeats() {
    let grid = BeatGrid::new(120.0, 3, 1.0).unwrap();
    assert_eq!(grid.period(), 0.5);
    assert_eq!(
        grid.beat(7),
        Beat {
            index: 7,
            bar: 2,
            in_bar: 1,
            at: 4.5
        }
    );
}

#[test]
fn every_beat_falls_in_exactly_one_step() {
    // 128 bpm against 60 Hz: a beat every 28.125 steps, never on a step's edge pattern.
    let grid = BeatGrid::new(128.0, 4, 0.1).unwrap();
    let mut seen = Vec::new();
    for step in 0..60 * 120 {
        for beat in grid.in_step(step, DT) {
            assert!(beat.at >= step as f64 * DT && beat.at < (step + 1) as f64 * DT);
            seen.push(beat.index);
        }
    }
    let want: Vec<u64> = (0..seen.len() as u64).collect();
    assert_eq!(seen, want, "no beat missed or counted twice");
    // 120 seconds at 128 bpm from 0.1 s: beats at 0.1 + n·0.46875 below 120.
    assert_eq!(seen.len(), 256);
}

#[test]
fn a_beat_on_a_steps_edge_belongs_to_the_step_it_starts() {
    let grid = BeatGrid::new(120.0, 4, 0.0).unwrap();
    // Beat 1 at 0.5 s is step 30's first instant at 60 Hz (30 / 60 = 0.5 exactly).
    let in_29: Vec<u64> = grid.in_step(29, DT).map(|b| b.index).collect();
    let in_30: Vec<u64> = grid.in_step(30, DT).map(|b| b.index).collect();
    assert!(in_29.is_empty());
    assert_eq!(in_30, vec![1]);
}

#[test]
fn nearest_judges_an_input_against_the_music() {
    let grid = BeatGrid::new(120.0, 4, 0.0).unwrap();
    let (beat, off) = grid.nearest(1.05);
    assert_eq!(beat.index, 2);
    assert!((off - 0.05).abs() < 1e-12, "late by 50 ms");
    let (beat, off) = grid.nearest(1.4);
    assert_eq!(beat.index, 3);
    assert!((off + 0.1).abs() < 1e-12, "early by 100 ms");
    let (beat, _) = grid.nearest(1.25);
    assert_eq!(beat.index, 2, "a tie goes to the earlier beat");
    let (beat, off) = grid.nearest(-1.0);
    assert_eq!(
        (beat.index, off),
        (0, -1.0),
        "before the music: the first beat"
    );
}

/// A toy simulation: on every downbeat a lantern flashes, recorded as an outbox event with
/// the step it happened on.
fn run(grid: BeatGrid, steps: u64) -> Vec<(u64, u64)> {
    let mut outbox: Outbox<(u64, u64)> = Outbox::new(64);
    for step in 0..steps {
        for beat in grid.in_step(step, DT) {
            if beat.in_bar == 0 {
                outbox.send((step, beat.bar));
            }
        }
    }
    outbox.drain()
}

#[test]
fn gameplay_on_the_beat_is_the_same_on_every_run() {
    // The music started at 1.61 s (off a step's edge, so the test doesn't lean on rounding).
    let grid = BeatGrid::new(96.0, 4, 1.61).unwrap();
    let first = run(grid, 60 * 30);
    let second = run(grid, 60 * 30);
    assert_eq!(first, second);
    // Downbeats every 2.5 s from 1.61 s: steps 96, 246, 396, ...
    assert_eq!(&first[..3], &[(96, 0), (246, 1), (396, 2)]);
    assert_eq!(first.len(), 12);
}
