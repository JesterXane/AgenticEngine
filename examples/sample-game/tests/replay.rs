//! Phase 2's gate: a scripted playthrough (run right, jump on a beat, pause and resume) through
//! the action map and the test kit's replay harness. It collects sparks, takes a hit with its
//! hit-stop, and wins. Checkpoints were recorded natively on Oct 30, 2026; the WebAssembly
//! build must reach the same ones.

use engine_platform::input::{InputEvent, InputFrame, Key};
use engine_testkit::input::run_script;
use engine_testkit::replay::{assert_golden, replay};
use sample_game::{Action, Sc, Sim};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const STEPS: u32 = 480;

/// The bot's key events for each step.
fn script() -> Vec<Vec<InputEvent>> {
    let down = |key| InputEvent::KeyDown { key, repeat: false };
    let up = |key| InputEvent::KeyUp { key };
    (0..STEPS)
        .map(|step| {
            let mut events = Vec::new();
            if step == 10 {
                events.push(down(Key::ArrowRight));
            }
            if step % 45 == 20 {
                events.push(down(Key::Space));
            }
            if step % 45 == 30 {
                events.push(up(Key::Space));
            }
            if step == 100 || step == 130 {
                events.push(down(Key::Escape));
            }
            if step == 101 || step == 131 {
                events.push(up(Key::Escape));
            }
            events
        })
        .collect()
}

fn frames() -> Vec<InputFrame<Action>> {
    let script = script();
    let steps: Vec<&[InputEvent]> = script.iter().map(Vec::as_slice).collect();
    run_script(&mut Sim::bindings(), &steps)
}

#[test]
fn the_scripted_playthrough_wins_and_matches_its_golden_checkpoints() {
    let mut sim = Sim::new();
    let checkpoints = replay(&mut sim, &frames(), 60, |sim, frame| sim.step(frame));
    assert_eq!(sim.state.score, 2, "collected sparks");
    assert_eq!(sim.state.lives, 2, "took one hit");
    assert_eq!(sim.state.scenes.top(), Some(&Sc::Win));
    assert_golden(
        &checkpoints,
        &[
            (0, 0x5654408fdf89d190),
            (60, 0xbb1043b50ff6de4a),
            (120, 0xe8cc9a585f2cb5a8),
            (180, 0x4ff1a00d0f1538ec),
            (240, 0x5069f3bc15ccfe8a),
            (300, 0x5a298db1dd441ba2),
            (360, 0x4aa57a2068a103c7),
            (420, 0x2aab9324f2004f21),
            (480, 0x2aab9324f2004f21),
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
