//! Living Minds showcase: the scripted game the web stills are taken from. With a stage to stop
//! at, the game plays the showcase's script to that stage by itself, many steps a frame, and
//! holds there, so a page shows the same moment the native stills do.

use engine_host::Game;
use engine_platform::input::ActionMap;
use minds_village::host::{SEED, VillageGame};
use minds_village::script::{SECOND_PASS, STAGES, pass_start, play_to};
use minds_village::show::{Action, Showcase};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Steps the game with no input until it has stopped moving on, and says how many host steps
/// that took.
fn run_until_held(game: &mut VillageGame) -> u32 {
    let nothing = ActionMap::<Action>::new().take_step();
    let mut host_steps = 0;
    while !game.held() {
        game.step(&nothing);
        host_steps += 1;
        assert!(host_steps < 10_000, "the script never finished");
    }
    host_steps
}

/// The scripted game reaches exactly what playing the script reaches, stage by stage.
#[test]
fn a_scripted_game_plays_the_script_to_its_stage_and_holds() {
    for stage in [1, 4, 6] {
        let mut game = VillageGame::scripted(SEED, stage);
        let host_steps = run_until_held(&mut game);
        let mut played = Showcase::new(SEED);
        for index in 0..stage {
            play_to(&mut played, index);
        }
        assert_eq!(game.showcase().village().steps(), played.village().steps());
        assert_eq!(game.showcase().status(), played.status(), "stage {stage}");
        assert_eq!(game.showcase().opened(), played.opened(), "stage {stage}");
        assert_eq!(game.steps_run(), played.village().steps());
        // Many script steps a host step, so a page needn't wait in real time.
        assert!(
            u64::from(host_steps) * 50 < played.village().steps(),
            "{host_steps} host steps for {} script steps",
            played.village().steps()
        );
        // Held: more steps change nothing.
        let nothing = ActionMap::<Action>::new().take_step();
        for _ in 0..5 {
            game.step(&nothing);
        }
        assert_eq!(game.showcase().village().steps(), played.village().steps());
    }
}

/// A stage of the second pass is reached from that pass's own beginning: the game does not
/// play the wolf's three hours first.
#[test]
fn a_stage_of_the_second_pass_is_played_from_its_own_beginning() {
    assert_eq!((pass_start(0), pass_start(9)), (0, 0));
    assert_eq!((pass_start(10), pass_start(16)), (SECOND_PASS, SECOND_PASS));
    for stage in [11, 13] {
        let mut game = VillageGame::scripted(SEED, stage);
        run_until_held(&mut game);
        let mut played = Showcase::new(SEED);
        for index in SECOND_PASS..stage {
            play_to(&mut played, index);
        }
        assert_eq!(game.steps_run(), played.village().steps(), "stage {stage}");
        assert_eq!(game.showcase().status(), played.status(), "stage {stage}");
        assert_eq!(game.showcase().opened(), played.opened(), "stage {stage}");
    }
    // The eleventh still is 400 steps into the village, not 400 past the tenth.
    let mut game = VillageGame::scripted(SEED, 11);
    run_until_held(&mut game);
    assert_eq!(game.steps_run(), 400);
}

/// A stage past the script's end is its last stage, and a game with no stage isn't held.
#[test]
fn a_game_with_no_stage_runs_freely() {
    let mut game = VillageGame::new(SEED);
    assert!(!game.held());
    let nothing = ActionMap::<Action>::new().take_step();
    game.step(&nothing);
    assert_eq!(game.showcase().village().steps(), 1);
    assert_eq!(game.steps_run(), 1);
    assert_eq!(VillageGame::scripted(SEED, 99).stage(), Some(STAGES.len()));
}

/// A held game draws every figure where the village has it, whatever point between two steps
/// a frame is drawn at. The reviewer's second pass found the web stills' walkers behind the
/// native ones, by up to seventy pixels in the fast-forward stills: a page drew figures part of
/// the way through its last step.
#[test]
fn a_held_game_draws_figures_where_they_are() {
    use engine_render::backend::RenderBackend;
    use engine_testkit::render::{RecordingBackend, describe};
    let mut game = VillageGame::scripted(SEED, 8);
    run_until_held(&mut game);
    let drawn = |alpha: f64| {
        let mut backend = RecordingBackend::default();
        backend.submit(&game.showcase().scene().frame(alpha, (1920.0, 1080.0)));
        describe(&backend.frames.pop().unwrap())
    };
    let (start, middle, end) = (drawn(0.0), drawn(0.4), drawn(1.0));
    assert_eq!(start, end);
    assert_eq!(middle, end);
}
