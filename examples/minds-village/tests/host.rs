//! Living Minds showcase: the scripted game the web stills are taken from. With a stage to stop
//! at, the game plays the map's script to that stage by itself, many steps a frame, and holds
//! there, so a page shows the same moment the native stills do. (The plan's script was retired
//! on Nov 18, `DECISIONS.md`, "routines build 2"; its two tests went with it, and the held
//! game's tests moved to the map's script.)

use engine_host::Game;
use engine_platform::input::ActionMap;
use minds_village::host::{SEED, VillageGame};
use minds_village::map_script::MAP_STAGES;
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

/// A stage past the script's end is its last stage, and a game with no stage isn't held.
#[test]
fn a_game_with_no_stage_runs_freely() {
    let mut game = VillageGame::new(SEED);
    assert!(!game.held());
    let nothing = ActionMap::<Action>::new().take_step();
    game.step(&nothing);
    assert_eq!(game.showcase().village().steps(), 1);
    assert_eq!(game.steps_run(), 1);
    assert_eq!(
        VillageGame::scripted_on_map(SEED, 99).stage(),
        Some(MAP_STAGES.len())
    );
}

/// A held game draws every figure where the village has it, whatever point between two steps
/// a frame is drawn at. The reviewer's second pass found the web stills' walkers behind the
/// native ones, by up to seventy pixels in the fast-forward stills: a page drew figures part of
/// the way through its last step.
#[test]
fn a_held_game_draws_figures_where_they_are() {
    use engine_render::backend::RenderBackend;
    use engine_testkit::render::{RecordingBackend, describe};
    // The first stage, the player walking.
    let mut game = VillageGame::scripted_on_map(SEED, 1);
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

/// A held game draws its buttons in place whatever order its draws and steps came in. A page
/// that plays a short stage can run every step of it before its first draw, or draw once
/// before any step; the third review of build 10's stills found the eleventh web still with no
/// buttons and their labels piled in the corner.
#[test]
fn a_held_game_draws_its_buttons_whenever_it_was_first_drawn() {
    use engine_platform::viewport::{Fit, fit};
    use engine_render::backend::RenderBackend;
    use engine_testkit::render::{RecordingBackend, describe};
    let viewport = fit(
        Fit::Fixed {
            width: 1920.0,
            height: 1080.0,
            max_scale: 2.0,
        },
        1920,
        1080,
    );
    let nothing = ActionMap::<Action>::new().take_step();
    let screen = |game: &VillageGame, alpha: f64| -> Vec<String> {
        let mut backend = RecordingBackend::default();
        backend.submit(&game.showcase().scene().frame(alpha, (1920.0, 1080.0)));
        describe(&backend.frames.pop().unwrap())
            .into_iter()
            .filter(|line| line.starts_with("screen "))
            .collect()
    };
    // The map's first stage is 570 steps: three of the host's.
    // Drawn after every step, as a page with time to spare does.
    let mut steady = VillageGame::scripted_on_map(SEED, 1);
    steady.draw(0.0, &viewport);
    while !steady.held() {
        steady.step(&nothing);
        steady.draw(0.5, &viewport);
    }
    steady.step(&nothing);
    steady.draw(0.5, &viewport);
    let wanted = screen(&steady, 1.0);
    assert!(wanted.len() > 7, "{wanted:#?}");
    assert_eq!(
        screen(&steady, 0.0),
        wanted,
        "a held game's buttons don't move"
    );

    // Every step before the first draw.
    let mut late = VillageGame::scripted_on_map(SEED, 1);
    run_until_held(&mut late);
    late.draw(0.3, &viewport);
    assert_eq!(
        screen(&late, 0.0),
        wanted,
        "first drawn once held, at the start of a step"
    );
    assert_eq!(
        screen(&late, 1.0),
        wanted,
        "first drawn once held, at the end of a step"
    );

    // One draw before any step, then every step, then draws.
    let mut early = VillageGame::scripted_on_map(SEED, 1);
    early.draw(0.0, &viewport);
    run_until_held(&mut early);
    early.draw(0.3, &viewport);
    assert_eq!(
        screen(&early, 0.0),
        wanted,
        "drawn before any step, at the start of a step"
    );
    assert_eq!(
        screen(&early, 1.0),
        wanted,
        "drawn before any step, at the end of a step"
    );
    early.step(&nothing);
    early.draw(0.7, &viewport);
    assert_eq!(screen(&early, 0.0), wanted);
}

// --- the map's script (map build 8, "A new script on the map") ---

/// A game scripted on the map reaches exactly what playing the map's script reaches, its parts
/// and their keys included, and holds there: the web stills are taken that way.
#[test]
fn a_game_scripted_on_the_map_plays_its_script_and_holds() {
    use engine_minds::standing::Standing;
    use minds_village::map_script::{self, MAP_STAGES};
    let standing = |showcase: &Showcase| {
        *showcase
            .village()
            .world()
            .get::<Standing>(showcase.village().player())
            .unwrap()
    };
    // Since Nov 18 the script has three stills ("Keep 1, 2 and 7 only"): the first two, short of
    // the plan.
    for stage in [1, 2] {
        let mut game = VillageGame::scripted_on_map(SEED, stage);
        assert_eq!(game.stage(), Some(stage));
        run_until_held(&mut game);
        let mut played = Showcase::on_maps(SEED);
        let mut keys = map_script::keys();
        for index in 0..stage {
            map_script::play_to(&mut played, &mut keys, index);
        }
        assert!(game.showcase().showing_map());
        assert_eq!(game.steps_run(), played.village().steps(), "stage {stage}");
        assert_eq!(
            standing(game.showcase()),
            standing(&played),
            "stage {stage}"
        );
        assert_eq!(game.showcase().opened(), played.opened(), "stage {stage}");
        let nothing = ActionMap::<Action>::new().take_step();
        for _ in 0..5 {
            game.step(&nothing);
        }
        assert_eq!(game.steps_run(), played.village().steps());
    }
    assert_eq!(
        VillageGame::scripted_on_map(SEED, 99).stage(),
        Some(MAP_STAGES.len())
    );
}

/// The routines demo's script (`DECISIONS.md`, Nov 18, "A demo script of its own") plays the
/// same way: a game scripted to a stage reaches what playing the script reaches, and holds.
#[test]
fn a_game_scripted_on_the_routines_script_plays_it_and_holds() {
    use engine_minds::standing::Standing;
    use minds_village::routines_script::{self, ROUTINES_STAGES};
    for stage in [3, 7] {
        let mut game = VillageGame::scripted_routines(SEED, stage);
        assert_eq!(game.stage(), Some(stage));
        run_until_held(&mut game);
        let mut played = Showcase::on_maps(SEED);
        let mut keys = minds_village::map_script::keys();
        for index in 0..stage {
            routines_script::play_to(&mut played, &mut keys, index);
        }
        assert_eq!(game.steps_run(), played.village().steps(), "stage {stage}");
        let standing = |showcase: &Showcase| {
            *showcase
                .village()
                .world()
                .get::<Standing>(showcase.village().player())
                .unwrap()
        };
        assert_eq!(
            standing(game.showcase()),
            standing(&played),
            "stage {stage}"
        );
        assert_eq!(game.showcase().opened(), played.opened(), "stage {stage}");
    }
    assert_eq!(
        VillageGame::scripted_routines(SEED, 99).stage(),
        Some(ROUTINES_STAGES.len())
    );
}

/// Build 8's demo script (`DECISIONS.md`, Nov 19, "build 8's demo document") plays the same
/// way: a game scripted to a stage reaches what playing the script reaches, and holds.
#[test]
fn a_game_scripted_on_the_gatherings_script_plays_it_and_holds() {
    use engine_minds::standing::Standing;
    use minds_village::gatherings_script::{self, GATHERINGS_STAGES};
    let stage = 3;
    let mut game = VillageGame::scripted_gatherings(SEED, stage);
    assert_eq!(game.stage(), Some(stage));
    run_until_held(&mut game);
    let mut played = Showcase::on_maps(SEED);
    let mut keys = minds_village::map_script::keys();
    for index in 0..stage {
        gatherings_script::play_to(&mut played, &mut keys, index);
    }
    assert_eq!(game.steps_run(), played.village().steps());
    let standing = |showcase: &Showcase| {
        *showcase
            .village()
            .world()
            .get::<Standing>(showcase.village().player())
            .unwrap()
    };
    assert_eq!(standing(game.showcase()), standing(&played));
    assert_eq!(game.showcase().opened(), played.opened());
    assert_eq!(
        VillageGame::scripted_gatherings(SEED, 99).stage(),
        Some(GATHERINGS_STAGES.len())
    );
}
