//! The profiler and adaptive storage recommendations (`docs/design/ecs.md`, "Adaptive storage (G1)" and
//! "Profiling"; `DECISIONS.md`, "ECS profiler").

#![cfg(not(loom))]

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::ConstShared;
use engine_ecs::commands::{CommandBuffer, Commands};
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, Rates};
use engine_ecs::profile::{Profile, StorageChange, StorageThresholds, SystemProfile};
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Health(u32);
impl Component for Health {}
impl StateHash for Health {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Churny;
impl Component for Churny {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Steady(u32);
impl Component for Steady {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

fn profiled() -> World {
    World::with_config(WorldConfig {
        profile: true,
        ..WorldConfig::default()
    })
    .unwrap()
}

fn system<'a>(profile: &'a Profile, name: &str) -> &'a SystemProfile {
    profile
        .systems
        .iter()
        .find(|system| system.name == name)
        .unwrap_or_else(|| panic!("no system `{name}` in {profile:?}"))
}

fn visit(mut q: Query<&Health>) {
    q.for_each(|_| {});
}

// --- Systems

#[test]
fn profiling_is_off_by_default_and_collects_nothing() {
    let mut world = World::new();
    assert!(!world.is_profiling());
    world.spawn(Health(1));
    let mut schedule = Schedule::new();
    schedule.add(visit);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let profile = schedule.profile(&world);
    assert!(!profile.enabled);
    let found = system(&profile, "visit");
    assert_eq!((found.runs, found.chunks, found.rows), (0, 0, 0));
}

#[test]
fn it_counts_runs_chunks_and_rows() {
    let mut world = profiled();
    assert!(world.is_profiling());
    for i in 0..10 {
        world.spawn(Health(i));
    }
    let mut schedule = Schedule::new();
    schedule.add(visit);
    schedule.build(&mut world).unwrap();
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    let profile = schedule.profile(&world);
    assert!(profile.enabled);
    let found = system(&profile, "visit");
    assert_eq!(found.runs, 3);
    assert_eq!(found.skipped, 0);
    assert_eq!(found.chunks, 3);
    assert_eq!(found.rows, 30);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn it_times_systems() {
    fn slow() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut world = profiled();
    let mut schedule = Schedule::new();
    schedule.add(slow);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    schedule.run(&mut world);
    let found = schedule.profile(&world);
    let found = system(&found, "slow");
    assert!(found.last_ns >= 4_000_000, "{}", found.last_ns);
    assert!(
        found.total_ns >= found.last_ns + 4_000_000,
        "{}",
        found.total_ns
    );
}

#[test]
fn one_thread_runs_everything_on_worker_zero_in_order() {
    fn first(mut q: Query<&mut Health>) {
        q.for_each(|h| h.0 += 1);
    }
    fn second(mut q: Query<&mut Health>) {
        q.for_each(|h| h.0 += 1);
    }
    let mut world = World::with_config(WorldConfig {
        profile: true,
        threads: Threads::Exactly(1),
        ..WorldConfig::default()
    })
    .unwrap();
    world.spawn(Health(1));
    let mut schedule = Schedule::new();
    schedule.add(first);
    schedule.add(second.after("first"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let profile = schedule.profile(&world);
    let (one, two) = (system(&profile, "first"), system(&profile, "second"));
    assert_eq!((one.last_worker, two.last_worker), (0, 0));
    assert!(two.last_began_ns >= one.last_began_ns);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn systems_side_by_side_overlap_on_different_workers() {
    use std::sync::atomic::{AtomicU32, Ordering};
    #[derive(Default)]
    struct Arrived(AtomicU32);
    fn wait_for_both(arrived: &Arrived) {
        arrived.0.fetch_add(1, Ordering::SeqCst);
        let began = std::time::Instant::now();
        while arrived.0.load(Ordering::SeqCst) < 2 {
            assert!(began.elapsed().as_secs() < 30, "they never overlapped");
            std::thread::yield_now();
        }
    }
    fn one(arrived: Res<Arrived>) {
        wait_for_both(&arrived);
    }
    fn two(arrived: Res<Arrived>) {
        wait_for_both(&arrived);
    }
    let mut world = World::with_config(WorldConfig {
        profile: true,
        threads: Threads::Exactly(2),
        ..WorldConfig::default()
    })
    .unwrap();
    world.insert_resource(Arrived::default());
    let mut schedule = Schedule::new();
    schedule.add(one);
    schedule.add(two);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let profile = schedule.profile(&world);
    let (a, b) = (system(&profile, "one"), system(&profile, "two"));
    assert_ne!(a.last_worker, b.last_worker);
    let end = |s: &SystemProfile| s.last_began_ns + s.last_ns;
    assert!(
        a.last_began_ns < end(b) && b.last_began_ns < end(a),
        "{a:?} {b:?}"
    );
}

#[test]
fn a_condition_that_fails_counts_as_skipped() {
    let mut world = profiled();
    world.insert_resource(false);
    let mut schedule = Schedule::new();
    schedule.add(visit.run_if(|on: Res<bool>| *on));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    schedule.run(&mut world);
    *world.resource_mut::<bool>().unwrap() = true;
    schedule.run(&mut world);
    let profile = schedule.profile(&world);
    let found = system(&profile, "visit");
    assert_eq!((found.runs, found.skipped), (1, 2));
}

#[test]
fn parallel_visits_and_rates_count_only_what_was_visited() {
    fn tick(mut q: Query<&Health>) {
        q.par_for_each_chunk(|_| {});
    }
    for threads in [1, 3] {
        let mut world = World::with_config(WorldConfig {
            profile: true,
            threads: Threads::Exactly(threads),
            ..WorldConfig::default()
        })
        .unwrap();
        for i in 0..10 {
            world.spawn((Health(i), ConstShared::new(Band::Low)));
        }
        let mut schedule = Schedule::new();
        schedule.add(tick.tick_rates(Rates::hz(60, 60, 1)));
        schedule.build(&mut world).unwrap();
        for _ in 0..120 {
            schedule.run(&mut world);
        }
        let profile = schedule.profile(&world);
        let found = system(&profile, "tick");
        assert_eq!(found.runs, 120);
        assert_eq!(found.chunks, 2, "low ticks once a second");
        assert_eq!(found.rows, 20);
    }
}

#[test]
fn it_counts_commands_including_those_from_chunks() {
    fn record(mut q: Query<(Entity, &Health)>, mut commands: Commands) {
        commands.spawn(Steady(1));
        q.par_for_each_chunk_with(&mut commands, |mut chunk, buffer| {
            for (entity, _) in chunk.iter_mut() {
                buffer.insert(entity, Churny);
            }
        });
    }
    let mut world = profiled();
    for i in 0..5 {
        world.spawn(Health(i));
    }
    let mut schedule = Schedule::new();
    schedule.add(record);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let profile = schedule.profile(&world);
    assert_eq!(system(&profile, "record").commands, 6);
}

#[test]
fn phases_gather_every_systems_numbers_naming_the_phase() {
    let mut world = profiled();
    world.spawn(Health(1));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, visit);
    phases.add(Phase::Presentation, visit);
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    phases.run_frame(&mut world);
    phases.run_frame(&mut world);
    let profile = phases.profile(&world);
    let physics = profile
        .systems
        .iter()
        .find(|s| s.phase == Some(Phase::Physics))
        .unwrap();
    let frame = profile
        .systems
        .iter()
        .find(|s| s.phase == Some(Phase::Presentation))
        .unwrap();
    assert_eq!((physics.runs, frame.runs), (1, 2));
    assert_eq!(profile.steps, 1);
}

// --- The world

#[test]
fn it_reports_chunk_occupancy() {
    let mut world = profiled();
    let capacity = {
        let e = world.spawn(Health(0));
        let capacity = world.chunk_stats()[0].capacity;
        world.despawn(e);
        capacity
    };
    for i in 0..capacity + 1 {
        world.spawn(Health(i));
    }
    let schedule = Schedule::new();
    let occupancy = schedule.profile(&world).occupancy;
    assert_eq!(occupancy.chunks, 2);
    assert_eq!(occupancy.rows, capacity + 1);
    assert_eq!(occupancy.capacity, capacity * 2);
    assert!((occupancy.fill() - f64::from(capacity + 1) / f64::from(capacity * 2)).abs() < 1e-9);
}

#[test]
fn an_empty_world_has_no_fill_to_divide_by() {
    let occupancy = Schedule::new().profile(&World::new()).occupancy;
    assert_eq!(occupancy.fill(), 0.0);
}

// --- Churn and recommendations

/// Runs `step` for this many simulated seconds, at 60 steps a second.
fn run_seconds(world: &mut World, schedule: &mut Schedule, seconds: u32) {
    for _ in 0..seconds * 60 {
        schedule.run(world);
    }
}

/// Flips a component on every row, every step, with half of them holding it at any moment: 120 changes
/// per row holding it per second.
fn toggler(world: &mut World, rows: u32) -> Schedule {
    fn toggle(mut q: Query<(Entity, Option<&Churny>)>, mut commands: Commands) {
        q.for_each(|(entity, churny)| {
            if churny.is_some() {
                commands.remove::<Churny>(entity);
            } else {
                commands.insert(entity, Churny);
            }
        });
    }
    for row in 0..rows {
        let entity = world.spawn(Steady(1));
        if row.is_multiple_of(2) {
            world.insert(entity, Churny);
        }
    }
    let mut schedule = Schedule::new();
    schedule.add(toggle);
    schedule.build(world).unwrap();
    // The setup's own adds aren't what's being measured.
    schedule.reset_profile(world);
    schedule
}

#[test]
fn a_chunked_component_that_churns_is_flagged_for_sparse_with_the_measurement() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 128);
    run_seconds(&mut world, &mut schedule, 5);
    let profile = schedule.profile(&world);
    let found = profile
        .recommendations
        .iter()
        .find(|r| r.component.contains("Churny"))
        .unwrap_or_else(|| panic!("{:?}", profile.recommendations));
    assert_eq!(found.change, StorageChange::ToSparse);
    assert!((found.seconds - 5.0).abs() < 1e-9);
    assert_eq!(found.changes, 128 * 5 * 60);
    assert_eq!(found.rows, 64, "half hold it at any moment");
    let text = found.to_string();
    for word in [
        "Churny",
        "Storage::Sparse",
        "per row per second",
        "load or hot reload",
    ] {
        assert!(text.contains(word), "{word}: {text}");
    }
    assert!(
        !profile
            .recommendations
            .iter()
            .any(|r| r.component.contains("Steady"))
    );
}

#[test]
fn too_little_time_is_no_recommendation() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 200);
    run_seconds(&mut world, &mut schedule, 4);
    assert!(schedule.profile(&world).recommendations.is_empty());
}

