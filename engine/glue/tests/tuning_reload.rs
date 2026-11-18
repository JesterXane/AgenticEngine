//! Track C step 4 in the glue (`DECISIONS.md`, 2026-11-18, "Track C step 4, the tuning file
//! reloading"): behind `dev-reload`, `reload_tunings` swaps a kind's tuning in `ControllerKinds`
//! when its file is saved, and keeps it, reporting the error, when the save is bad.

#![cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]

use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{ControllerKinds, Kind, TuningFiles, reload_tunings};
use engine_platformer::TuningFile;
use std::fs::OpenOptions;
use std::time::{Duration, SystemTime};

const TUNING: &str = include_str!("../../platformer/tests/data/movement.toml");

fn save(path: &std::path::Path, text: &str, secs: u64) {
    std::fs::write(path, text).unwrap();
    OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

#[test]
fn a_saved_tuning_reaches_its_kind_and_a_bad_one_is_kept_out() {
    let dir = std::env::temp_dir().join("engine-glue-reload");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("hero.toml");
    save(&path, TUNING, 1_000);
    let (file, tuning) = TuningFile::open(&path, Duration::ZERO).unwrap();
    let mut world = World::new();
    world.insert_resource(ControllerKinds(vec![tuning]));
    world.insert_resource(TuningFiles::new(vec![(Kind(0), file)]));
    let mut phases = Phases::new();
    phases.add(Phase::Input, reload_tunings);
    phases.build(&mut world).expect("build");

    phases.run_step(&mut world);
    assert_eq!(world.resource::<ControllerKinds>().unwrap().0[0].run, 430.0);
    save(&path, &TUNING.replace("run = 430.0", "run = 520.0"), 2_000);
    phases.run_step(&mut world);
    assert_eq!(world.resource::<ControllerKinds>().unwrap().0[0].run, 520.0);
    save(&path, &TUNING.replace("run = 430.0", "run = fast"), 3_000);
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<ControllerKinds>().unwrap().0[0].run,
        520.0,
        "kept"
    );
    let errors = &world.resource::<TuningFiles>().unwrap().errors;
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("hero.toml"), "{errors:?}");
}
