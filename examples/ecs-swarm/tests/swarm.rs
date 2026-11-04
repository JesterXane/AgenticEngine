//! The swarm's simulation, headless: its script, and that it really uses each storage class. Sizes
//! are small here so the tests are quick; the showcase runs the same code at 100,000.

#![cfg(not(target_arch = "wasm32"))]

use ecs_swarm::{Burst, Flock, HALF_FIELD, Stage, Stats, Swarm, SwarmConfig};

fn small(seed: u64) -> Swarm {
    Swarm::new(SwarmConfig {
        full: 6000,
        low: 1800,
        seed,
    })
}

fn run_to(swarm: &mut Swarm, step: u64) {
    while swarm.step_number() < step {
        swarm.step();
    }
}

#[test]
fn the_script_grows_holds_drains_and_regrows() {
    assert_eq!(Swarm::stage_at(0), Stage::Spawning);
    assert_eq!(Swarm::stage_at(119), Stage::Spawning);
    assert_eq!(Swarm::stage_at(120), Stage::Holding);
    assert_eq!(Swarm::stage_at(480), Stage::Draining);
    assert_eq!(Swarm::stage_at(600), Stage::Low);
    assert_eq!(Swarm::stage_at(720), Stage::Regrowing);
    assert_eq!(Swarm::stage_at(840), Stage::Holding);
    assert_eq!(Swarm::stage_at(1199), Stage::Holding);
    assert_eq!(Swarm::stage_at(1200), Stage::Draining);
}

#[test]
fn the_population_follows_the_script() {
    let mut swarm = small(1);
    assert_eq!(swarm.alive(), 0);
    run_to(&mut swarm, 60);
    let growing = swarm.alive();
    assert!(growing > 0 && growing < 6000, "{growing}");
    run_to(&mut swarm, 150);
    assert_eq!(swarm.alive(), 6000);
    run_to(&mut swarm, 470);
    assert_eq!(swarm.alive(), 6000, "expired entities are replaced");
    run_to(&mut swarm, 620);
    assert_eq!(swarm.alive(), 1800);
    run_to(&mut swarm, 860);
    assert_eq!(swarm.alive(), 6000);
}

#[test]
fn draining_empties_chunks_and_regrowing_reuses_them() {
    let mut swarm = small(2);
    run_to(&mut swarm, 470);
    let full_chunks = swarm.world().chunk_stats().len();
    run_to(&mut swarm, 620);
    let stats = swarm.world().chunk_stats();
    assert_eq!(stats.len(), full_chunks, "chunks stay attached while empty");
    let rows: u32 = stats.iter().map(|s| s.len).sum();
    assert_eq!(rows, 1800 + 3, "the rows, and one anchor per flock");
    run_to(&mut swarm, 860);
    let regrown = swarm.world().chunk_stats().len();
    assert!(
        regrown <= full_chunks + 3,
        "regrowing reuses chunks: {regrown} vs {full_chunks}"
    );
}

#[test]
fn entities_stay_in_the_field() {
    let mut swarm = small(3);
    run_to(&mut swarm, 300);
    let mut dots = Vec::new();
    let mut bursts = Vec::new();
    swarm.snapshot(&mut dots, &mut bursts);
    assert_eq!(dots.len(), 6000);
    for dot in &dots {
        assert!(
            dot.x.abs() <= HALF_FIELD.0 && dot.y.abs() <= HALF_FIELD.1,
            "{dot:?}"
        );
    }
}

#[test]
fn each_chunk_holds_one_flock_and_every_flock_has_rows() {
    let mut swarm = small(4);
    run_to(&mut swarm, 200);
    let world = swarm.world();
    let mut seen = [false; 3];
    for stat in world.chunk_stats() {
        let flock = world
            .chunk_const_shared::<Flock>(stat.archetype, stat.chunk)
            .expect("every chunk in the swarm is keyed by its flock");
        seen[flock.0 as usize] = true;
    }
    assert_eq!(seen, [true; 3]);

    let mut dots = Vec::new();
    swarm.snapshot(&mut dots, &mut Vec::new());
    let counts = [0, 1, 2].map(|f| dots.iter().filter(|d| d.flock == f).count());
    assert!(counts.iter().all(|c| *c > 1500), "{counts:?}");
}

#[test]
fn one_write_changes_a_flocks_shared_stats_for_all_of_it() {
    let mut swarm = small(5);
    run_to(&mut swarm, 200);
    assert_eq!(swarm.world().shared_value_count::<Stats>(), 3);
    let before = [0, 1, 2].map(|flock| swarm.flock_pull(flock));
    run_to(&mut swarm, 241);
    let after = [0, 1, 2].map(|flock| swarm.flock_pull(flock));
    assert_ne!(before, after, "the stats change on a schedule");
    assert_eq!(
        swarm.world().shared_value_count::<Stats>(),
        3,
        "edited in place, not added to"
    );
}

#[test]
fn most_chunks_skip_their_rows_each_step() {
    let mut swarm = small(6);
    run_to(&mut swarm, 200);
    let report = swarm.report();
    assert!(report.chunks_touched > 0, "{report:?}");
    assert!(
        report.chunks_skipped > report.chunks_touched * 4,
        "{report:?}"
    );
}

#[test]
fn entities_expire_and_are_replaced_by_commands() {
    let mut swarm = small(7);
    run_to(&mut swarm, 470);
    assert!(swarm.total_expired() > 1000, "{}", swarm.total_expired());
    let report = swarm.report();
    assert_eq!(report.row_moves, 0, "expiry moves no row: {report:?}");
}

#[test]
fn enable_bits_change_without_moving_rows() {
    let mut swarm = small(8);
    run_to(&mut swarm, 200);
    let mut dots = Vec::new();
    swarm.snapshot(&mut dots, &mut Vec::new());
    let glowing = dots.iter().filter(|d| d.glow).count();
    assert!(glowing > 0 && glowing < dots.len(), "{glowing}");
    assert!(swarm.report().toggled > 0);
    assert_eq!(swarm.world().row_moves(), 0, "toggling moved a row");
}

#[test]
fn sparse_bursts_come_and_go_with_no_archetype_change() {
    let mut swarm = small(9);
    run_to(&mut swarm, 100);
    let archetypes = swarm.world().archetype_count();
    run_to(&mut swarm, 300);
    // Twinkling reaches one chunk in sixty each step, and a small world has fewer chunks than that,
    // so look across a whole cycle rather than at one instant.
    let mut bursts = Vec::new();
    let mut seen = false;
    for _ in 0..60 {
        swarm.step();
        swarm.snapshot(&mut Vec::new(), &mut bursts);
        seen |= !bursts.is_empty();
    }
    assert!(seen, "a cycle shows at least one burst");
    let churn = swarm.world().churn::<Burst>();
    assert!(churn.adds > 100 && churn.removes > 50, "{churn:?}");
    assert_eq!(swarm.world().archetype_count(), archetypes);
}

#[test]
fn the_same_seed_repeats_exactly_and_another_differs() {
    let mut a = small(11);
    let mut b = small(11);
    let mut c = small(12);
    for step in [50, 200, 500, 700] {
        run_to(&mut a, step);
        run_to(&mut b, step);
        run_to(&mut c, step);
        assert_eq!(a.state_hash(), b.state_hash(), "step {step}");
        assert_ne!(a.state_hash(), c.state_hash(), "step {step}");
    }
}