#[test]
fn too_few_rows_is_no_recommendation() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 20);
    run_seconds(&mut world, &mut schedule, 6);
    assert!(schedule.profile(&world).recommendations.is_empty());
}

#[test]
fn a_churn_under_the_rate_is_no_recommendation_and_over_it_is() {
    // A twentieth of 200 rows flip every `every` steps, with about 100 holding it. Every 6 steps is 100
    // changes per second, so 1 per row per second counting from 100 rows; every 12 is half that.
    fn run_at(every: u32) -> (u64, u64, usize) {
        fn flip(
            mut q: Query<(Entity, &Steady, Option<&Churny>)>,
            mut commands: Commands,
            mut count: ResMut<u32>,
            every: Res<u64>,
        ) {
            let tick = *count;
            *count += 1;
            if !u64::from(tick).is_multiple_of(*every) {
                return;
            }
            let group = (u64::from(tick) / *every) % 20;
            q.for_each(|(entity, steady, churny)| {
                if u64::from(steady.0) % 20 == group {
                    if churny.is_some() {
                        commands.remove::<Churny>(entity);
                    } else {
                        commands.insert(entity, Churny);
                    }
                }
            });
        }
        let mut world = profiled();
        world.insert_resource(0u32);
        world.insert_resource(u64::from(every));
        for row in 0..200u32 {
            let entity = world.spawn(Steady(row));
            if row.is_multiple_of(2) {
                world.insert(entity, Churny);
            }
        }
        let mut schedule = Schedule::new();
        schedule.add(flip);
        schedule.build(&mut world).unwrap();
        schedule.reset_profile(&mut world);
        run_seconds(&mut world, &mut schedule, 6);
        let profile = schedule.profile(&world);
        let found = profile
            .churn
            .iter()
            .find(|c| c.component.contains("Churny"))
            .unwrap();
        (found.changes, found.rows, profile.recommendations.len())
    }
    let (changes, rows, flagged) = run_at(12);
    assert_eq!(changes, 10 * 30);
    assert!((64..=140).contains(&rows), "{rows}");
    assert_eq!(flagged, 0, "about half a change per row per second");
    let (changes, rows, flagged) = run_at(3);
    assert_eq!(changes, 10 * 120);
    assert!((64..=140).contains(&rows), "{rows}");
    assert_eq!(flagged, 1, "about two changes per row per second");
}

