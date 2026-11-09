//! Save slots (track G, M14): a namespace per slot plus a metadata namespace, data written
//! before metadata, counts passed in by the game, rolling auto slots, the last good copy, and a
//! wall clock from the host (a fake one here).

use engine_platform::storage::slots::{
    SaveInfo, Slot, SlotConfig, SlotState, Slots, meta_namespace, slot_namespace,
};
use engine_platform::storage::text::write_text;
use engine_platform::storage::{Opened, SaveError, last_good_namespace};
use engine_testkit::clock::FakeWallClock;
use engine_testkit::storage::{FailingBackend, MemoryBackend};
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GAME: &str = "harvest";
/// 2026-11-26 12:00 UTC, in Unix milliseconds.
const THANKSGIVING_NOON: u64 = 1_795_694_400_000;

fn config(manual: u32, auto: u32) -> SlotConfig {
    SlotConfig {
        game: GAME.into(),
        manual,
        auto,
        version: 1,
        migrations: Vec::new(),
        build: "0.1.0+abc123".into(),
    }
}

fn slots(backend: MemoryBackend) -> (Slots<MemoryBackend>, FakeWallClock) {
    let clock = FakeWallClock::new(THANKSGIVING_NOON);
    (
        Slots::new(backend, config(3, 3), Box::new(clock.clone())),
        clock,
    )
}

fn values(pairs: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect()
}

fn info(playtime_ms: u64, summary: &str) -> SaveInfo {
    SaveInfo {
        playtime_ms,
        game: summary.as_bytes().to_vec(),
        thumbnail: None,
    }
}

#[test]
fn slots_are_named_by_game_kind_and_number() {
    assert_eq!(slot_namespace(GAME, Slot::Manual(1)), "harvest.slot-1");
    assert_eq!(slot_namespace(GAME, Slot::Auto(3)), "harvest.auto-3");
    assert_eq!(meta_namespace(GAME, Slot::Manual(2)), "harvest.slot-2.meta");
}

#[test]
fn the_game_passes_in_the_counts() {
    let (mut slots, _) = slots(MemoryBackend::new());
    let listed: Vec<Slot> = slots.list().iter().map(|entry| entry.slot).collect();
    assert_eq!(
        listed,
        [
            Slot::Manual(1),
            Slot::Manual(2),
            Slot::Manual(3),
            Slot::Auto(1),
            Slot::Auto(2),
            Slot::Auto(3),
        ]
    );
    let clock = FakeWallClock::new(0);
    let mut bench_game = Slots::new(MemoryBackend::new(), config(1, 0), Box::new(clock));
    let listed: Vec<Slot> = bench_game.list().iter().map(|entry| entry.slot).collect();
    assert_eq!(listed, [Slot::Manual(1)]);
}

#[test]
fn a_fresh_game_lists_every_slot_empty() {
    let (mut slots, _) = slots(MemoryBackend::new());
    assert!(
        slots
            .list()
            .iter()
            .all(|entry| entry.state == SlotState::Empty)
    );
}

#[test]
fn a_saved_slot_lists_its_metadata_and_loads_its_values() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(
            Slot::Manual(2),
            &values(&[("day", b"4")]),
            info(90_000, "Day 4, the kitchen"),
        )
        .unwrap();
    let entry = slots
        .list()
        .into_iter()
        .find(|e| e.slot == Slot::Manual(2))
        .unwrap();
    match entry.state {
        SlotState::Saved(meta) => {
            assert_eq!(
                meta.saved_at_ms, THANKSGIVING_NOON,
                "from the host's wall clock"
            );
            assert_eq!(meta.playtime_ms, 90_000);
            assert_eq!(meta.build, "0.1.0+abc123");
            assert_eq!(meta.version, 1);
            assert_eq!(meta.game, b"Day 4, the kitchen");
            assert_eq!(meta.thumbnail, None, "off by default");
        }
        other => panic!("{other:?}"),
    }
    let loaded = slots.load(Slot::Manual(2));
    assert_eq!(loaded.opened, Opened::Loaded);
    assert_eq!(loaded.values, values(&[("day", b"4")]));
}

