//! A work-stealing thread pool on std threads (`DECISIONS.md`, "ECS thread pool" and "ECS executor").
//!
//! Each worker has a [`Worker`] deque. Whoever calls in becomes worker 0 for the call, and helps run
//! tasks while it waits, so a pool of `n` spawns `n - 1` threads.
//!
//! Tasks are pointers into a job on the caller's stack, kept valid because a job's caller doesn't
//! return until its count of unfinished tasks reaches zero, even when a task panics.
//!
//! In a browser, threads are workers a page's script starts ([`set_thread_starter`]), and the main
//! thread is worker 0, which can't block (`DECISIONS.md`, "ECS on the web, step 8"): `Atomics.wait` throws
//! there. So this pool's locks spin on that target, only workers sleep, and a pool doesn't wait for its
//! threads when dropped. Rust's allocator spins too, by its source, `std/src/sys/alloc/wasm.rs`.

use super::deque::{Steal, Stealer, Worker};
use super::sync::{
    Arc, AtomicBool, AtomicU32, AtomicUsize, Condvar, Mutex, MutexGuard, relax, thread,
};
use std::any::Any;
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst};
use std::sync::atomic::{AtomicBool as StdAtomicBool, AtomicU64 as StdAtomicU64};

/// How many times an idle worker looks for work before it sleeps. With [`Backoff`], that's about 100 us
/// (my judgment, tuned by the scheduling benchmark): waking a sleeping thread costs more than a short
/// spin, but every look reads the cache lines busy workers are writing, which slows them down.
#[cfg(not(loom))]
const LOOKS_BEFORE_SLEEP: u32 = 40;
#[cfg(loom)]
const LOOKS_BEFORE_SLEEP: u32 = 1;

/// Waits longer each time nothing turns up, up to a limit.
#[derive(Default)]
struct Backoff(u32);

impl Backoff {
    #[inline]
    fn wait(&mut self) {
        // Loom only needs the one yield, which `relax` is there.
        #[cfg(not(loom))]
        for _ in 0..(1u32 << self.0.min(6)) {
            relax();
        }
        #[cfg(loom)]
        relax();
        self.0 += 1;
    }

    #[inline]
    fn reset(&mut self) {
        self.0 = 0;
    }
}

static NEXT_POOL: StdAtomicU64 = StdAtomicU64::new(1);

/// Takes a lock, in a way a browser's main thread can.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T>
where
    T: ?Sized,
{
    #[cfg(all(target_arch = "wasm32", target_feature = "atomics"))]
    loop {
        match mutex.try_lock() {
            Ok(guard) => return guard,
            Err(std::sync::TryLockError::Poisoned(poisoned)) => return poisoned.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => relax(),
        }
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "atomics")))]
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// [`Shared::generation`], on its own cache line, assumed to be 64 bytes.
#[repr(align(64))]
struct GenerationLine(AtomicUsize);

/// What every worker can reach.
struct Shared {
    id: u64,
    stealers: Vec<Stealer>,
    /// How many workers have begun, counting worker 0.
    started: AtomicUsize,
    /// Goes up each time work is published, so a worker about to sleep can tell it missed some. Workers
    /// write this while others read the fields above, so it gets its own cache line.
    generation: GenerationLine,
    sleepers: AtomicUsize,
    lock: Mutex<()>,
    wake: Condvar,
    stop: AtomicBool,
}

impl Shared {
    /// Wakes one sleeping worker for new work. A worker going to sleep registers before it checks
    /// `generation`, and this bumps `generation` before it checks `sleepers`, so with both sequentially
    /// consistent at least one of them sees the other.
    ///
    /// One is enough: a worker that steals from a deque with more in it wakes the next, so a small job
    /// wakes few, and waking is the costly part of a small job.
    fn notify(&self) {
        self.generation.0.fetch_add(1, SeqCst);
        if self.sleepers.load(SeqCst) > 0 {
            let _held = lock(&self.lock);
            self.wake.notify_one();
        }
    }

    /// Wakes every sleeping worker, to stop.
    fn notify_all(&self) {
        self.generation.0.fetch_add(1, SeqCst);
        let _held = lock(&self.lock);
        self.wake.notify_all();
    }
}