/// Every row burns, and a system reads them all each step, with few changes: nearly no churn.
fn burner(world: &mut World) -> Schedule {
    fn read(mut q: Query<&Burning>) {
        q.for_each(|_| {});
    }
    for _ in 0..100 {
        world.spawn((Steady(1), Burning(1)));
    }
    let mut schedule = Schedule::new();
    schedule.add(read);
    schedule.build(world).unwrap();
    schedule
}

#[test]
fn a_sparse_component_iterated_far_more_than_it_churns_is_flagged_for_chunked() {
    let mut world = profiled();
    let mut schedule = burner(&mut world);
    run_seconds(&mut world, &mut schedule, 5);
    let profile = schedule.profile(&world);
    let found = profile
        .recommendations
        .iter()
        .find(|r| r.component.contains("Burning"))
        .unwrap_or_else(|| panic!("{:?}", profile.recommendations));
    assert_eq!(found.change, StorageChange::ToChunked);
    assert_eq!(found.rows, 100);
    assert_eq!(found.rows_visited, 100 * 5 * 60);
    let text = found.to_string();
    assert!(
        text.contains("Storage::Chunked") && text.contains("visits"),
        "{text}"
    );
}

#[test]
fn a_sparse_component_that_churns_as_much_isnt_flagged() {
    fn churn(mut q: Query<(Entity, Option<&Burning>)>, mut commands: Commands) {
        q.for_each(|(entity, burning)| {
            if burning.is_some() {
                commands.remove::<Burning>(entity);
            } else {
                commands.insert(entity, Burning(1));
            }
        });
    }
    let mut world = profiled();
    for row in 0..200u32 {
        let entity = world.spawn(Steady(1));
        if row.is_multiple_of(2) {
            world.insert(entity, Burning(1));
        }
    }
    let mut schedule = Schedule::new();
    schedule.add(churn);
    schedule.build(&mut world).unwrap();
    schedule.reset_profile(&mut world);
    run_seconds(&mut world, &mut schedule, 5);
    let profile = schedule.profile(&world);
    let burning = profile
        .churn
        .iter()
        .find(|c| c.component.contains("Burning"))
        .unwrap();
    assert_eq!(burning.rows, 100);
    assert_eq!(burning.changes, 200 * 5 * 60);
    assert!(
        !profile
            .recommendations
            .iter()
            .any(|r| r.component.contains("Burning")),
        "{:?}",
        profile.recommendations
    );
}