#[test]
fn an_empty_slot_loads_as_new_and_empty() {
    let (mut slots, _) = slots(MemoryBackend::new());
    let loaded = slots.load(Slot::Auto(1));
    assert_eq!(loaded.opened, Opened::New);
    assert!(loaded.values.is_empty());
}

#[test]
fn data_is_written_before_metadata() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, ""))
        .unwrap();
    assert_eq!(
        slots.backend().writes,
        ["store harvest.slot-1", "store harvest.slot-1.meta"]
    );
}

#[test]
fn a_failed_data_write_leaves_the_metadata_alone() {
    let clock = FakeWallClock::new(1);
    let mut slots = Slots::new(
        FailingBackend::after_stores(0),
        config(1, 0),
        Box::new(clock),
    );
    let result = slots.save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, "x"));
    assert!(matches!(result, Err(SaveError::Backend(_))), "{result:?}");
    assert!(
        slots.backend().inner.saves.is_empty(),
        "no metadata without its data"
    );
}

#[test]
fn saving_again_replaces_every_value_and_keeps_the_last_good_copy() {
    let (mut slots, clock) = slots(MemoryBackend::new());
    slots
        .save(
            Slot::Manual(1),
            &values(&[("a", b"1"), ("old", b"x")]),
            info(1, "first"),
        )
        .unwrap();
    clock.advance_ms(60_000);
    slots
        .save(Slot::Manual(1), &values(&[("a", b"2")]), info(2, "second"))
        .unwrap();
    let loaded = slots.load(Slot::Manual(1));
    assert_eq!(loaded.values, values(&[("a", b"2")]), "old keys are gone");
    let saves = &slots.backend().saves;
    assert!(saves.contains_key(&last_good_namespace("harvest.slot-1")));
    assert!(saves.contains_key(&last_good_namespace("harvest.slot-1.meta")));
    let Some(SlotState::Saved(meta)) = slots
        .list()
        .into_iter()
        .find(|e| e.slot == Slot::Manual(1))
        .map(|e| e.state)
    else {
        panic!("slot 1 is saved");
    };
    assert_eq!(meta.saved_at_ms, THANKSGIVING_NOON + 60_000);
    assert_eq!(meta.game, b"second");
}

#[test]
fn deleting_a_slot_removes_its_data_metadata_and_copies() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, ""))
        .unwrap();
    slots
        .save(Slot::Manual(1), &values(&[("a", b"2")]), info(0, ""))
        .unwrap();
    slots
        .save(Slot::Manual(2), &values(&[("b", b"1")]), info(0, ""))
        .unwrap();
    slots.delete(Slot::Manual(1)).unwrap();
    let names: Vec<&String> = slots.backend().saves.keys().collect();
    assert_eq!(names, ["harvest.slot-2", "harvest.slot-2.meta"]);
    assert_eq!(
        slots.list()[0].state,
        SlotState::Empty,
        "slot 1 is empty again"
    );
}

#[test]
fn metadata_is_deleted_before_data() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, ""))
        .unwrap();
    slots.backend_mut().writes.clear();
    slots.delete(Slot::Manual(1)).unwrap();
    assert_eq!(
        slots.backend().writes[0],
        "remove harvest.slot-1.meta",
        "a listed slot always has its data"
    );
}

// Rolling auto slots.

