//! Living Minds Phase 1 step 1: the runner. A batch plays many runs of one world, each from its
//! own seed, for a number of game-days, on one thread or several, and reads each run after
//! every day.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use engine_minds::entropy::{EntropyError, EntropySource, FixedEntropy};
use engine_minds_harness::runner::{
    BatchError, BatchPlan, Playthrough, RunRecord, draw_seeds, machine_threads, play_batch,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A stand-in world: every day it draws a word of its entropy and adds it to a sum.
struct Sums {
    entropy: FixedEntropy,
    days: u32,
    sum: u64,
}

impl Sums {
    fn start(entropy: FixedEntropy) -> Sums {
        Sums {
            entropy,
            days: 0,
            sum: 0,
        }
    }
}

impl Playthrough for Sums {
    fn play_day(&mut self) {
        let mut word = [0; 8];
        self.entropy.fill(&mut word).unwrap();
        self.sum = self.sum.wrapping_add(u64::from_le_bytes(word));
        self.days += 1;
    }
}

/// A source that never gives a byte.
struct Dry;

impl EntropySource for Dry {
    fn fill(&mut self, _: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError::Source("the test source is dry".into()))
    }
}

fn plan(runs: u32, days: u32, threads: u32) -> BatchPlan {
    BatchPlan {
        runs,
        days,
        threads,
    }
}

/// The batch every test here plays: what each run's sum is after every day.
fn sums(plan: BatchPlan, seed: u64) -> Vec<RunRecord<(u32, u64)>> {
    play_batch(
        plan,
        &mut FixedEntropy::new(seed),
        |_, entropy| Sums::start(entropy),
        |world, day| {
            assert_eq!(world.days, day, "a run is read after the day it is told");
            (world.days, world.sum)
        },
    )
    .unwrap()
}

#[test]
fn a_batch_plays_every_run_for_every_day() {
    let records = sums(plan(6, 4, 1), 7);
    assert_eq!(records.len(), 6);
    for record in &records {
        // The start, then one reading a day.
        let days: Vec<u32> = record.days.iter().map(|&(days, _)| days).collect();
        assert_eq!(days, [0, 1, 2, 3, 4], "run {}", record.run);
        assert_eq!(record.days[0].1, 0, "nothing is drawn before the first day");
    }
}

#[test]
fn runs_come_back_in_order_with_their_seeds() {
    let records = sums(plan(9, 1, 3), 21);
    let runs: Vec<u32> = records.iter().map(|record| record.run).collect();
    assert_eq!(runs, (0..9).collect::<Vec<u32>>());
    let seeds = draw_seeds(&mut FixedEntropy::new(21), 9).unwrap();
    let got: Vec<u64> = records.iter().map(|record| record.seed).collect();
    assert_eq!(got, seeds);
}

#[test]
fn each_run_gets_its_own_seed() {
    let seeds = draw_seeds(&mut FixedEntropy::new(3), 200).unwrap();
    let mut sorted = seeds.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 200, "no two runs share a seed");
    // So no two runs play out alike.
    let records = sums(plan(20, 3, 1), 3);
    let mut ends: Vec<u64> = records.iter().map(|record| record.days[3].1).collect();
    ends.sort_unstable();
    ends.dedup();
    assert_eq!(ends.len(), 20);
}

#[test]
fn a_run_is_played_from_its_seed_alone() {
    // Any run of a batch can be played again by itself from the seed its record carries.
    let records = sums(plan(5, 6, 1), 99);
    for record in &records {
        let mut again = Sums::start(FixedEntropy::new(record.seed));
        for _ in 0..6 {
            again.play_day();
        }
        assert_eq!(again.sum, record.days[6].1, "run {}", record.run);
    }
}

#[test]
fn the_same_source_gives_the_same_batch() {
    assert_eq!(sums(plan(8, 5, 1), 11), sums(plan(8, 5, 1), 11));
    assert_ne!(sums(plan(8, 5, 1), 11), sums(plan(8, 5, 1), 12));
}