#[test]
fn thresholds_can_be_set_on_the_world() {
    let mut world = profiled();
    world.set_storage_thresholds(StorageThresholds {
        min_seconds: 1.0,
        min_rows: 4,
        ..StorageThresholds::default()
    });
    let mut schedule = toggler(&mut world, 8);
    run_seconds(&mut world, &mut schedule, 1);
    assert_eq!(schedule.profile(&world).recommendations.len(), 1);
}

#[test]
fn the_default_thresholds_are_the_agreed_ones() {
    let thresholds = StorageThresholds::default();
    assert_eq!(thresholds.sparse_changes_per_row_per_second, 1.0);
    assert_eq!(thresholds.chunked_visits_per_change, 100.0);
    assert_eq!(thresholds.min_seconds, 5.0);
    assert_eq!(thresholds.min_rows, 64);
}

#[test]
fn a_component_at_no_rows_right_now_isnt_flagged() {
    // The rate goes by the rows holding it now, so this is a known limit, not a promise to keep.
    fn flip_all(mut q: Query<(Entity, Option<&Churny>)>, mut commands: Commands) {
        q.for_each(|(entity, churny)| {
            if churny.is_some() {
                commands.remove::<Churny>(entity);
            } else {
                commands.insert(entity, Churny);
            }
        });
    }
    let mut world = profiled();
    for _ in 0..100 {
        world.spawn(Steady(1));
    }
    let mut schedule = Schedule::new();
    schedule.add(flip_all);
    schedule.build(&mut world).unwrap();
    run_seconds(&mut world, &mut schedule, 5);
    assert_eq!(world.churn::<Churny>().adds, 100 * 150);
    assert!(schedule.profile(&world).recommendations.is_empty());
}