/// One worker's view, which lives on its thread's stack.
struct Local {
    worker: Worker,
    index: usize,
    shared: Arc<Shared>,
    /// Where the next steal starts looking, so thieves spread out.
    next_victim: Cell<usize>,
}

impl Local {
    /// Takes the next task: this worker's newest, or the oldest of another's.
    fn find_work(&self) -> Option<*const Task> {
        if let Some(item) = self.worker.pop() {
            return Some(item.cast_const().cast());
        }
        let count = self.shared.stealers.len();
        let start = self.next_victim.get();
        self.next_victim.set(start.wrapping_add(1));
        for offset in 0..count {
            let victim = (start + offset) % count;
            if victim == self.index {
                continue;
            }
            loop {
                let stealer = &self.shared.stealers[victim];
                match stealer.steal() {
                    Steal::Success(item) => {
                        if !stealer.looks_empty() {
                            self.shared.notify();
                        }
                        return Some(item.cast_const().cast());
                    }
                    Steal::Empty => break,
                    Steal::Abort => relax(),
                }
            }
        }
        None
    }

    fn push(&self, task: *const Task) {
        self.worker.push(task.cast_mut().cast());
    }
}

#[cfg(loom)]
loom::thread_local! {
    static CURRENT: Cell<*const Local> = Cell::new(std::ptr::null());
}
#[cfg(not(loom))]
std::thread_local! {
    static CURRENT: Cell<*const Local> = const { Cell::new(std::ptr::null()) };
}

/// Which worker of its pool this thread is, or 0 if it's in none, as whoever calls in becomes worker 0.
pub fn current_worker() -> u32 {
    let current = CURRENT.with(Cell::get);
    if current.is_null() {
        return 0;
    }
    // SAFETY: a non-null pointer is this thread's `Local`, on its stack below this call, set by `Current`,
    // which clears it before that `Local` goes away.
    unsafe { (*current).index as u32 }
}

/// Sets this thread's worker for a scope, and restores the last one even on a panic.
struct Current {
    previous: *const Local,
}

impl Current {
    fn set(local: *const Local) -> Current {
        Current {
            previous: CURRENT.with(|current| current.replace(local)),
        }
    }
}

impl Drop for Current {
    fn drop(&mut self) {
        CURRENT.with(|current| current.set(self.previous));
    }
}

/// Which tasks each task frees up, for [`Pool::run_graph`].
struct Graph<'a> {
    successors: &'a [Vec<u32>],
    waiting: Vec<AtomicU32>,
}

/// A group of tasks. It lives on its caller's stack until every task has finished.
struct Job<'a> {
    run: &'a (dyn Fn(usize) + Sync),
    graph: Option<Graph<'a>>,
    tasks: Cell<*const Task>,
    unfinished: AtomicUsize,
    failed: AtomicBool,
    panic: Mutex<Option<Box<dyn Any + Send>>>,
}

/// One task of a job. It stays where it is until the job has finished.
struct Task {
    job: *const Job<'static>,
    index: usize,
}

impl<'a> Job<'a> {
    fn new(count: usize, run: &'a (dyn Fn(usize) + Sync), graph: Option<Graph<'a>>) -> Job<'a> {
        Job {
            run,
            graph,
            tasks: Cell::new(std::ptr::null()),
            unfinished: AtomicUsize::new(count),
            failed: AtomicBool::new(false),
            panic: Mutex::new(None),
        }
    }

    /// Runs tasks, helping with any there are, until this job's have all finished, then passes on the
    /// first panic. Nothing touches the job's memory once its count reaches zero, so this returning is
    /// what makes it safe to free.
    fn wait(&self, local: &Local) {
        let mut backoff = Backoff::default();
        while self.unfinished.load(Acquire) != 0 {
            assert!(
                !WORKER_FAILED.load(Relaxed),
                "a worker thread failed, so its tasks will never finish"
            );
            match local.find_work() {
                Some(task) => {
                    execute(task, local);
                    backoff.reset();
                }
                None => backoff.wait(),
            }
        }
        let panic = lock(&self.panic).take();
        if let Some(payload) = panic {
            resume_unwind(payload);
        }
    }
}

