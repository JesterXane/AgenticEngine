//! The storage stand-ins themselves.

use engine_platform::storage::Backend;
use engine_testkit::storage::{FailingBackend, MemoryBackend};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn memory_stores_and_loads_per_namespace() {
    let mut memory = MemoryBackend::new();
    assert_eq!(memory.load("a"), Ok(None));
    memory.store("a", "text").unwrap();
    assert_eq!(memory.load("a"), Ok(Some("text".into())));
    assert_eq!(memory.load("b"), Ok(None));
}

#[test]
fn memory_with_starts_with_one_save() {
    let mut memory = MemoryBackend::with("a", "saved");
    assert_eq!(memory.load("a"), Ok(Some("saved".into())));
}

#[test]
fn memory_sets_aside_with_the_next_free_number() {
    let mut memory = MemoryBackend::with("g", "bad1");
    assert_eq!(memory.set_aside("g"), Ok("g.corrupt-1.save".into()));
    assert_eq!(memory.load("g"), Ok(None));
    memory.store("g", "bad2").unwrap();
    assert_eq!(memory.set_aside("g"), Ok("g.corrupt-2.save".into()));
    assert_eq!(memory.set_aside["g.corrupt-1.save"], "bad1");
    assert_eq!(memory.set_aside["g.corrupt-2.save"], "bad2");
}

#[test]
fn failing_everything_fails_every_call() {
    let mut failing = FailingBackend::everything();
    assert!(failing.load("g").is_err());
    assert!(failing.store("g", "t").is_err());
    assert!(failing.set_aside("g").is_err());
}

#[test]
fn memory_lists_saved_namespaces_sorted_without_set_aside_ones() {
    let mut memory = MemoryBackend::new();
    assert_eq!(memory.list(), Ok(Vec::new()));
    memory.store("g.slot-2", "b").unwrap();
    memory.store("g.slot-1", "a").unwrap();
    memory.store("bad", "x").unwrap();
    memory.set_aside("bad").unwrap();
    assert_eq!(
        memory.list(),
        Ok(vec!["g.slot-1".to_string(), "g.slot-2".to_string()])
    );
}

#[test]
fn memory_removes_one_namespace_and_a_missing_one_is_fine() {
    let mut memory = MemoryBackend::new();
    memory.store("a", "1").unwrap();
    memory.store("b", "2").unwrap();
    assert_eq!(memory.remove("a"), Ok(()));
    assert_eq!(memory.load("a"), Ok(None));
    assert_eq!(memory.load("b"), Ok(Some("2".into())));
    assert_eq!(memory.remove("a"), Ok(()));
}

#[test]
fn memory_logs_its_writes_in_order() {
    let mut memory = MemoryBackend::new();
    memory.store("data", "1").unwrap();
    memory.store("meta", "2").unwrap();
    memory.remove("data").unwrap();
    assert_eq!(memory.writes, ["store data", "store meta", "remove data"]);
}

#[test]
fn failing_everything_also_fails_list_and_remove() {
    let mut failing = FailingBackend::everything();
    assert!(failing.list().is_err());
    assert!(failing.remove("g").is_err());
}

#[test]
fn failing_writes_lists_fine_but_cannot_remove() {
    let mut failing = FailingBackend::writes();
    assert_eq!(failing.list(), Ok(Vec::new()));
    assert!(failing.remove("g").is_err());
}

#[test]
fn failing_after_stores_lets_that_many_writes_through() {
    let mut failing = FailingBackend::after_stores(2);
    failing.store("a", "1").unwrap();
    failing.store("b", "2").unwrap();
    assert!(failing.store("c", "3").is_err());
    assert!(failing.store("a", "4").is_err());
    assert_eq!(failing.load("a"), Ok(Some("1".into())));
    assert_eq!(failing.load("c"), Ok(None));
}

#[test]
fn failing_writes_reads_fine_but_cannot_store() {
    let mut failing = FailingBackend::writes();
    assert_eq!(failing.load("g"), Ok(None));
    assert!(failing.store("g", "t").is_err());
}
