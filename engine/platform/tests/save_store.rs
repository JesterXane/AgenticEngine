//! The save store: namespaced raw-byte values, explicit flush, ordered migrations, export and
//! import, and degrading (never crashing) when storage is blocked, full, newer or corrupt.

use engine_platform::storage::text::{parse_text, write_text};
use engine_platform::storage::{Migration, Opened, SaveError, SaveStore};
use engine_testkit::storage::{FailingBackend, MemoryBackend};
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const NS: &str = "meatGrinder";

fn text(version: u32, pairs: &[(&str, &[u8])]) -> String {
    let values: BTreeMap<String, Vec<u8>> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect();
    write_text(NS, version, &values)
}

fn open(backend: MemoryBackend) -> (SaveStore<MemoryBackend>, Opened) {
    SaveStore::open(backend, NS, 1, &[])
}

#[test]
fn a_fresh_store_is_new_and_empty() {
    let (store, opened) = open(MemoryBackend::new());
    assert_eq!(opened, Opened::New);
    assert_eq!(store.get("best"), None);
    assert!(store.keys().is_empty());
    assert!(!store.is_dirty() && !store.is_read_only());
}

#[test]
fn values_are_raw_bytes() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("blob", &[0, 255, 10, 9]).unwrap();
    assert_eq!(store.get("blob"), Some(&[0u8, 255, 10, 9][..]));
    store.remove("blob").unwrap();
    assert_eq!(store.get("blob"), None);
}

#[test]
fn nothing_is_written_until_flush() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("best", b"1050").unwrap();
    assert!(store.is_dirty());
    assert!(store.backend().saves.is_empty());
    store.flush().unwrap();
    assert!(!store.is_dirty());
    assert_eq!(store.backend().saves[NS], text(1, &[("best", b"1050")]));
}

#[test]
fn a_flushed_save_loads_back() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("best", b"1050").unwrap();
    store.set("muted", b"1").unwrap();
    store.flush().unwrap();
    let (reopened, opened) = open(store.backend().clone());
    assert_eq!(opened, Opened::Loaded);
    assert_eq!(reopened.get("best"), Some(&b"1050"[..]));
    assert_eq!(reopened.keys(), ["best", "muted"]);
}

#[test]
fn removing_a_missing_key_is_not_a_change() {
    let (mut store, _) = open(MemoryBackend::new());
    store.remove("nothing").unwrap();
    assert!(!store.is_dirty());
}

#[test]
fn namespaces_are_kept_apart() {
    let (mut a, _) = SaveStore::open(MemoryBackend::new(), "gameA", 1, &[]);
    a.set("best", b"1").unwrap();
    a.flush().unwrap();
    let (b, opened) = SaveStore::open(a.backend().clone(), "gameB", 1, &[]);
    assert_eq!(opened, Opened::New);
    assert_eq!(b.get("best"), None);
}

// Migrations.

fn rename_hi_to_best(values: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    if let Some(v) = values.remove("hi") {
        values.insert("best".into(), v);
    }
    Ok(())
}

fn add_deaths(values: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    values
        .entry("deaths".into())
        .or_insert_with(|| b"0".to_vec());
    Ok(())
}

fn fail(_: &mut BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    Err("cannot upgrade".into())
}

const V3: [Migration; 2] = [rename_hi_to_best, add_deaths];

#[test]
fn older_saves_run_every_migration_in_order() {
    let backend = MemoryBackend::with(NS, &text(1, &[("hi", b"9")]));
    let (store, opened) = SaveStore::open(backend, NS, 3, &V3);
    assert_eq!(opened, Opened::Migrated { from: 1 });
    assert_eq!(store.get("best"), Some(&b"9"[..]));
    assert_eq!(store.get("deaths"), Some(&b"0"[..]));
    assert!(store.is_dirty(), "the upgrade is saved on the next flush");
}