/// Runs one task and marks it finished.
fn execute(task: *const Task, local: &Local) {
    // SAFETY: a task came off a deque exactly once, its job is still waiting for it, so the job and its
    // tasks are live until the count below reaches zero, and the deque's release pairs with this
    // thread's acquire, so their contents are visible.
    let (job, index) = unsafe { (&*(*task).job, (*task).index) };
    if !job.failed.load(Relaxed) {
        // A panic mustn't skip the count below, or the caller's stack would be freed under other tasks,
        // or it would wait forever. Later tasks are skipped once one has panicked.
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| (job.run)(index))) {
            job.failed.store(true, Relaxed);
            let mut slot = lock(&job.panic);
            slot.get_or_insert(payload);
        }
    }
    if let Some(graph) = &job.graph {
        let mut freed = false;
        for next in &graph.successors[index] {
            let next = *next as usize;
            if graph.waiting[next].fetch_sub(1, AcqRel) == 1 {
                // SAFETY: the job's tasks are live, as above, and `next` is below their count.
                local.push(unsafe { job.tasks.get().add(next) });
                freed = true;
            }
        }
        if freed {
            local.shared.notify();
        }
    }
    // After this, the job may be gone.
    job.unfinished.fetch_sub(1, Release);
}

/// A thread's loop: run tasks while there are any, and sleep when there haven't been for a while.
fn worker_loop(local: &Local) {
    let shared = &*local.shared;
    let mut idle = 0;
    let mut backoff = Backoff::default();
    loop {
        if let Some(task) = local.find_work() {
            execute(task, local);
            idle = 0;
            backoff.reset();
            continue;
        }
        if shared.stop.load(Acquire) {
            return;
        }
        idle += 1;
        if idle < LOOKS_BEFORE_SLEEP {
            backoff.wait();
            continue;
        }
        idle = 0;
        backoff.reset();
        // Read this before the last look for work, so work published after that look changes it.
        let seen = shared.generation.0.load(SeqCst);
        if let Some(task) = local.find_work() {
            execute(task, local);
            continue;
        }
        let mut held = lock(&shared.lock);
        shared.sleepers.fetch_add(1, SeqCst);
        if shared.generation.0.load(SeqCst) == seen && !shared.stop.load(SeqCst) {
            held = shared.wake.wait(held).unwrap_or_else(|e| e.into_inner());
        }
        shared.sleepers.fetch_sub(1, SeqCst);
        drop(held);
    }
}

/// One worker thread's whole life.
fn run_worker(worker: Worker, index: usize, shared: Arc<Shared>) {
    shared.started.fetch_add(1, Release);
    let local = Local {
        worker,
        index,
        shared,
        next_victim: Cell::new(index + 1),
    };
    let _current = Current::set(&local);
    worker_loop(&local);
}

/// A worker thread's body, for something else to start and run: in a browser, a page's script. It
/// crosses into script as a number.
pub struct ThreadTask(Box<dyn FnOnce() + Send>);

impl std::fmt::Debug for ThreadTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThreadTask").finish_non_exhaustive()
    }
}

impl ThreadTask {
    /// Runs the worker until its pool is dropped.
    pub fn run(self) {
        (self.0)();
    }

    /// The task as a number, to carry to another thread.
    pub fn into_raw(self) -> usize {
        Box::into_raw(Box::new(self)).expose_provenance()
    }

    /// The task back from a number.
    ///
    /// # Safety
    ///
    /// `raw` came from [`ThreadTask::into_raw`], and this is the one time it's taken back.
    pub unsafe fn from_raw(raw: usize) -> ThreadTask {
        // SAFETY: the caller's promise: this is the box `into_raw` made, whose address it exposed.
        *unsafe { Box::from_raw(std::ptr::with_exposed_provenance_mut::<ThreadTask>(raw)) }
    }
}

/// Set when a worker has died mid-task, which only a target where panics abort can do.
static WORKER_FAILED: StdAtomicBool = StdAtomicBool::new(false);

/// Says a worker thread has died, so whoever is waiting on its tasks panics instead of spinning forever.
/// Panics abort on the web, which a pool can't catch, and a browser's main thread can't take a message
/// while it waits, so a worker's script calls this through the shared memory. There's no recovering, so
/// it holds for the rest of the process.
pub fn mark_worker_failed() {
    WORKER_FAILED.store(true, Relaxed);
}

/// Starts a thread running a task, some other way than `std::thread`.
pub type ThreadStarter = fn(ThreadTask);

