//! What Swarm's web page calls (`examples/ecs-swarm/web/index.html`).

use crate::host::SwarmGame;
use crate::thread_check;
use engine_ecs::world::World;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    /// The check's world, kept between `prepare_check` and `run_check` so its workers can start.
    static CHECK: RefCell<Option<World>> = const { RefCell::new(None) };
}

/// Starts the swarm in this page's window.
#[wasm_bindgen]
pub fn start_swarm() {
    engine_host::web_threads::install();
    if let Err(error) = engine_host::run(SwarmGame::default()) {
        wasm_bindgen::throw_str(&error);
    }
}

/// Makes the check's world and starts its threads, returning how many it has. They begin once the page's
/// event loop runs.
#[wasm_bindgen]
pub fn prepare_check() -> u32 {
    engine_host::web_threads::install();
    let mut world = World::new();
    thread_check::fill(&mut world);
    let threads = world.start_threads();
    CHECK.with(|check| *check.borrow_mut() = Some(world));
    threads
}

/// How many of the check's threads have begun, counting this one.
#[wasm_bindgen]
pub fn check_threads_started() -> u32 {
    CHECK.with(|check| check.borrow().as_ref().map_or(0, World::threads_started))
}

/// Runs the check, as `<hash>,<threads that ran a chunk>`.
#[wasm_bindgen]
pub fn run_check() -> String {
    CHECK.with(|check| {
        let mut check = check.borrow_mut();
        let world = check.as_mut().expect("`prepare_check` comes first");
        let found = thread_check::run(world);
        format!("{},{}", found.hash, found.ran_on)
    })
}

/// Panics on a worker in the check's world, to test that the main thread stops waiting for it.
#[wasm_bindgen]
pub fn run_worker_panic() {
    CHECK.with(|check| {
        let mut check = check.borrow_mut();
        let world = check.as_mut().expect("`prepare_check` comes first");
        thread_check::panic_on_a_worker(world);
    });
}