// Threads: the web has none, and a batch there plays on the one it has.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_batch_is_the_same_on_any_number_of_threads() {
    let one = sums(plan(13, 5, 1), 11);
    for threads in [2, 5, 13, 40] {
        assert_eq!(sums(plan(13, 5, threads), 11), one, "{threads} threads");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn several_threads_play_runs_at_once() {
    /// A world that notes how many are being played at once while it starts.
    struct Slow;
    impl Playthrough for Slow {
        fn play_day(&mut self) {}
    }
    let inside = AtomicU32::new(0);
    let most = AtomicU32::new(0);
    let records = play_batch(
        plan(8, 0, 4),
        &mut FixedEntropy::new(1),
        |_, _| {
            let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
            most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(50));
            inside.fetch_sub(1, Ordering::SeqCst);
            Slow
        },
        |_, _| (),
    )
    .unwrap();
    assert_eq!(records.len(), 8);
    assert!(
        most.load(Ordering::SeqCst) >= 2,
        "four threads never played two runs at once"
    );
    // And never more at once than the plan's threads.
    assert!(most.load(Ordering::SeqCst) <= 4);
}

#[test]
fn one_thread_plays_one_run_at_a_time() {
    struct Still;
    impl Playthrough for Still {
        fn play_day(&mut self) {}
    }
    let inside = AtomicU32::new(0);
    let most = AtomicU32::new(0);
    play_batch(
        plan(5, 2, 1),
        &mut FixedEntropy::new(1),
        |_, _| {
            most.fetch_max(inside.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            Still
        },
        |_, day| {
            if day == 2 {
                inside.fetch_sub(1, Ordering::SeqCst);
            }
        },
    )
    .unwrap();
    assert_eq!(most.load(Ordering::SeqCst), 1);
}

#[test]
fn a_run_is_told_its_number() {
    struct Numbered(u32);
    impl Playthrough for Numbered {
        fn play_day(&mut self) {}
    }
    let records = play_batch(
        plan(4, 0, 1),
        &mut FixedEntropy::new(5),
        |run, _| Numbered(run),
        |world, _| world.0,
    )
    .unwrap();
    for record in &records {
        assert_eq!(record.days, [record.run]);
    }
}

#[test]
fn a_batch_of_no_runs_is_empty() {
    assert!(sums(plan(0, 5, 1), 1).is_empty());
    assert!(sums(plan(0, 5, 4), 1).is_empty());
}

#[test]
fn a_batch_of_no_days_reads_only_the_start() {
    for record in sums(plan(3, 0, 1), 1) {
        assert_eq!(record.days, [(0, 0)]);
    }
}

#[test]
fn a_batch_needs_a_thread() {
    let refused = play_batch(
        plan(3, 2, 0),
        &mut FixedEntropy::new(1),
        |_, entropy| Sums::start(entropy),
        |world, _| world.sum,
    );
    assert_eq!(refused.unwrap_err(), BatchError::NoThreads);
    assert!(BatchError::NoThreads.to_string().contains("thread"));
}

#[test]
fn a_dry_source_stops_the_batch_before_any_run() {
    let started = AtomicBool::new(false);
    let refused = play_batch(
        plan(3, 2, 1),
        &mut Dry,
        |_, entropy| {
            started.store(true, Ordering::SeqCst);
            Sums::start(entropy)
        },
        |world, _| world.sum,
    );
    assert!(
        matches!(refused, Err(BatchError::Entropy(EntropyError::Source(_)))),
        "{refused:?}"
    );
    assert!(!started.load(Ordering::SeqCst));
    assert!(draw_seeds(&mut Dry, 1).is_err());
    // Nothing is asked of the source for no runs.
    assert_eq!(draw_seeds(&mut Dry, 0), Ok(Vec::new()));
}

#[test]
fn the_machine_has_a_thread() {
    assert!(machine_threads() >= 1);
}