#[cfg(not(loom))]
static STARTER: std::sync::OnceLock<(ThreadStarter, u32)> = std::sync::OnceLock::new();

/// Tells this process how to start threads where `std::thread` can't, with how many a world on
/// `Threads::PerCore` gets. A browser's host calls this once, before it makes a world. Later calls change
/// nothing.
#[cfg(not(loom))]
pub fn set_thread_starter(start: ThreadStarter, per_core: u32) {
    let _ = STARTER.set((start, per_core.max(1)));
}

/// How many threads [`set_thread_starter`] gave `Threads::PerCore`, if it was called.
#[cfg(not(loom))]
pub(crate) fn thread_starter_count() -> Option<u32> {
    STARTER.get().map(|(_, count)| *count)
}

/// A pool of `threads` workers, counting whoever calls in.
pub struct Pool {
    shared: Arc<Shared>,
    threads: usize,
    /// Worker 0's deque, between calls.
    caller: Mutex<Option<Worker>>,
    handles: Mutex<Vec<thread::JoinHandle<()>>>,
}

impl std::fmt::Debug for Pool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("threads", &self.threads)
            .finish_non_exhaustive()
    }
}

impl Pool {
    /// Starts `threads - 1` threads, with the starter set by [`set_thread_starter`] if there is one.
    /// Panics below two: one thread needs no pool.
    pub fn new(threads: usize) -> Pool {
        #[cfg(not(loom))]
        if let Some((start, _)) = STARTER.get() {
            return Pool::started_with(threads, Some(*start));
        }
        Pool::started_with(threads, None)
    }

    /// Starts `threads - 1` threads with `start`, and doesn't wait for them when dropped, since a browser's
    /// main thread can't block.
    pub fn with_starter(threads: usize, start: ThreadStarter) -> Pool {
        Pool::started_with(threads, Some(start))
    }

