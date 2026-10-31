//! Event queues inside a step, and capped outboxes the host drains.

use engine_core::events::{Events, Outbox};
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn every_receiver_sees_every_event_in_send_order() {
    let mut hits = Events::new();
    assert!(hits.is_empty());
    hits.send(3u32);
    hits.send(1);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits.iter().copied().collect::<Vec<_>>(), [3, 1]);
    assert_eq!(
        hits.iter().copied().collect::<Vec<_>>(),
        [3, 1],
        "reading doesn't consume"
    );
    hits.clear();
    assert!(hits.is_empty());
}

#[test]
fn queues_hash_their_events() {
    let mut a = Events::new();
    a.send(1u32);
    let mut b = Events::new();
    b.send(2u32);
    assert_ne!(state_hash(&a), state_hash(&b));
}

#[test]
fn an_outbox_keeps_the_latest_events_up_to_its_cap() {
    let mut sounds = Outbox::new(3);
    for i in 0..5u32 {
        sounds.send(i);
    }
    assert_eq!(sounds.len(), 3);
    assert_eq!(sounds.drain(), [2, 3, 4], "the oldest are dropped");
    assert!(sounds.is_empty());
    assert_eq!(sounds.drain(), Vec::<u32>::new());
    sounds.send(9);
    assert_eq!(sounds.drain(), [9]);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[should_panic(expected = "cap")]
fn an_outbox_needs_room_for_one_event() {
    Outbox::<u32>::new(0);
}
