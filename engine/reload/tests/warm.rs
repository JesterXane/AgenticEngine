//! Warm restart, tier 3 (`DECISIONS.md`, "ECS Phase 5 plan" step 1): the world, with reflected camera and
//! editor state, saved to a temp file; a relaunch flag naming it; the new process loading it before
//! its first step, and the file removed once loaded.
#![cfg(not(target_arch = "wasm32"))]

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_reload::warm::{RESTORE_FLAG, RestoreError, prepare, restore, restore_arg};

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

/// Editor state a game registers as a reflected resource, so a restart keeps it.
#[derive(Reflect, Clone, Debug, PartialEq)]
struct Camera {
    x: f32,
    zoom: f32,
}

fn types(world: &mut World) {
    world.register::<Pos>().unwrap();
    world.register_reflected_resource::<Camera>();
}

#[test]
fn a_saved_world_comes_back_in_a_fresh_one_and_the_file_goes() {
    let mut world = World::new();
    types(&mut world);
    world.insert_resource(Camera { x: 40.0, zoom: 2.0 });
    for i in 0..1_000 {
        world.spawn((Pos { x: i as f32 },));
    }
    let file = prepare(&world).unwrap();
    assert!(file.exists());
    let mut back = World::new();
    types(&mut back);
    restore(&mut back, &file).unwrap();
    assert!(!file.exists(), "the file is removed once loaded");
    assert_eq!(back.len(), 1_000);
    assert_eq!(
        back.resource::<Camera>(),
        Some(&Camera { x: 40.0, zoom: 2.0 })
    );
}

#[test]
fn the_restore_flag_names_the_file() {
    let args = ["game.exe", "--fullscreen", RESTORE_FLAG, "C:/temp/x.save"].map(String::from);
    assert_eq!(
        restore_arg(args.into_iter()),
        Some(std::path::PathBuf::from("C:/temp/x.save"))
    );
    assert_eq!(restore_arg(["game.exe".to_owned()].into_iter()), None);
    assert_eq!(
        restore_arg(["game.exe".to_owned(), RESTORE_FLAG.to_owned()].into_iter()),
        None
    );
}

#[test]
fn a_missing_or_unreadable_file_is_an_error_and_the_world_stays_fresh() {
    let mut world = World::new();
    types(&mut world);
    let missing = std::env::temp_dir().join("agenticengine-no-such-restart.save");
    assert!(matches!(
        restore(&mut world, &missing),
        Err(RestoreError::Read { .. })
    ));
    let junk = std::env::temp_dir().join(format!("agenticengine-junk-{}.save", std::process::id()));
    std::fs::write(&junk, b"not a save").unwrap();
    assert!(matches!(
        restore(&mut world, &junk),
        Err(RestoreError::Load { .. })
    ));
    assert!(world.is_empty());
    assert!(junk.exists(), "a file that didn't load is kept, to look at");
    std::fs::remove_file(junk).unwrap();
}