#[test]
fn migrations_start_from_the_saved_version() {
    let backend = MemoryBackend::with(NS, &text(2, &[("hi", b"still here")]));
    let (store, opened) = SaveStore::open(backend, NS, 3, &V3);
    assert_eq!(opened, Opened::Migrated { from: 2 });
    assert_eq!(
        store.get("hi"),
        Some(&b"still here"[..]),
        "migration 1 did not run"
    );
}

#[test]
fn a_new_store_takes_the_current_version() {
    let (mut store, _) = SaveStore::open(MemoryBackend::new(), NS, 3, &V3);
    store.set("k", b"v").unwrap();
    store.flush().unwrap();
    assert_eq!(parse_text(&store.backend().saves[NS]).unwrap().version, 3);
}

#[test]
fn a_failed_migration_protects_the_save() {
    let original = text(1, &[("hi", b"9")]);
    let backend = MemoryBackend::with(NS, &original);
    let (mut store, opened) = SaveStore::open(backend, NS, 3, &[rename_hi_to_best, fail]);
    assert!(
        matches!(opened, Opened::MigrationFailed { from: 1, .. }),
        "{opened:?}"
    );
    assert!(store.is_read_only());
    assert_eq!(store.set("k", b"v"), Err(SaveError::ReadOnly));
    store.flush().unwrap();
    assert_eq!(store.backend().saves[NS], original);
}

#[test]
fn a_newer_save_is_never_overwritten() {
    let newer = text(5, &[("future", b"data")]);
    let (mut store, opened) = SaveStore::open(MemoryBackend::with(NS, &newer), NS, 3, &V3);
    assert_eq!(opened, Opened::Newer { found: 5 });
    assert!(store.is_read_only());
    assert_eq!(store.get("future"), None, "opened empty");
    assert_eq!(store.set("best", b"1"), Err(SaveError::ReadOnly));
    assert_eq!(store.remove("future"), Err(SaveError::ReadOnly));
    assert_eq!(store.import(&text(3, &[])), Err(SaveError::ReadOnly));
    store.flush().unwrap();
    assert_eq!(store.backend().saves[NS], newer);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "migrations")]
fn the_migration_count_must_match_the_version() {
    SaveStore::open(MemoryBackend::new(), NS, 3, &[add_deaths]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "namespace")]
fn the_namespace_must_be_filename_safe() {
    SaveStore::open(MemoryBackend::new(), "../escape", 1, &[]);
}

// Corrupt saves.

#[test]
fn a_corrupt_save_is_set_aside_and_the_store_starts_fresh() {
    let (mut store, opened) = open(MemoryBackend::with(NS, "garbage\n"));
    match &opened {
        Opened::Corrupt {
            error,
            set_aside_as: Some(name),
        } => {
            assert!(error.contains("line 1"), "{error}");
            assert_eq!(name, "meatGrinder.corrupt-1.save");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        store.backend().set_aside["meatGrinder.corrupt-1.save"],
        "garbage\n"
    );
    assert!(!store.is_read_only());
    store.set("best", b"1").unwrap();
    store.flush().unwrap();
}

#[test]
fn a_save_for_another_namespace_counts_as_corrupt() {
    let foreign = write_text("other", 1, &BTreeMap::new());
    let (_, opened) = open(MemoryBackend::with(NS, &foreign));
    assert!(matches!(opened, Opened::Corrupt { .. }), "{opened:?}");
}

#[test]
fn a_corrupt_save_that_cannot_be_set_aside_is_protected() {
    let mut backend = FailingBackend::everything();
    backend.fail_load = false;
    backend.fail_store = false;
    backend.inner = MemoryBackend::with(NS, "garbage\n");
    let (mut store, opened) = SaveStore::open(backend, NS, 1, &[]);
    assert!(
        matches!(
            opened,
            Opened::Corrupt {
                set_aside_as: None,
                ..
            }
        ),
        "{opened:?}"
    );
    assert!(store.is_read_only());
    assert_eq!(store.set("k", b"v"), Err(SaveError::ReadOnly));
}

// Blocked and full storage.

#[test]
fn unavailable_storage_still_lets_the_game_play() {
    let (mut store, opened) = SaveStore::open(FailingBackend::everything(), NS, 1, &[]);
    assert!(matches!(opened, Opened::Unavailable { .. }), "{opened:?}");
    store.set("best", b"1").unwrap();
    assert_eq!(store.get("best"), Some(&b"1"[..]));
    assert!(matches!(store.flush(), Err(SaveError::Backend(_))));
    assert!(store.is_dirty(), "kept for the next flush");
}

#[test]
fn a_failed_write_keeps_the_changes_for_the_next_flush() {
    let (mut store, opened) = SaveStore::open(FailingBackend::writes(), NS, 1, &[]);
    assert_eq!(opened, Opened::New);
    store.set("best", b"1").unwrap();
    assert!(store.flush().is_err());
    assert!(store.is_dirty());
}

// Export and import.

#[test]
fn export_is_the_save_text() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("best", b"1050").unwrap();
    assert_eq!(store.export(), text(1, &[("best", b"1050")]));
}