fn auto_summaries(slots: &mut Slots<MemoryBackend>) -> Vec<String> {
    slots
        .list()
        .into_iter()
        .filter(|e| matches!(e.slot, Slot::Auto(_)))
        .map(|e| match e.state {
            SlotState::Saved(meta) => String::from_utf8(meta.game).unwrap(),
            SlotState::Empty => "-".into(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn auto_saves_fill_the_empty_auto_slots_first_then_replace_the_oldest() {
    let (mut slots, clock) = slots(MemoryBackend::new());
    for day in 1..=5 {
        clock.advance_ms(1);
        let slot = slots
            .auto_save(
                &values(&[("day", day.to_string().as_bytes())]),
                info(0, &format!("day {day}")),
            )
            .unwrap();
        let expected = [
            Slot::Auto(1),
            Slot::Auto(2),
            Slot::Auto(3),
            Slot::Auto(1),
            Slot::Auto(2),
        ];
        assert_eq!(slot, expected[day - 1], "day {day}");
    }
    assert_eq!(auto_summaries(&mut slots), ["day 4", "day 5", "day 3"]);
}

#[test]
fn rotation_follows_the_save_order_not_the_wall_clock() {
    let (mut slots, clock) = slots(MemoryBackend::new());
    slots.auto_save(&values(&[]), info(0, "a")).unwrap();
    // The player sets their clock back a day.
    clock.set_ms(THANKSGIVING_NOON - 86_400_000);
    slots.auto_save(&values(&[]), info(0, "b")).unwrap();
    slots.auto_save(&values(&[]), info(0, "c")).unwrap();
    slots.auto_save(&values(&[]), info(0, "d")).unwrap();
    assert_eq!(auto_summaries(&mut slots), ["d", "b", "c"], "a was oldest");
}

#[test]
fn a_game_with_no_auto_slots_cannot_auto_save() {
    let clock = FakeWallClock::new(0);
    let mut slots = Slots::new(MemoryBackend::new(), config(2, 0), Box::new(clock));
    assert_eq!(
        slots.auto_save(&values(&[]), info(0, "")),
        Err(SaveError::ReadOnly)
    );
}

#[test]
fn a_marked_auto_save_waits_for_the_host_to_flush() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots.mark_auto_save(values(&[("day", b"1")]), info(0, "day 1"));
    assert!(
        slots.backend().saves.is_empty(),
        "nothing written in the step"
    );
    assert!(slots.has_pending());
    assert_eq!(slots.flush_pending(), Some(Ok(Slot::Auto(1))));
    assert!(!slots.has_pending());
    assert_eq!(slots.flush_pending(), None, "only once");
    assert_eq!(slots.load(Slot::Auto(1)).values, values(&[("day", b"1")]));
}

#[test]
fn a_later_mark_replaces_an_unflushed_one() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots.mark_auto_save(values(&[("day", b"1")]), info(0, "day 1"));
    slots.mark_auto_save(values(&[("day", b"2")]), info(0, "day 2"));
    assert_eq!(slots.flush_pending(), Some(Ok(Slot::Auto(1))));
    assert_eq!(slots.load(Slot::Auto(1)).values, values(&[("day", b"2")]));
    assert_eq!(slots.load(Slot::Auto(2)).opened, Opened::New);
}

#[test]
fn a_failed_flush_keeps_the_mark_for_the_next_frame() {
    let clock = FakeWallClock::new(0);
    let mut slots = Slots::new(FailingBackend::writes(), config(0, 1), Box::new(clock));
    slots.mark_auto_save(values(&[("day", b"1")]), info(0, ""));
    assert!(matches!(
        slots.flush_pending(),
        Some(Err(SaveError::Backend(_)))
    ));
    assert!(slots.has_pending());
}

// Damaged, newer and recovered slots.

#[test]
fn damaged_metadata_lists_the_slot_as_damaged_without_touching_it() {
    let mut backend = MemoryBackend::new();
    backend
        .saves
        .insert("harvest.slot-1.meta".into(), "garbage".into());
    let (mut slots, _) = slots(backend);
    assert!(matches!(slots.list()[0].state, SlotState::Damaged { .. }));
    assert_eq!(
        slots.backend().saves["harvest.slot-1.meta"],
        "garbage",
        "listing never writes"
    );
    assert!(slots.backend().set_aside.is_empty());
}

#[test]
fn damaged_metadata_lists_its_last_good_copy() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, "first"))
        .unwrap();
    slots
        .save(Slot::Manual(1), &values(&[("a", b"2")]), info(0, "second"))
        .unwrap();
    slots
        .backend_mut()
        .saves
        .insert("harvest.slot-1.meta".into(), "cut sh".into());
    match &slots.list()[0].state {
        SlotState::Saved(meta) => assert_eq!(meta.game, b"first"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_damaged_slot_loads_its_last_good_copy() {
    let (mut slots, _) = slots(MemoryBackend::new());
    slots
        .save(Slot::Manual(1), &values(&[("a", b"1")]), info(0, ""))
        .unwrap();
    slots
        .save(Slot::Manual(1), &values(&[("a", b"2")]), info(0, ""))
        .unwrap();
    slots.backend_mut().saves.insert(
        "harvest.slot-1".into(),
        "agentic-save 2 harvest.slot-1 1\na\tMg==\n".into(),
    );
    let loaded = slots.load(Slot::Manual(1));
    assert!(
        matches!(loaded.opened, Opened::Recovered { .. }),
        "{:?}",
        loaded.opened
    );
    assert_eq!(loaded.values, values(&[("a", b"1")]));
}

#[test]
fn a_slot_from_a_newer_game_lists_as_newer_and_is_never_overwritten() {
    let newer_meta = write_text(
        "harvest.auto-1.meta",
        1,
        &values(&[
            ("build", b"9.0.0"),
            ("game", b""),
            ("playtime-ms", b"0"),
            ("saved-at-ms", b"0"),
            ("sequence", b"1"),
            ("version", b"7"),
        ]),
    );
    let newer_data = write_text("harvest.auto-1", 7, &BTreeMap::new());
    let mut backend = MemoryBackend::new();
    backend
        .saves
        .insert("harvest.auto-1.meta".into(), newer_meta);
    backend
        .saves
        .insert("harvest.auto-1".into(), newer_data.clone());
    let clock = FakeWallClock::new(0);
    let mut slots = Slots::new(backend, config(0, 1), Box::new(clock));
    assert_eq!(slots.list()[0].state, SlotState::Newer { found: 7 });
    assert_eq!(
        slots.save(Slot::Auto(1), &values(&[]), info(0, "")),
        Err(SaveError::ReadOnly)
    );
    assert_eq!(
        slots.auto_save(&values(&[]), info(0, "")),
        Err(SaveError::ReadOnly),
        "the only auto slot is protected"
    );
    assert_eq!(slots.backend().saves["harvest.auto-1"], newer_data);
}

#[test]
fn a_thumbnail_is_kept_when_the_game_gives_one() {
    let (mut slots, _) = slots(MemoryBackend::new());
    let png = [0x89, b'P', b'N', b'G', 0, 1, 2];
    slots
        .save(
            Slot::Manual(1),
            &values(&[]),
            SaveInfo {
                playtime_ms: 0,
                game: Vec::new(),
                thumbnail: Some(png.to_vec()),
            },
        )
        .unwrap();
    match &slots.list()[0].state {
        SlotState::Saved(meta) => assert_eq!(meta.thumbnail.as_deref(), Some(&png[..])),
        other => panic!("{other:?}"),
    }
}

#[test]
fn bytes_measures_every_slot_with_its_metadata_and_copies() {
    let (mut slots, _) = slots(MemoryBackend::new());
    assert_eq!(slots.bytes(), 0);
    slots
        .save(Slot::Manual(1), &values(&[("a", &[7; 300])]), info(0, ""))
        .unwrap();
    slots
        .save(Slot::Manual(1), &values(&[("a", &[8; 300])]), info(0, ""))
        .unwrap();
    assert_eq!(slots.bytes(), slots.backend().bytes());
    assert!(
        slots.bytes() > 4 * 300,
        "two copies of base64 data, plus metadata"
    );
}

#[test]
#[should_panic(expected = "slot")]
fn a_slot_outside_the_counts_is_a_bug() {
    let (mut slots, _) = slots(MemoryBackend::new());
    let _ = slots.save(Slot::Manual(4), &values(&[]), info(0, ""));
}

#[test]
fn slots_over_the_web_budget_are_reported_and_still_saved() {
    use engine_platform::storage::slots::WEB_BUDGET;
    assert_eq!(WEB_BUDGET, 1_048_576, "1 MiB");
    let (mut slots, _) = slots(MemoryBackend::new());
    assert_eq!(slots.over_budget(WEB_BUDGET), None);
    let big = vec![7u8; 400_000];
    slots
        .save(Slot::Manual(1), &values(&[("world", &big)]), info(0, ""))
        .unwrap();
    assert_eq!(slots.over_budget(WEB_BUDGET), None, "one copy fits");
    slots
        .save(Slot::Manual(2), &values(&[("world", &big)]), info(0, ""))
        .unwrap();
    let bytes = slots.bytes();
    assert!(bytes > WEB_BUDGET, "{bytes}");
    assert_eq!(slots.over_budget(WEB_BUDGET), Some(bytes), "reported");
    assert!(
        slots.load(Slot::Manual(2)).values.contains_key("world"),
        "not refused"
    );
}