#[test]
#[cfg_attr(
    miri,
    ignore = "needs 128 rows for 5 s to reach min_rows and min_seconds, past ten minutes under Miri; runs natively and on Wasm (owner, Nov 10)"
)]
fn it_only_recommends_and_a_reset_starts_a_new_window() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 128);
    run_seconds(&mut world, &mut schedule, 5);
    let before = world.churn::<Churny>();
    assert!(!schedule.profile(&world).recommendations.is_empty());
    assert_eq!(world.churn::<Churny>(), before, "reading changes nothing");

    schedule.reset_profile(&mut world);
    let profile = schedule.profile(&world);
    assert!(
        profile.recommendations.is_empty(),
        "a new window has no time in it"
    );
    let found = system(&profile, "toggle");
    assert_eq!((found.runs, found.rows, found.commands), (0, 0, 0));
    assert_eq!(
        world.churn::<Churny>(),
        before,
        "the lifetime counters stay"
    );

    run_seconds(&mut world, &mut schedule, 5);
    let profile = schedule.profile(&world);
    assert_eq!(profile.recommendations[0].changes, 128 * 5 * 60);
}

#[test]
fn churn_is_listed_per_component_in_the_order_registered() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 64);
    run_seconds(&mut world, &mut schedule, 1);
    let profile = schedule.profile(&world);
    let names: Vec<&str> = profile.churn.iter().map(|c| c.component.as_str()).collect();
    let steady = names.iter().position(|n| n.contains("Steady")).unwrap();
    let churny = names.iter().position(|n| n.contains("Churny")).unwrap();
    assert!(steady < churny, "Steady was spawned first: {names:?}");
    let found = &profile.churn[churny];
    assert_eq!(found.changes, 64 * 60);
    assert_eq!(found.adds + found.removes, found.changes);
}

// --- What profiling must not change

#[test]
fn profiling_changes_no_result() {
    fn run(profile: bool) -> u64 {
        let mut world = World::with_config(WorldConfig {
            profile,
            ..WorldConfig::default()
        })
        .unwrap();
        world.register_hashed::<Health>();
        for i in 0..100 {
            world.spawn(Health(i));
        }
        fn hurt(mut q: Query<&mut Health>) {
            q.for_each(|h| h.0 += 1);
        }
        let mut schedule = Schedule::new();
        schedule.add(hurt);
        schedule.build(&mut world).unwrap();
        for _ in 0..10 {
            schedule.run(&mut world);
        }
        world.state_hash()
    }
    assert_eq!(run(false), run(true));
}

#[test]
fn a_report_reads_as_text() {
    let mut world = profiled();
    let mut schedule = toggler(&mut world, 128);
    run_seconds(&mut world, &mut schedule, 5);
    let text = schedule.profile(&world).to_string();
    for word in ["toggle", "Churny", "chunks", "consider"] {
        assert!(text.contains(word), "{word}: {text}");
    }
}

#[test]
fn a_query_outside_a_schedule_costs_nothing_extra_and_still_works() {
    let mut world = profiled();
    world.spawn(Health(1));
    let mut count = 0;
    QueryState::<&Health>::new(&mut world).for_each(&mut world, |_| count += 1);
    assert_eq!(count, 1);
    let mut buffer = CommandBuffer::new();
    buffer.spawn(Health(2));
    world.apply(&mut buffer);
    assert_eq!(world.len(), 2);
}
