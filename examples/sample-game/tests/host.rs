//! The sample game in the window host's runner, with a fake clock.

use engine_core::state_hash::state_hash;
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
    assert_eq!(r.game().sim().top_scene(), Some(Sc::Paused));
    assert_eq!(
        r.game().log().last().map(String::as_str),
        Some("paused: focus lost")
    );
    r.set_focused(true);
    clock.advance(STEP_NS);
    r.frame();
    assert_eq!(
        r.game().sim().top_scene(),
        Some(Sc::Paused),
        "still paused until the player unpauses"
    );
}

/// Draws the held game's scene `alpha` of the way between steps, at the game's own size.
fn held_frame(game: &SampleGame, alpha: f64) -> engine_render::scene::Frame {
    game.sim().render().scene.frame(alpha, sample_game::VIEW)
}

#[test]
fn a_scripted_game_held_mid_motion_draws_the_same_frame_at_every_alpha() {
    // Step 30 is mid-jump, with the player and the camera moving (the web stills' checkpoint):
    // held there, the page draws whenever its clock says, so every alpha must give the stop's
    // own frame, as the native stills draw it (alpha 1).
    let (mut r, clock) = {
        let clock = FakeClock::new(0);
        let mut runner = Runner::new(SampleGame::scripted(30), clock.clone(), 1280, 720);
        runner.frame();
        (runner, clock)
    };
    for _ in 0..40 {
        clock.advance(STEP_NS);
        r.frame();
    }
    assert_eq!(r.game().steps(), 30, "held at the stop");
    let at_stop = held_frame(r.game(), 1.0);
    for alpha in [0.0, 0.25, 0.5, 0.99] {
        assert_eq!(held_frame(r.game(), alpha), at_stop, "alpha {alpha}");
    }
}

#[test]
fn scripted_games_count_their_own_steps() {
    // The script is indexed by the game's own count, not the process-wide one the page reads,
    // so another game running beside it (as tests do) can't skip or repeat its frames.
    let clock = FakeClock::new(0);
    let mut held = Runner::new(SampleGame::scripted(5), clock.clone(), 1280, 720);
    let mut other = Runner::new(SampleGame::quiet(), clock.clone(), 1280, 720);
    held.frame();
    other.frame();
    for _ in 0..10 {
        clock.advance(STEP_NS);
        other.frame();
        held.frame();
    }
    assert_eq!(held.game().steps(), 5);
    // The same script played with nothing beside it reaches the same state.
    let mut sim = sample_game::Sim::new();
    for frame in &sample_game::Sim::scripted_frames()[..5] {
        sim.step(frame);
    }
    assert_eq!(state_hash(held.game().sim()), state_hash(&sim));
}
