//! Threads for a threaded web build (`DECISIONS.md`, "ECS on the web, step 8"): the ECS's workers are
//! browser workers, which only script can make. `web/ecs-worker.js` and `web/ecs-loader.js` beside this
//! crate are the page's half, and `cargo xtask web-ecs` copies them next to a game's page.
//!
//! On every other build, [`install`] does nothing, and a world there stays on what it has.

/// Lets worlds made after this use browser workers, if this is a threaded web build, returning whether
/// it is. On any web build, it gives the ECS's profiler `performance.now`, since `std::time::Instant`
/// isn't there. Call it before making a world.
pub fn install() -> bool {
    #[cfg(target_arch = "wasm32")]
    engine_ecs::profile::set_clock(web_clock::now_ms);
    #[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
    {
        threaded::install();
        true
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
    {
        false
    }
}

#[cfg(target_arch = "wasm32")]
mod web_clock {
    use wasm_bindgen::prelude::*;

    // `performance` is there on a page and in a worker alike. `now` alone counts from when each of those
    // began, so adding `timeOrigin` is what makes one thread's time comparable with another's.
    #[wasm_bindgen(
        inline_js = "export function ecs_now_ms() { return performance.timeOrigin + performance.now(); }"
    )]
    extern "C" {
        fn ecs_now_ms() -> f64;
    }

    pub fn now_ms() -> f64 {
        ecs_now_ms()
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
mod threaded {
    use engine_ecs::executor::{ThreadTask, set_thread_starter};
    use wasm_bindgen::prelude::*;

    /// The most workers `Threads::PerCore` gets here. Each has its own stack in the shared memory,
    /// which has a fixed maximum (my judgment).
    const MOST_THREADS: u32 = 16;

    #[wasm_bindgen(inline_js = r#"
        export function ecs_start_worker(module, memory, task) {
            const worker = new Worker(new URL('ecs-worker.js', document.baseURI), { type: 'module' });
            const note = (what) => { globalThis.__ecsWorkerError ??= String(what); };
            worker.onerror = (event) => note(event.message);
            worker.onmessageerror = () => note('a worker could not read its message');
            worker.onmessage = ({ data }) => note(data);
            worker.postMessage({ bundle: globalThis.__ecsBundle, module, memory, task });
        }
        export function ecs_core_count() {
            return navigator.hardwareConcurrency || 1;
        }
    "#)]
    extern "C" {
        fn ecs_start_worker(module: JsValue, memory: JsValue, task: f64);
        fn ecs_core_count() -> f64;
    }

    fn start(task: ThreadTask) {
        ecs_start_worker(
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            task.into_raw() as f64,
        );
    }

    pub fn install() {
        set_thread_starter(start, (ecs_core_count() as u32).clamp(1, MOST_THREADS));
    }

    /// What a worker's script calls, with the number [`start`] gave it. It runs until the world's pool
    /// is dropped.
    #[wasm_bindgen]
    pub fn ecs_worker_entry(task: f64) {
        // SAFETY: the number came from `ThreadTask::into_raw` in `start`, and the worker script calls
        // this once with what it was sent.
        unsafe { ThreadTask::from_raw(task as usize) }.run();
    }

    /// What a worker's script calls if it fails, which panics the main thread's wait rather than leaving
    /// it spinning on a task that will never finish.
    #[wasm_bindgen]
    pub fn ecs_worker_failed() {
        engine_ecs::executor::mark_worker_failed();
    }
}
