//! The deque and thread pool (`DECISIONS.md`, "ECS thread pool" and "ECS executor"). These use real
//! threads, so they don't run on Wasm yet (step 8).

#![cfg(all(not(target_arch = "wasm32"), not(loom)))]

use engine_ecs::executor::Pool;
use engine_ecs::executor::deque::{Steal, Worker};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

/// A size for stress loops: smaller under Miri, which is much slower.
const fn sized(native: usize, miri: usize) -> usize {
    if cfg!(miri) { miri } else { native }
}

fn item(value: usize) -> *mut () {
    std::ptr::without_provenance_mut(value)
}

// --- The deque

#[test]
fn the_owner_takes_newest_first_and_a_thief_oldest_first() {
    let worker = Worker::new();
    let stealer = worker.stealer();
    for value in 1..=4 {
        worker.push(item(value));
    }
    assert_eq!(stealer.steal(), Steal::Success(item(1)));
    assert_eq!(worker.pop(), Some(item(4)));
    assert_eq!(stealer.steal(), Steal::Success(item(2)));
    assert_eq!(worker.pop(), Some(item(3)));
    assert_eq!(worker.pop(), None);
    assert_eq!(stealer.steal(), Steal::Empty);
}

#[test]
fn an_empty_deque_stays_usable() {
    let worker = Worker::new();
    let stealer = worker.stealer();
    assert_eq!(worker.pop(), None);
    assert_eq!(worker.pop(), None);
    assert_eq!(stealer.steal(), Steal::Empty);
    worker.push(item(7));
    assert_eq!(worker.pop(), Some(item(7)));
    assert_eq!(worker.pop(), None);
}

#[test]
fn a_full_deque_grows_and_keeps_its_items() {
    let worker = Worker::with_capacity(2);
    let stealer = worker.stealer();
    for value in 1..=100 {
        worker.push(item(value));
    }
    for value in 1..=50 {
        assert_eq!(stealer.steal(), Steal::Success(item(value)));
    }
    for value in (51..=100).rev() {
        assert_eq!(worker.pop(), Some(item(value)));
    }
}

#[test]
fn indices_wrap_around_the_array() {
    let worker = Worker::with_capacity(4);
    let stealer = worker.stealer();
    for value in 1..=1000 {
        worker.push(item(value));
        assert_eq!(stealer.steal(), Steal::Success(item(value)));
    }
}

#[test]
fn a_stealer_outlives_its_worker() {
    let worker = Worker::with_capacity(2);
    let stealer = worker.stealer();
    for value in 1..=5 {
        worker.push(item(value));
    }
    drop(worker);
    for value in 1..=5 {
        assert_eq!(stealer.steal(), Steal::Success(item(value)));
    }
    assert_eq!(stealer.steal(), Steal::Empty);
}

#[test]
fn every_item_is_taken_exactly_once_under_contention() {
    let total = sized(400_000, 800);
    let thieves = sized(7, 3);
    let worker = Worker::with_capacity(2);
    let done = AtomicBool::new(false);
    let mut seen: Vec<usize> = thread::scope(|scope| {
        let handles: Vec<_> = (0..thieves)
            .map(|_| {
                let stealer = worker.stealer();
                let done = &done;
                scope.spawn(move || {
                    let mut taken = Vec::new();
                    loop {
                        match stealer.steal() {
                            Steal::Success(found) => taken.push(found.addr()),
                            Steal::Abort => {}
                            Steal::Empty if done.load(Ordering::Acquire) => return taken,
                            Steal::Empty => thread::yield_now(),
                        }
                    }
                })
            })
            .collect();
        let mut taken = Vec::new();
        for value in 1..=total {
            worker.push(item(value));
            // Pop some back, so the owner races thieves throughout, including for last items.
            if value % 3 == 0
                && let Some(found) = worker.pop()
            {
                taken.push(found.addr());
            }
        }
        while let Some(found) = worker.pop() {
            taken.push(found.addr());
        }
        done.store(true, Ordering::Release);
        for handle in handles {
            taken.extend(handle.join().unwrap());
        }
        taken
    });
    seen.sort_unstable();
    let wanted: Vec<usize> = (1..=total).collect();
    assert!(seen == wanted, "{} items came back of {total}", seen.len());
}