#[test]
fn import_replaces_every_value_and_marks_the_store_dirty() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("old", b"x").unwrap();
    store.flush().unwrap();
    store.import(&text(1, &[("best", b"7")])).unwrap();
    assert_eq!(store.keys(), ["best"]);
    assert!(store.is_dirty());
}

#[test]
fn importing_an_older_backup_migrates_it() {
    let (mut store, _) = SaveStore::open(MemoryBackend::new(), NS, 3, &V3);
    store.import(&text(1, &[("hi", b"4")])).unwrap();
    assert_eq!(store.get("best"), Some(&b"4"[..]));
    assert_eq!(store.get("deaths"), Some(&b"0"[..]));
}

#[test]
fn bad_imports_change_nothing() {
    let (mut store, _) = SaveStore::open(MemoryBackend::new(), NS, 3, &V3);
    store.set("keep", b"me").unwrap();
    let bad = [
        "not a save".to_string(),
        write_text("someOtherGame", 3, &BTreeMap::new()),
        text(9, &[]),
    ];
    for import in bad {
        assert!(
            matches!(store.import(&import), Err(SaveError::Import(_))),
            "{import:?}"
        );
        assert_eq!(store.keys(), ["keep"]);
    }
}

#[test]
fn a_save_claiming_version_0_is_corrupt() {
    let (_, opened) = SaveStore::open(MemoryBackend::with(NS, &text(0, &[])), NS, 3, &V3);
    assert!(matches!(opened, Opened::Corrupt { .. }), "{opened:?}");
}

// The checksum (save format 2).

