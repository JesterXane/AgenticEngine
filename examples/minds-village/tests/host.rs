//! Living Minds showcase: the scripted game the web stills are taken from. With a stage to stop
//! at, the game plays the showcase's script to that stage by itself, many steps a frame, and
//! holds there, so a page shows the same moment the native stills do.

use engine_host::Game;
use engine_platform::input::ActionMap;
use minds_village::host::{SEED, VillageGame};
use minds_village::script::{STAGES, play_to};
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
