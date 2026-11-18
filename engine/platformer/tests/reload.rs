//! Track C step 4, the tuning file reloading (`DECISIONS.md`, 2026-11-18, "Track C step 4, the
//! tuning file reloading"): behind `dev-reload`, native only. A `TuningFile` notices a change by the
//! file's modified time, polled a few times a second; a good change gives the new tuning; a bad
//! one keeps the last good tuning and reports its error once, and the next save is tried again.

#![cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]

use engine_platformer::TuningFile;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const TUNING: &str = include_str!("data/movement.toml");

/// A fresh copy of the test tuning in its own file, named for `test`.
fn copy(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("engine-platformer-reload");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{test}.toml"));
    std::fs::write(&path, TUNING).unwrap();
    set_time(&path, 1_000);
    path
}

/// Writes `text` and sets the file's modified time to `secs` after the epoch, so a change is seen
/// however coarse the file system's clock is.
fn save(path: &PathBuf, text: &str, secs: u64) {
    std::fs::write(path, text).unwrap();
    set_time(path, secs);
}

fn set_time(path: &PathBuf, secs: u64) {
    let file: File = OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

#[test]
fn a_saved_change_is_read_and_an_unchanged_file_is_not() {
    let path = copy("change");
    let start = Instant::now();
    let (mut file, tuning) = TuningFile::open(&path, Duration::from_millis(250)).unwrap();
    assert_eq!(tuning.run, 430.0);
    assert!(
        file.poll(start + Duration::from_secs(1)).is_none(),
        "unchanged"
    );
    save(&path, &TUNING.replace("run = 430.0", "run = 500.0"), 2_000);
    // Too soon after the last look: not checked yet.
    assert!(file.poll(start + Duration::from_millis(1_100)).is_none());
    let got = file.poll(start + Duration::from_secs(2)).expect("seen");
    assert_eq!(got.unwrap().run, 500.0);
    assert!(
        file.poll(start + Duration::from_secs(3)).is_none(),
        "seen once"
    );
}

#[test]
fn a_bad_save_keeps_the_last_good_tuning_and_is_reported_once() {
    let path = copy("bad");
    let start = Instant::now();
    let (mut file, _) = TuningFile::open(&path, Duration::from_millis(250)).unwrap();
    save(
        &path,
        &TUNING.replace("coyote = 0.08", "coyote = soon"),
        2_000,
    );
    let err = file
        .poll(start + Duration::from_secs(1))
        .expect("seen")
        .unwrap_err();
    assert!(err.contains("coyote") || err.contains("line"), "{err}");
    assert_eq!(file.last_good().coyote, 0.08, "the last good tuning stays");
    assert!(
        file.poll(start + Duration::from_secs(2)).is_none(),
        "reported once"
    );
    save(
        &path,
        &TUNING.replace("coyote = 0.08", "coyote = 0.1"),
        3_000,
    );
    let got = file
        .poll(start + Duration::from_secs(3))
        .expect("seen")
        .unwrap();
    assert_eq!(got.coyote, 0.1);
    assert_eq!(file.last_good().coyote, 0.1);
}

#[test]
fn a_file_that_cannot_be_read_at_open_is_an_error() {
    let missing = std::env::temp_dir().join("engine-platformer-reload/none.toml");
    let err = TuningFile::open(&missing, Duration::from_millis(250)).unwrap_err();
    assert!(err.contains("none.toml"), "{err}");
}