    fn started_with(threads: usize, starter: Option<ThreadStarter>) -> Pool {
        assert!(threads >= 2, "a pool has at least two workers");
        let workers: Vec<Worker> = (0..threads).map(|_| Worker::new()).collect();
        let shared = Arc::new(Shared {
            id: NEXT_POOL.fetch_add(1, Relaxed),
            stealers: workers.iter().map(Worker::stealer).collect(),
            started: AtomicUsize::new(1),
            generation: GenerationLine(AtomicUsize::new(0)),
            sleepers: AtomicUsize::new(0),
            lock: Mutex::new(()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        // Loom lets a SeqCst load return an older store unless both stores are SeqCst, and an atomic's
        // initial value isn't, so it would report lost wakeups that can't happen. These stores change
        // nothing else (loom 0.7.2, `src/rt/atomic.rs`, `match_load_to_stores`).
        #[cfg(loom)]
        {
            shared.generation.0.store(0, SeqCst);
            shared.sleepers.store(0, SeqCst);
            shared.stop.store(false, SeqCst);
        }
        let mut workers = workers.into_iter();
        let caller = workers.next().expect("at least two workers");
        let mut handles = Vec::with_capacity(threads - 1);
        for (offset, worker) in workers.enumerate() {
            let shared = shared.clone();
            let body = move || run_worker(worker, offset + 1, shared);
            match starter {
                Some(start) => start(ThreadTask(Box::new(body))),
                None => {
                    let builder = thread::Builder::new().name(format!("ecs-worker-{}", offset + 1));
                    // Loom's threads have small stacks unless asked, and a worker's calls overflow them.
                    #[cfg(loom)]
                    let builder = builder.stack_size(1 << 20);
                    let handle = builder.spawn(body);
                    handles.push(handle.expect("the system can start a thread"));
                }
            }
        }
        Pool {
            shared,
            threads,
            caller: Mutex::new(Some(caller)),
            handles: Mutex::new(handles),
        }
    }

    /// How many workers have begun, counting whoever calls in. A browser's workers start once its
    /// event loop has run, and work runs on those there are until then.
    pub fn started(&self) -> usize {
        self.shared.started.load(Acquire)
    }

    /// How many workers this pool has, counting whoever calls in.
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Runs `body` as a worker of this pool: the worker this thread already is, or worker 0.
    fn enter<R>(&self, body: impl FnOnce(&Local) -> R) -> R {
        let current = CURRENT.with(Cell::get);
        if !current.is_null() {
            // SAFETY: a non-null pointer is this thread's `Local`, on its stack below this call, set by
            // `Current`, which clears it before that `Local` goes away.
            let local = unsafe { &*current };
            if local.shared.id == self.shared.id {
                return body(local);
            }
        }
        let worker = lock(&self.caller)
            .take()
            .expect("only one thread calls in to a pool at a time, which `&mut World` makes so");
        /// Hands worker 0's deque back, even on a panic.
        struct Leave<'a> {
            pool: &'a Pool,
            local: Option<Local>,
        }
        impl Drop for Leave<'_> {
            fn drop(&mut self) {
                let local = self.local.take().expect("set until now");
                *lock(&self.pool.caller) = Some(local.worker);
            }
        }
        let leave = Leave {
            pool: self,
            local: Some(Local {
                worker,
                index: 0,
                shared: self.shared.clone(),
                next_victim: Cell::new(1),
            }),
        };
        let local = leave.local.as_ref().expect("just set");
        let _current = Current::set(local);
        body(local)
    }

    /// Runs `run(i)` for each `i` below `count`, across the workers, and returns when all are done. If
    /// any panics, the rest not yet started are skipped and the first panic carries on from here.
    pub fn parallel_for(&self, count: usize, run: &(dyn Fn(usize) + Sync)) {
        if count == 0 {
            return;
        }
        self.enter(|local| {
            let job = Job::new(count, run, None);
            let tasks = make_tasks(&job, count);
            // Backward, so this worker's own pops run them in order.
            for index in (0..count).rev() {
                local.push(&tasks[index]);
            }
            local.shared.notify();
            job.wait(local);
        });
    }

    /// Runs `run(i)` for each node, each after the nodes it waits for: `waiting[i]` of them, the ones
    /// whose `successors` list `i`. The nodes and edges must form no cycle.
    pub fn run_graph(
        &self,
        successors: &[Vec<u32>],
        waiting: &[u32],
        run: &(dyn Fn(usize) + Sync),
    ) {
        let count = successors.len();
        if count == 0 {
            return;
        }
        self.enter(|local| {
            let graph = Graph {
                successors,
                waiting: waiting.iter().map(|n| AtomicU32::new(*n)).collect(),
            };
            let job = Job::new(count, run, Some(graph));
            let tasks = make_tasks(&job, count);
            for index in (0..count).rev() {
                if waiting[index] == 0 {
                    local.push(&tasks[index]);
                }
            }
            local.shared.notify();
            job.wait(local);
        });
    }
}

/// A job's tasks, recorded in the job. They and the job stay put until the job has finished.
fn make_tasks(job: &Job<'_>, count: usize) -> Vec<Task> {
    let pointer = std::ptr::from_ref(job).cast::<Job<'static>>();
    let tasks: Vec<Task> = (0..count)
        .map(|index| Task {
            job: pointer,
            index,
        })
        .collect();
    job.tasks.set(tasks.as_ptr());
    tasks
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.stop.store(true, SeqCst);
        self.shared.notify_all();
        let handles = std::mem::take(&mut *lock(&self.handles));
        for handle in handles {
            // A worker catches its tasks' panics, so this has nothing to pass on.
            let _ = handle.join();
        }
    }
}

/// A value one task at a time reaches mutably, through a shared reference, for handing out to a
/// [`Pool`]'s tasks. It's `Sync` for any `Send` value, as a lock is, and has no lock.
#[derive(Debug)]
pub struct TaskCell<T>(std::cell::UnsafeCell<T>);

// SAFETY: only `exclusive` reaches the value through a shared reference, and its callers give each cell
// to one task at a time, so the value only moves between threads, as `Send` allows.
unsafe impl<T: Send> Sync for TaskCell<T> {}

impl<T> TaskCell<T> {
    pub fn new(value: T) -> TaskCell<T> {
        TaskCell(std::cell::UnsafeCell::new(value))
    }

    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }

    /// The value, to change.
    ///
    /// Safe to call only from within the crate, whose callers keep this condition: one task at a time
    /// holds the result. A graph or `parallel_for` runs each index once, so a cell per index is enough.
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub(crate) fn exclusive(&self) -> &mut T {
        // SAFETY: the condition above.
        unsafe { &mut *self.0.get() }
    }
}
