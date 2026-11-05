//! The check the web builds run gives one hash on any thread count, here as there.

use ecs_swarm::thread_check;
use engine_ecs::world::{Threads, World, WorldConfig};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn on(threads: u32) -> thread_check::ThreadCheck {
    let mut world = World::with_config(WorldConfig {
        threads: Threads::Exactly(threads),
        ..WorldConfig::default()
    })
    .unwrap();
    thread_check::fill(&mut world);
    thread_check::run(&mut world)
}

#[test]
fn one_hash_on_any_thread_count() {
    let one = on(1);
    assert_eq!(one.ran_on, 1);
    assert_eq!(one.hash, on(1).hash, "repeat runs match");
    #[cfg(not(target_arch = "wasm32"))]
    for threads in [2, 4, 8] {
        let found = on(threads);
        assert_eq!(found.hash, one.hash, "{threads} threads");
        assert!(
            found.ran_on >= 2,
            "{threads} threads ran on {}",
            found.ran_on
        );
    }
}
