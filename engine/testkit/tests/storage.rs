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
fn failing_writes_reads_fine_but_cannot_store() {
    let mut failing = FailingBackend::writes();
    assert_eq!(failing.load("g"), Ok(None));
    assert!(failing.store("g", "t").is_err());
}