// --- The pool

#[test]
fn each_index_runs_once() {
    for threads in [2, 3, 4, 8] {
        let pool = Pool::new(threads);
        let count = sized(1000, 40);
        let runs: Vec<AtomicUsize> = (0..count).map(|_| AtomicUsize::new(0)).collect();
        pool.parallel_for(count, &|index| {
            runs[index].fetch_add(1, Ordering::Relaxed);
        });
        assert!(runs.iter().all(|run| run.load(Ordering::Relaxed) == 1));
    }
}

#[test]
fn zero_tasks_is_nothing() {
    Pool::new(2).parallel_for(0, &|_| panic!("no tasks"));
    Pool::new(2).run_graph(&[], &[], &|_| panic!("no tasks"));
}

#[test]
fn a_pool_is_reusable_many_times() {
    let pool = Pool::new(4);
    let total = AtomicUsize::new(0);
    for _ in 0..sized(2000, 20) {
        pool.parallel_for(8, &|_| {
            total.fetch_add(1, Ordering::Relaxed);
        });
    }
    assert_eq!(total.load(Ordering::Relaxed), sized(2000, 20) * 8);
}

/// Runs tasks that wait until a thread other than this one has run one of them. A worker left asleep
/// fails this, at the time limit. It doesn't ask for that within any short time: in a new process, Windows
/// was measured taking up to 50 ms to start a thread.
fn wait_for_another_thread(pool: &Pool) {
    let caller = thread::current().id();
    let another = AtomicBool::new(false);
    pool.parallel_for(32, &|_| {
        if thread::current().id() != caller {
            another.store(true, Ordering::SeqCst);
        }
        let start = std::time::Instant::now();
        while !another.load(Ordering::SeqCst) {
            assert!(
                start.elapsed().as_secs() < 30,
                "no other thread ever took a task"
            );
            thread::sleep(std::time::Duration::from_millis(1));
        }
    });
    assert!(another.load(Ordering::SeqCst));
}

#[test]
fn work_spreads_across_threads() {
    wait_for_another_thread(&Pool::new(4));
}

#[test]
fn a_pool_runs_tasks_at_once_for_real() {
    let pool = Pool::new(2);
    let arrived = AtomicUsize::new(0);
    pool.parallel_for(2, &|_| {
        arrived.fetch_add(1, Ordering::SeqCst);
        let start = std::time::Instant::now();
        while arrived.load(Ordering::SeqCst) < 2 {
            assert!(
                start.elapsed().as_secs() < 30,
                "the other task never ran alongside"
            );
            thread::yield_now();
        }
    });
}

#[test]
fn tasks_can_start_more_tasks() {
    let pool = Pool::new(4);
    let total = AtomicUsize::new(0);
    pool.parallel_for(8, &|_| {
        pool.parallel_for(8, &|_| {
            total.fetch_add(1, Ordering::Relaxed);
        });
    });
    assert_eq!(total.load(Ordering::Relaxed), 64);
}