#[test]
fn a_save_cut_short_counts_as_corrupt() {
    let full = text(1, &[("best", b"1050"), ("deaths", b"42")]);
    let cut = &full[..full.len() - 10];
    let (_, opened) = open(MemoryBackend::with(NS, cut));
    match opened {
        Opened::Corrupt { error, .. } => assert!(error.contains("checksum"), "{error}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_format_1_save_still_loads_and_is_rewritten_as_format_2() {
    let old = "agentic-save 1 meatGrinder 1\nbest\tMTA1MA==\n";
    let (mut store, opened) = open(MemoryBackend::with(NS, old));
    assert_eq!(opened, Opened::Loaded);
    assert_eq!(store.get("best"), Some(&b"1050"[..]));
    store.set("deaths", b"1").unwrap();
    store.flush().unwrap();
    assert!(store.backend().saves[NS].starts_with("agentic-save 2 meatGrinder 1\n"));
}

// The last good copy.

const LAST_GOOD: &str = "meatGrinder.last-good";

fn open_kept(backend: MemoryBackend) -> (SaveStore<MemoryBackend>, Opened) {
    SaveStore::open_keeping_last_good(backend, NS, 1, &[])
}

#[test]
fn a_store_keeping_the_last_good_copy_writes_the_old_save_beside_the_new() {
    let (mut store, _) = open_kept(MemoryBackend::new());
    store.set("best", b"1").unwrap();
    store.flush().unwrap();
    assert!(
        !store.backend().saves.contains_key(LAST_GOOD),
        "nothing older to keep yet"
    );
    store.set("best", b"2").unwrap();
    store.flush().unwrap();
    assert_eq!(store.backend().saves[NS], text(1, &[("best", b"2")]));
    assert_eq!(store.backend().saves[LAST_GOOD], text(1, &[("best", b"1")]));
    let writes = &store.backend().writes;
    assert_eq!(
        writes[writes.len() - 2..],
        [format!("store {LAST_GOOD}"), format!("store {NS}")],
        "the old copy is kept before the new one replaces it"
    );
}

#[test]
fn a_damaged_save_falls_back_to_the_last_good_copy() {
    let mut backend = MemoryBackend::new();
    backend.saves.insert(
        NS.into(),
        "agentic-save 2 meatGrinder 1\nbest\tMg==\n".into(),
    );
    backend
        .saves
        .insert(LAST_GOOD.into(), text(1, &[("best", b"1")]));
    let (mut store, opened) = open_kept(backend);
    match &opened {
        Opened::Recovered {
            error,
            set_aside_as: Some(name),
        } => {
            assert!(error.contains("checksum"), "{error}");
            assert_eq!(name, "meatGrinder.corrupt-1.save");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(store.get("best"), Some(&b"1"[..]));
    assert!(!store.is_read_only());
    assert!(
        store.is_dirty(),
        "the recovered copy is saved again on the next flush"
    );
    store.flush().unwrap();
    assert_eq!(store.backend().saves[NS], text(1, &[("best", b"1")]));
    assert_eq!(
        store.backend().saves[LAST_GOOD],
        text(1, &[("best", b"1")]),
        "the damaged save never becomes the last good copy"
    );
}

#[test]
fn a_damaged_save_with_a_damaged_last_good_copy_is_corrupt() {
    let mut backend = MemoryBackend::new();
    backend.saves.insert(NS.into(), "garbage".into());
    backend
        .saves
        .insert(LAST_GOOD.into(), "also garbage".into());
    let (store, opened) = open_kept(backend);
    assert!(matches!(opened, Opened::Corrupt { .. }), "{opened:?}");
    assert!(store.keys().is_empty());
}

#[test]
fn a_write_failing_mid_save_keeps_the_old_copy() {
    let (mut store, _) = open_kept(MemoryBackend::new());
    store.set("best", b"1").unwrap();
    store.flush().unwrap();
    let saved = store.backend().clone();
    // The last good copy is written, then storage fills before the new save lands.
    let failing = engine_testkit::storage::FailingBackend::wrapping(saved, 1);
    let (mut store, opened) = SaveStore::open_keeping_last_good(failing, NS, 1, &[]);
    assert_eq!(opened, Opened::Loaded);
    store.set("best", b"2").unwrap();
    assert!(store.flush().is_err());
    assert!(store.is_dirty(), "kept for the next flush");
    let mut backend = store.backend().inner.clone();
    // Storage now holds the old save, whole, in both places.
    let (reopened, opened) = open_kept(std::mem::take(&mut backend));
    assert_eq!(opened, Opened::Loaded);
    assert_eq!(reopened.get("best"), Some(&b"1"[..]));
}

#[test]
fn a_failed_last_good_write_leaves_the_save_untouched() {
    let (mut store, _) = open_kept(MemoryBackend::new());
    store.set("best", b"1").unwrap();
    store.flush().unwrap();
    let saved = store.backend().clone();
    let failing = engine_testkit::storage::FailingBackend::wrapping(saved, 0);
    let (mut store, _) = SaveStore::open_keeping_last_good(failing, NS, 1, &[]);
    store.set("best", b"2").unwrap();
    assert!(store.flush().is_err());
    assert_eq!(store.backend().inner.saves[NS], text(1, &[("best", b"1")]));
}

#[test]
fn a_plain_store_writes_no_last_good_copy() {
    let (mut store, _) = open(MemoryBackend::new());
    store.set("best", b"1").unwrap();
    store.flush().unwrap();
    store.set("best", b"2").unwrap();
    store.flush().unwrap();
    assert_eq!(store.backend().saves.keys().collect::<Vec<_>>(), [NS]);
}
