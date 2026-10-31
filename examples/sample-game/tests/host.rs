//! The sample game in the window host's runner, with a fake clock.

use engine_host::Runner;
use engine_platform::input::{InputEvent, Key};
use engine_testkit::clock::FakeClock;
use sample_game::Sc;
use sample_game::host::SampleGame;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const STEP_NS: u64 = 16_666_667;

fn runner() -> (Runner<SampleGame, FakeClock>, FakeClock) {
    let clock = FakeClock::new(0);
    let mut runner = Runner::new(SampleGame::quiet(), clock.clone(), 1280, 720);
    runner.frame();
    (runner, clock)
}

#[test]
fn it_logs_scene_changes_and_sounds() {
    let (mut r, clock) = runner();
    r.handle(InputEvent::KeyDown {
        key: Key::Space,
        repeat: false,
    });
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(r.game().log(), ["sound Jump", "scene Some(Play)"]);
}

#[test]
fn losing_focus_during_play_pauses_the_game() {
    let (mut r, clock) = runner();
    clock.advance(STEP_NS);
    r.frame();
    r.set_focused(false);
    assert_eq!(r.game().sim().state.scenes.top(), Some(&Sc::Paused));
    assert_eq!(
        r.game().log().last().map(String::as_str),
        Some("paused: focus lost")
    );
    r.set_focused(true);
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(
        r.game().sim().state.scenes.top(),
        Some(&Sc::Paused),
        "still paused until the player unpauses"
    );
}
