//! Phase 2's gate: a scripted playthrough (run right, jump on a beat, pause and resume) through
//! the action map and the test kit's replay harness. It collects sparks, takes a hit with its
//! hit-stop, and wins. Checkpoints were recorded natively on Oct 30, 2026; the WebAssembly
//! build must reach the same ones.

mod common;

use common::frames;
use engine_testkit::replay::{assert_golden, replay};
use sample_game::{Sc, Sim};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_scripted_playthrough_wins_and_matches_its_golden_checkpoints() {
    let mut sim = Sim::new();
    let checkpoints = replay(&mut sim, &frames(), 60, |sim, frame| sim.step(frame));
    assert_eq!(sim.score(), 2, "collected sparks");
    assert_eq!(sim.lives(), 2, "took one hit");
    assert_eq!(sim.top_scene(), Some(Sc::Win));
    assert_golden(
        &checkpoints,
        &[
            (0, 0x09f50cb3b166bcac),
            (60, 0xf2e252ab1b3c099b),
            (120, 0x317728efee02db69),
            (180, 0x2a55edac44ae8471),
            (240, 0x382ed6155800860a),
            (300, 0x248d2cae07e52f47),
            (360, 0x84f6cb465c93cf93),
            (420, 0x0b9e80f3c04d5d9f),
            (480, 0x0b9e80f3c04d5d9f),
        ],
    );
}

#[test]
fn replaying_the_same_frames_reaches_the_same_state() {
    let frames = frames();
    let run = || {
        let mut sim = Sim::new();
        replay(&mut sim, &frames, 60, |sim, frame| sim.step(frame))
    };
    assert_eq!(run(), run());
}