#[test]
fn a_panic_reaches_the_caller_after_the_others_finish() {
    let pool = Pool::new(4);
    let running = AtomicUsize::new(0);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pool.parallel_for(64, &|index| {
            running.fetch_add(1, Ordering::SeqCst);
            if index == 3 {
                panic!("task three failed");
            }
            running.fetch_sub(1, Ordering::SeqCst);
        });
    }));
    let payload = caught.expect_err("the panic comes back");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"task three failed"));
    assert_eq!(
        running.load(Ordering::SeqCst),
        1,
        "only the panicking task is mid-way"
    );

    // The pool still works.
    let total = AtomicUsize::new(0);
    pool.parallel_for(8, &|_| {
        total.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(total.load(Ordering::Relaxed), 8);
}

#[test]
fn dropping_a_pool_stops_its_threads() {
    for threads in [2, 8] {
        let pool = Pool::new(threads);
        pool.parallel_for(4, &|_| {});
        drop(pool);
        // A pool that was never used stops too.
        drop(Pool::new(threads));
    }
}

#[test]
fn a_sleeping_pool_wakes_for_more_work() {
    let pool = Pool::new(4);
    for _ in 0..sized(5, 2) {
        pool.parallel_for(8, &|_| {});
        // Long enough for the workers to run out of spins and sleep.
        thread::sleep(std::time::Duration::from_millis(20));
    }
    wait_for_another_thread(&pool);
}

#[test]
fn another_thread_can_call_in_between_calls() {
    let pool = Pool::new(2);
    let total = AtomicUsize::new(0);
    pool.parallel_for(4, &|_| {
        total.fetch_add(1, Ordering::Relaxed);
    });
    thread::scope(|scope| {
        scope.spawn(|| {
            pool.parallel_for(4, &|_| {
                total.fetch_add(1, Ordering::Relaxed);
            });
        });
    });
    assert_eq!(total.load(Ordering::Relaxed), 8);
}

#[test]
fn a_worker_of_one_pool_can_call_in_to_another() {
    let outer = Pool::new(2);
    let inner = Pool::new(2);
    let total = AtomicUsize::new(0);
    inner.parallel_for(1, &|_| {});
    outer.parallel_for(1, &|_| {
        inner.parallel_for(4, &|_| {
            total.fetch_add(1, Ordering::Relaxed);
        });
    });
    assert_eq!(total.load(Ordering::Relaxed), 4);
}

// --- Graphs

/// Records the order things ran in.
fn order_of(pool: &Pool, successors: &[Vec<u32>], waiting: &[u32]) -> Vec<usize> {
    let order = Mutex::new(Vec::new());
    pool.run_graph(successors, waiting, &|index| {
        order.lock().unwrap().push(index);
    });
    order.into_inner().unwrap()
}

#[test]
fn a_graph_runs_each_node_after_what_it_waits_for() {
    // 0 -> 1 -> 3, 0 -> 2 -> 3, 4 alone.
    let successors = vec![vec![1, 2], vec![3], vec![3], vec![], vec![]];
    let waiting = [0, 1, 1, 2, 0];
    for threads in [2, 4] {
        let pool = Pool::new(threads);
        for _ in 0..sized(500, 10) {
            let order = order_of(&pool, &successors, &waiting);
            assert_eq!(order.len(), 5);
            let place = |node: usize| order.iter().position(|n| *n == node).unwrap();
            assert!(place(0) < place(1) && place(0) < place(2));
            assert!(place(1) < place(3) && place(2) < place(3));
        }
    }
}

#[test]
fn a_chain_runs_strictly_in_order() {
    let count = 64;
    let successors: Vec<Vec<u32>> = (0..count)
        .map(|i| {
            if i + 1 < count {
                vec![i as u32 + 1]
            } else {
                vec![]
            }
        })
        .collect();
    let mut waiting = vec![1; count];
    waiting[0] = 0;
    let pool = Pool::new(4);
    let order = order_of(&pool, &successors, &waiting);
    assert_eq!(order, (0..count).collect::<Vec<_>>());
}

#[test]
fn a_panic_in_a_graph_comes_back_and_skips_what_follows() {
    let pool = Pool::new(2);
    let ran = AtomicUsize::new(0);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pool.run_graph(&[vec![1], vec![]], &[0, 1], &|index| {
            if index == 0 {
                panic!("first node failed");
            }
            ran.fetch_add(1, Ordering::SeqCst);
        });
    }));
    assert!(caught.is_err());
    assert_eq!(
        ran.load(Ordering::SeqCst),
        0,
        "what follows a panic doesn't run"
    );
}
