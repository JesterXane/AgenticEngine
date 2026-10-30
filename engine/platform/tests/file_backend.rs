//! Native save files: one `<namespace>.save` per game in a directory the host passes in,
//! replaced by writing a temporary file and renaming it over the old one.
#![cfg(not(target_arch = "wasm32"))]

use engine_platform::storage::{Backend, FileBackend, Opened, SaveStore};
use std::fs;
use std::path::PathBuf;

/// A fresh, empty directory for one test.
fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("agentic-engine-file-backend")
        .join(format!("{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn nothing_saved_loads_as_none_even_without_the_directory() {
    let dir = dir("none");
    assert_eq!(FileBackend::new(&dir).load("game"), Ok(None));
}

#[test]
fn store_creates_the_directory_and_the_namespace_file() {
    let dir = dir("store");
    let mut files = FileBackend::new(&dir);
    files.store("game", "text\n").unwrap();
    assert_eq!(fs::read_to_string(dir.join("game.save")).unwrap(), "text\n");
    assert_eq!(files.load("game"), Ok(Some("text\n".into())));
}

#[test]
fn store_replaces_the_old_file_and_leaves_no_temporary_file() {
    let dir = dir("replace");
    let mut files = FileBackend::new(&dir);
    files.store("game", "one").unwrap();
    files.store("game", "two").unwrap();
    assert_eq!(files.load("game"), Ok(Some("two".into())));
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, ["game.save"]);
}

#[test]
fn set_aside_renames_with_the_next_free_number() {
    let dir = dir("aside");
    let mut files = FileBackend::new(&dir);
    files.store("game", "bad1").unwrap();
    assert_eq!(files.set_aside("game"), Ok("game.corrupt-1.save".into()));
    files.store("game", "bad2").unwrap();
    assert_eq!(files.set_aside("game"), Ok("game.corrupt-2.save".into()));
    assert_eq!(
        fs::read_to_string(dir.join("game.corrupt-1.save")).unwrap(),
        "bad1"
    );
    assert_eq!(
        fs::read_to_string(dir.join("game.corrupt-2.save")).unwrap(),
        "bad2"
    );
    assert_eq!(files.load("game"), Ok(None));
}

#[test]
fn an_unreadable_location_is_an_error_not_a_crash() {
    let dir = dir("blocked");
    fs::create_dir_all(&dir).unwrap();
    // A directory where the save file should be makes reading and writing fail.
    fs::create_dir_all(dir.join("game.save")).unwrap();
    let mut files = FileBackend::new(&dir);
    assert!(files.load("game").is_err());
    assert!(files.store("game", "x").is_err());
}

#[test]
fn a_save_store_round_trips_through_files() {
    let dir = dir("store-round-trip");
    let (mut store, opened) = SaveStore::open(FileBackend::new(&dir), "game", 1, &[]);
    assert_eq!(opened, Opened::New);
    store.set("best", &[1, 2, 3]).unwrap();
    store.flush().unwrap();
    let (reopened, opened) = SaveStore::open(FileBackend::new(&dir), "game", 1, &[]);
    assert_eq!(opened, Opened::Loaded);
    assert_eq!(reopened.get("best"), Some(&[1u8, 2, 3][..]));
}

#[test]
fn a_corrupt_file_is_kept_beside_a_fresh_save() {
    let dir = dir("store-corrupt");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("game.save"), "garbage").unwrap();
    let (mut store, opened) = SaveStore::open(FileBackend::new(&dir), "game", 1, &[]);
    assert!(
        matches!(
            opened,
            Opened::Corrupt {
                set_aside_as: Some(_),
                ..
            }
        ),
        "{opened:?}"
    );
    store.set("k", b"v").unwrap();
    store.flush().unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("game.corrupt-1.save")).unwrap(),
        "garbage"
    );
    assert!(dir.join("game.save").exists());
}
