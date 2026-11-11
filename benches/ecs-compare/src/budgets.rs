//! `--budgets`: the two engine-only scenarios of `docs/design/ecs.md`'s benchmark table, at 10K, 100K
//! and 1M entities (`DECISIONS.md`, "ECS Phase 7, scale and platform proof", step 2). Both are gated at
//! 100K, where the design states them, and reported at the other sizes.
//!
//! - **agent query:** one `world.query` page, as the agent's op runs it (`World::query_json`, which the
//!   op calls straight through), over the snapshot benchmark's three archetypes. Against the agent's
//!   2 ms per-frame budget.
//! - **warm restart:** the world saved through `engine_reload::warm::prepare`, this binary relaunched
//!   with `--restore`, and the child loading the save into a fresh world and exiting; timed from before
//!   the save until the child exits. Against the design's 2 s. The save and an in-process restore are
//!   reported apart. On the web there's no process to relaunch, so the page saves to bytes and restores
//!   into a fresh world, as Phase 5's warm restart does there, reported and not gated.

#[cfg(not(target_arch = "wasm32"))]
use crate::RESTART_BUDGET_MS;
use crate::clock::Instant;
use crate::snapshots::{crowd, types};
use crate::{AGENT_BUDGET_MS, SIZES, budget_check, median, rounds_for};
use engine_ecs::world::World;
use std::hint::black_box;

/// The agent's query: two components read, one excluded, as an agent asking for movers would.
pub const AGENT_QUERY: &str = "Position, Velocity, !Health";

/// The page the agent takes by default (`DECISIONS.md`, "ECS Phase 4 plan": 100 rows).
const PAGE: usize = 100;

#[cfg(not(target_arch = "wasm32"))]
/// A restart's child: loads the save named after `--restore` into a world with the benchmark's types
/// and exits, non-zero if it didn't load or holds a different number of entities than `--expect`.
pub fn restore_child(args: &[String]) -> std::process::ExitCode {
    let Some(file) = engine_reload::warm::restore_arg(args.iter().cloned()) else {
        return std::process::ExitCode::FAILURE;
    };
    let expect: Option<usize> = args
        .iter()
        .position(|a| a == "--expect")
        .and_then(|at| args.get(at + 1))
        .and_then(|n| n.parse().ok());
    let mut world = World::new();
    types(&mut world);
    match engine_reload::warm::restore(&mut world, &file) {
        Ok(()) if expect.is_none_or(|n| n == (world.len() as usize)) => {
            std::process::ExitCode::SUCCESS
        }
        Ok(()) => {
            eprintln!(
                "restored {} entities, expected {expect:?}",
                (world.len() as usize)
            );
            std::process::ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("restore failed: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn ms(begun: Instant) -> f64 {
    begun.elapsed().as_secs_f64() * 1e3
}

fn verdict(check: Option<bool>) -> &'static str {
    match check {
        Some(true) => "pass",
        Some(false) => "OVER",
        None => "reported",
    }
}

/// Prints both scenarios at every size; true if the gated ones fit their budgets.
pub fn run(rounds: Option<u32>) -> bool {
    let mut met = true;
    for size in SIZES {
        met &= run_size(size, rounds.unwrap_or_else(|| rounds_for(size)));
    }
    met
}

/// Both scenarios at one size; true unless a gated one went over.
pub fn run_size(size: u64, rounds: u32) -> bool {
    let rounds = rounds.max(1);
    let mut met = true;
    say!("scenario | size | median ms | budget ms | result");
    {
        eprintln!("size {size}: making the world");
        let (world, _) = crowd(size as usize);

        let mut query = Vec::new();
        black_box(
            world
                .query_json(AGENT_QUERY, &[], 0, PAGE)
                .expect("the query runs"),
        );
        for _ in 0..rounds {
            let begun = Instant::now();
            black_box(
                world
                    .query_json(AGENT_QUERY, &[], 0, PAGE)
                    .expect("the query runs"),
            );
            query.push(ms(begun));
        }
        let query = median(&query);
        let check = budget_check(size, query, AGENT_BUDGET_MS);
        met &= check != Some(false);
        say!(
            "agent query, a {PAGE}-row page | {size} | {query:.3} | {AGENT_BUDGET_MS} | {}",
            verdict(check)
        );

        #[cfg(not(target_arch = "wasm32"))]
        {
            met &= restart(&world, size, rounds);
        }
        #[cfg(target_arch = "wasm32")]
        restart_in_page(&world, size, rounds);
    }
    met
}

/// The relaunch, timed whole, with the save and an in-process restore apart; true unless the gated size
/// went over.
#[cfg(not(target_arch = "wasm32"))]
fn restart(world: &World, size: u64, rounds: u32) -> bool {
    let exe = std::env::current_exe().expect("this binary's path");
    let mut met = true;
    let (mut whole, mut saves, mut restores) = (Vec::new(), Vec::new(), Vec::new());
    for round in 0..rounds {
        eprint!("\rsize {size}: restart {}/{rounds}", round + 1);
        let begun = Instant::now();
        let file = engine_reload::warm::prepare(world).expect("the world saves");
        saves.push(ms(begun));
        let status = engine_reload::warm::relaunch(
            &exe,
            &["--expect".to_owned(), (world.len() as usize).to_string()],
            &file,
        )
        .expect("the child starts")
        .wait()
        .expect("the child runs");
        whole.push(ms(begun));
        assert!(status.success(), "the child restored the world");

        // The restore alone, in this process, from a fresh save.
        let file = engine_reload::warm::prepare(world).expect("the world saves");
        let begun = Instant::now();
        let mut fresh = World::new();
        types(&mut fresh);
        engine_reload::warm::restore(&mut fresh, &file).expect("the world restores");
        restores.push(ms(begun));
        black_box(fresh);
    }
    eprintln!();
    let whole = median(&whole);
    let check = budget_check(size, whole, RESTART_BUDGET_MS);
    met &= check != Some(false);
    say!(
        "warm restart: save, relaunch, restore | {size} | {whole:.1} | {RESTART_BUDGET_MS} | {}",
        verdict(check)
    );
    say!(
        "  save alone | {size} | {:.1} | - | reported",
        median(&saves)
    );
    say!(
        "  restore alone, in process | {size} | {:.1} | - | reported",
        median(&restores)
    );
    met
}

/// The web's warm restart: save to bytes and restore into a fresh world, reported.
#[cfg(target_arch = "wasm32")]
fn restart_in_page(world: &World, size: u64, rounds: u32) {
    let (mut saves, mut restores) = (Vec::new(), Vec::new());
    for _ in 0..rounds {
        let begun = Instant::now();
        let bytes = world.save().expect("the world saves");
        saves.push(ms(begun));
        let begun = Instant::now();
        let mut fresh = World::new();
        types(&mut fresh);
        fresh.load(&bytes).expect("the world restores");
        restores.push(ms(begun));
        black_box(fresh);
    }
    let (save, restore) = (median(&saves), median(&restores));
    say!(
        "warm restart in the page: save, restore | {size} | {:.1} | - | reported",
        save + restore
    );
    say!("  save alone | {size} | {save:.1} | - | reported");
    say!("  restore alone | {size} | {restore:.1} | - | reported");
}
