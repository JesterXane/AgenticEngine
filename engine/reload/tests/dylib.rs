//! Tier 1's loader without a game library (`DECISIONS.md`, "ECS tier 1, systems from a dylib, Phase 5
//! step 3"): the build id, noticing a rebuild, and refusing what isn't a game library while leaving the
//! phases alone. A full reload, with a built library, is exercised by the Phase 5 showcase.
#![cfg(not(target_arch = "wasm32"))]

use engine_ecs::schedule::Phases;
use engine_ecs::world::World;
use engine_reload::dylib::{GameLibrary, ReloadError, build_id};

fn temp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("agenticengine-test-{}-{name}", std::process::id()))
}

#[test]
fn the_build_id_is_the_same_each_time() {
    assert_eq!(build_id(), build_id());
}

#[test]
fn a_missing_library_is_an_error_and_never_changed() {
    let mut library = GameLibrary::new(temp("missing.dll"));
    assert!(!library.changed());
    let (mut world, mut phases) = (World::new(), Phases::new());
    assert!(matches!(
        library.load(&mut world, &mut phases),
        Err(ReloadError::Copy { .. })
    ));
    assert!(library.systems().is_empty());
}

#[test]
fn a_file_that_isnt_a_library_is_refused() {
    let path = temp("junk.dll");
    std::fs::write(&path, b"not a library").unwrap();
    let mut library = GameLibrary::new(&path);
    assert!(library.changed(), "a new file counts as changed");
    let (mut world, mut phases) = (World::new(), Phases::new());
    assert!(matches!(
        library.load(&mut world, &mut phases),
        Err(ReloadError::Open { .. })
    ));
    assert!(library.changed(), "still not loaded");
    std::fs::remove_file(path).unwrap();
}
