//! The demo game's log, driven through a runner with a fake clock.

use engine_host::Runner;
use engine_platform::input::{InputEvent, Key, MouseButton, PadButton, PointerKind};
use engine_testkit::clock::FakeClock;
use host_demo::Demo;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const STEP_NS: u64 = 16_666_667;

fn demo() -> (Runner<Demo, FakeClock>, FakeClock) {
    let clock = FakeClock::new(0);
    let mut runner = Runner::new(Demo::quiet(), clock.clone(), 1280, 720);
    runner.frame();
    (runner, clock)
}

fn step(runner: &mut Runner<Demo, FakeClock>, clock: &FakeClock, events: &[InputEvent]) {
    for &event in events {
        runner.handle(event);
    }
    clock.advance(STEP_NS);
    runner.frame();
}

#[test]
fn it_logs_its_size_then_presses_and_releases() {
    let (mut r, clock) = demo();
    step(
        &mut r,
        &clock,
        &[InputEvent::KeyDown {
            key: Key::Space,
            repeat: false,
        }],
    );
    step(&mut r, &clock, &[InputEvent::KeyUp { key: Key::Space }]);
    step(
        &mut r,
        &clock,
        &[InputEvent::PadButtonDown {
            pad: 0,
            button: PadButton::South,
        }],
    );
    assert_eq!(
        r.game().log(),
        [
            "view 960x540 drawn at 1280x720",
            "Jump pressed",
            "Jump released",
            "Jump pressed",
        ]
    );
}

#[test]
fn it_logs_the_stick_when_it_moves() {
    let (mut r, clock) = demo();
    step(
        &mut r,
        &clock,
        &[InputEvent::KeyDown {
            key: Key::KeyD,
            repeat: false,
        }],
    );
    step(&mut r, &clock, &[]);
    assert_eq!(r.game().log()[1..], ["Move (1.00, 0.00)"]);
}

#[test]
fn it_logs_clicks_in_logical_coordinates_and_focus() {
    let (mut r, clock) = demo();
    step(
        &mut r,
        &clock,
        &[InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x: 480.0,
            y: 270.0,
        }],
    );
    r.set_focused(false);
    assert_eq!(
        r.game().log()[1..],
        ["pointer 0 at (480, 270)", "focus lost"]
    );
}

#[test]
fn escape_quits() {
    let (mut r, clock) = demo();
    assert!(!r.wants_quit());
    step(
        &mut r,
        &clock,
        &[InputEvent::KeyDown {
            key: Key::Escape,
            repeat: false,
        }],
    );
    assert!(r.wants_quit());
}
