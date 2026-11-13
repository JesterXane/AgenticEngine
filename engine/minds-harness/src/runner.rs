//! The runner: plays a batch of runs of one world, each from its own seed, for a number of
//! game-days, and reads each run at its start and after every day.
//!
//! - **A run's entropy is a fixed stream from a seed,** and the seeds are drawn from the source
//!   the caller passes in. With the operating system's entropy as that source no two batches are
//!   alike, as in a shipped build; with a fixed one a batch can be played again, which is what
//!   the tests do. Either way a run's record carries its seed, so one run of interest can be
//!   played again by itself.
//! - **Threads change nothing but the time it takes.** Every seed is drawn before any run starts,
//!   and a run never shares anything with another, so a batch is the same on one thread or many.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};

use engine_minds::entropy::{EntropyError, EntropySource, FixedEntropy};

/// What the harness plays: one world, a game-day at a time. How long a game-day is, and what
/// happens in one, is the world's own business.
pub trait Playthrough {
    /// Plays one game-day.
    fn play_day(&mut self);
}

/// How many runs a batch plays, for how long, and on how many threads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchPlan {
    /// How many runs.
    pub runs: u32,
    /// How many game-days each run plays.
    pub days: u32,
    /// How many threads play them: at least one. More than there are runs is the same as one
    /// each. On the web a batch plays on the one thread there is.
    pub threads: u32,
}

/// One run of a batch: what was read of it at its start and after each day.
#[derive(Clone, Debug, PartialEq)]
pub struct RunRecord<R> {
    /// The run's number in its batch, from 0.
    pub run: u32,
    /// The seed its entropy started from. The same world started from it plays the same run.
    pub seed: u64,
    /// What was read: `days[0]` at the start, `days[n]` after the nth day.
    pub days: Vec<R>,
}

/// Why a batch wasn't played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchError {
    /// The plan asked for no threads.
    NoThreads,
    /// The source gave no seeds.
    Entropy(EntropyError),
}

impl fmt::Display for BatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BatchError::NoThreads => write!(f, "a batch needs at least one thread to play on"),
            BatchError::Entropy(error) => write!(f, "no seeds for the batch's runs: {error}"),
        }
    }
}

impl std::error::Error for BatchError {}

/// How many threads this machine can run at once, and 1 where that can't be told (the web).
pub fn machine_threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |threads| threads.get() as u32)
}

/// A seed for each of `runs` runs, drawn from `source` in run order.
pub fn draw_seeds(source: &mut dyn EntropySource, runs: u32) -> Result<Vec<u64>, EntropyError> {
    (0..runs)
        .map(|_| {
            let mut word = [0; 8];
            source.fill(&mut word)?;
            Ok(u64::from_le_bytes(word))
        })
        .collect()
}

/// Plays one run from its seed.
fn play_run<P: Playthrough, R>(
    run: u32,
    seed: u64,
    days: u32,
    start: &impl Fn(u32, FixedEntropy) -> P,
    read: &impl Fn(&P, u32) -> R,
) -> RunRecord<R> {
    let mut world = start(run, FixedEntropy::new(seed));
    let mut readings = Vec::with_capacity(days as usize + 1);
    readings.push(read(&world, 0));
    for day in 1..=days {
        world.play_day();
        readings.push(read(&world, day));
    }
    RunRecord {
        run,
        seed,
        days: readings,
    }
}

/// Plays a batch.
///
/// - `source` gives each run's seed; it is asked for all of them before any run starts.
/// - `start(run, entropy)` makes run number `run`'s world from its entropy.
/// - `read(world, day)` is called at the start (day 0) and after each day played.
///
/// The records come back in run order, the same whatever the plan's threads.
pub fn play_batch<P, R, S, D>(
    plan: BatchPlan,
    source: &mut dyn EntropySource,
    start: S,
    read: D,
) -> Result<Vec<RunRecord<R>>, BatchError>
where
    P: Playthrough,
    R: Send,
    S: Fn(u32, FixedEntropy) -> P + Sync,
    D: Fn(&P, u32) -> R + Sync,
{
    if plan.threads == 0 {
        return Err(BatchError::NoThreads);
    }
    let seeds = draw_seeds(source, plan.runs).map_err(BatchError::Entropy)?;
    let threads = plan.threads.min(plan.runs);
    // The web has one thread, and asking it for another fails.
    if threads <= 1 || cfg!(target_arch = "wasm32") {
        return Ok(seeds
            .iter()
            .zip(0..)
            .map(|(&seed, run)| play_run(run, seed, plan.days, &start, &read))
            .collect());
    }
    // Each thread takes the next run nobody has, until there are none.
    let next = AtomicU32::new(0);
    let mut records: Vec<RunRecord<R>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut played = Vec::new();
                    loop {
                        let run = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&seed) = seeds.get(run as usize) else {
                            break;
                        };
                        played.push(play_run(run, seed, plan.days, &start, &read));
                    }
                    played
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                // A run that panicked takes the batch with it, as it would on one thread.
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    records.sort_by_key(|record| record.run);
    Ok(records)
}
