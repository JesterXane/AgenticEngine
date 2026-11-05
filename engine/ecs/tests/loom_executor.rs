//! Loom checks of the deque and pool (`DECISIONS.md`, "ECS loom and GPU nodes"). Run them with `cargo
//! xtask loom-ecs`. Loom's docs say it can't model every reordering relaxed orderings allow
//! (<https://docs.rs/loom/0.7.2/loom/>), so the deque's orders rest on the paper's proof, and these
//! check its logic: each item is taken exactly once, and no worker is left asleep with work waiting.

#![cfg(loom)]

use engine_ecs::executor::Pool;
use engine_ecs::executor::deque::{Steal, Worker};
use loom::sync::Arc;
use loom::sync::atomic::{AtomicUsize, Ordering};
use loom::thread;

fn item(value: usize) -> *mut () {
    std::ptr::without_provenance_mut(value)
}

/// Keeps stealing until one comes back empty, recording what it took.
fn steal_all(stealer: &engine_ecs::executor::deque::Stealer, out: &mut Vec<usize>) {
    loop {
        match stealer.steal() {
            Steal::Success(found) => out.push(found.addr()),
            Steal::Abort => thread::yield_now(),
            Steal::Empty => return,
        }
    }
}

fn assert_each_once(mut seen: Vec<usize>, count: usize) {
    seen.sort_unstable();
    let wanted: Vec<usize> = (1..=count).collect();
    assert_eq!(seen, wanted);
}

#[test]
fn a_thief_and_the_owner_race_for_the_last_item() {
    loom::model(|| {
        let worker = Worker::new();
        let stealer = worker.stealer();
        worker.push(item(1));
        let thief = thread::spawn(move || {
            let mut out = Vec::new();
            steal_all(&stealer, &mut out);
            out
        });
        let mut seen = thief_join_after_pop(&worker, thief);
        seen.sort_unstable();
        assert_eq!(seen, [1]);
    });
}

fn thief_join_after_pop(worker: &Worker, thief: thread::JoinHandle<Vec<usize>>) -> Vec<usize> {
    let mine: Vec<usize> = worker.pop().map(|found| found.addr()).into_iter().collect();
    let mut seen = thief.join().unwrap();
    seen.extend(mine);
    seen
}

#[test]
fn two_thieves_take_each_item_once() {
    loom::model(|| {
        let worker = Worker::new();
        worker.push(item(1));
        worker.push(item(2));
        let thieves: Vec<_> = (0..2)
            .map(|_| {
                let stealer = worker.stealer();
                thread::spawn(move || {
                    let mut out = Vec::new();
                    steal_all(&stealer, &mut out);
                    out
                })
            })
            .collect();
        let mut seen = Vec::new();
        for thief in thieves {
            seen.extend(thief.join().unwrap());
        }
        assert_each_once(seen, 2);
    });
}

#[test]
fn pushing_pops_and_steals_interleave() {
    loom::model(|| {
        let worker = Worker::new();
        let stealer = worker.stealer();
        let thief = thread::spawn(move || {
            let mut out = Vec::new();
            steal_all(&stealer, &mut out);
            out
        });
        let mut seen = Vec::new();
        worker.push(item(1));
        worker.push(item(2));
        seen.extend(worker.pop().map(|found| found.addr()));
        worker.push(item(3));
        while let Some(found) = worker.pop() {
            seen.push(found.addr());
        }
        seen.extend(thief.join().unwrap());
        assert_each_once(seen, 3);
    });
}

#[test]
fn a_thief_survives_the_array_growing_under_it() {
    loom::model(|| {
        let worker = Worker::with_capacity(2);
        let stealer = worker.stealer();
        worker.push(item(1));
        worker.push(item(2));
        let thief = thread::spawn(move || {
            let mut out = Vec::new();
            steal_all(&stealer, &mut out);
            out
        });
        worker.push(item(3));
        let mut seen = Vec::new();
        while let Some(found) = worker.pop() {
            seen.push(found.addr());
        }
        seen.extend(thief.join().unwrap());
        assert_each_once(seen, 3);
    });
}

/// Checks a model with few enough preemptions to finish, on a thread with room for the pool's calls,
/// since loom's threads have small stacks unless asked. The docs say a bound of 2 or 3 catches most bugs.
fn check_pool(model: impl Fn() + Send + Sync + 'static) {
    let model = std::sync::Arc::new(model);
    let mut builder = loom::model::Builder::new();
    builder.preemption_bound = Some(3);
    builder.check(move || {
        let model = model.clone();
        thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || model())
            .unwrap()
            .join()
            .unwrap();
    });
}

#[test]
fn a_pool_runs_each_task_once_and_waits_for_them() {
    check_pool(|| {
        let pool = Pool::new(2);
        let count = Arc::new(AtomicUsize::new(0));
        let inner = count.clone();
        pool.parallel_for(2, &move |_| {
            inner.fetch_add(1, Ordering::Relaxed);
        });
        // This is unsynchronized but for the pool's waiting: it would miss a task the wait didn't cover.
        assert_eq!(count.load(Ordering::Relaxed), 2);
        drop(pool);
    });
}

#[test]
fn a_graph_runs_in_order() {
    check_pool(|| {
        let pool = Pool::new(2);
        let log = Arc::new(AtomicUsize::new(0));
        let inner = log.clone();
        pool.run_graph(&[vec![1], vec![]], &[0, 1], &move |index| {
            let seen = inner.fetch_add(1, Ordering::SeqCst);
            assert_eq!(seen, index, "the second node ran before the first");
        });
        assert_eq!(log.load(Ordering::SeqCst), 2);
        drop(pool);
    });
}

#[test]
fn work_published_while_a_worker_goes_to_sleep_still_runs() {
    check_pool(|| {
        let pool = Pool::new(2);
        pool.parallel_for(1, &|_| {});
        // A second job after the worker may have gone to sleep: it must either wake or be run by the
        // caller, and in neither case hang, which loom reports as a deadlock.
        pool.parallel_for(1, &|_| {});
        drop(pool);
    });
}

/// The caller helps run tasks, so most jobs finish even if a worker sleeps through them. Here, each task
/// waits for the other, so both need a worker: one left asleep shows up as a spin that never ends, which
/// loom stops at its limit on branches.
#[test]
fn a_sleeping_worker_is_woken_for_work_only_it_can_run() {
    check_pool(|| {
        let pool = Pool::new(2);
        let arrived = Arc::new(AtomicUsize::new(0));
        let inner = arrived.clone();
        pool.parallel_for(2, &move |_| {
            inner.fetch_add(1, Ordering::SeqCst);
            while inner.load(Ordering::SeqCst) < 2 {
                thread::yield_now();
            }
        });
        drop(pool);
    });
}
