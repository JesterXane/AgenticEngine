//! LOD bands, tick rates and the shared LOD system (`docs/design/ecs.md`, G9; `DECISIONS.md`, "ECS LOD
//! bands").

#![cfg(not(loom))]

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::ConstShared;
use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, LodInput, LodSettings, Rates, update_bands};
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut, Schedule, ScheduleError};
use engine_ecs::world::{Threads, World, WorldConfig};
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ticks(u32);
impl Component for Ticks {}
impl StateHash for Ticks {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Padding([u64; 64]);
impl Component for Padding {}

/// Chunks hold few of these, so a few hundred rows make many chunks.
const WIDE: Padding = Padding([0; 64]);

fn band(value: Band) -> ConstShared<Band> {
    ConstShared::new(value)
}

fn tick(mut q: Query<&mut Ticks>) {
    q.for_each(|ticks| ticks.0 += 1);
}

fn tick_chunks(mut q: Query<&mut Ticks>) {
    q.par_for_each_chunk(|mut chunk| {
        for ticks in chunk.iter_mut() {
            ticks.0 += 1;
        }
    });
}

/// One entity in each band, and one with no band.
fn one_each(world: &mut World) -> [Entity; 5] {
    [
        world.spawn((Ticks(0), band(Band::High))),
        world.spawn((Ticks(0), band(Band::Medium))),
        world.spawn((Ticks(0), band(Band::Low))),
        world.spawn((Ticks(0), band(Band::Off))),
        world.spawn(Ticks(0)),
    ]
}

fn counts(world: &World, entities: &[Entity]) -> Vec<u32> {
    entities
        .iter()
        .map(|e| world.get::<Ticks>(*e).unwrap().0)
        .collect()
}

// --- Bands

#[test]
fn each_chunk_holds_one_band() {
    let mut world = World::new();
    for i in 0..1000 {
        let value = [Band::High, Band::Medium, Band::Low, Band::Off][i % 4];
        world.spawn((Ticks(0), band(value)));
    }
    let mut chunks = 0;
    QueryState::<Entity>::new(&mut world).for_each_chunk(&mut world, |chunk| {
        chunks += 1;
        assert!(chunk.band().is_some());
    });
    assert_eq!(chunks, 4);
}

#[test]
fn a_band_change_moves_the_row_to_a_sibling_chunk_of_one_archetype() {
    let mut world = World::new();
    let e = world.spawn((Ticks(5), band(Band::High)));
    world.spawn((Ticks(6), band(Band::Low)));
    let before = world.location(e).unwrap();
    let archetypes = world.archetype_count();

    assert!(world.set_const_shared(e, Band::Low));

    let after = world.location(e).unwrap();
    assert_eq!(after.archetype(), before.archetype());
    assert_ne!(after.chunk(), before.chunk());
    assert_eq!(world.archetype_count(), archetypes);
    assert_eq!(world.const_shared::<Band>(e), Some(&Band::Low));
    assert_eq!(world.get::<Ticks>(e), Some(&Ticks(5)));
}

// --- Tick rates

#[test]
fn every_band_ticks_at_its_rate() {
    let mut world = World::new();
    let entities = one_each(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..120 {
        schedule.run(&mut world);
    }
    // 120 steps at 60 Hz: High every 2, Medium every 6, Low every 60, Off never, no band every step.
    assert_eq!(counts(&world, &entities), [60, 20, 2, 0, 120]);
}

#[test]
fn parallel_visits_honor_rates_on_any_thread_count() {
    for threads in [1, 2, 4] {
        let mut world = World::with_config(WorldConfig {
            threads: Threads::Exactly(threads),
            ..WorldConfig::default()
        })
        .unwrap();
        let entities = one_each(&mut world);
        let mut schedule = Schedule::new();
        schedule.add(tick_chunks.tick_rates(Rates::hz(30, 10, 1)));
        schedule.build(&mut world).unwrap();
        for _ in 0..120 {
            schedule.run(&mut world);
        }
        assert_eq!(counts(&world, &entities), [60, 20, 2, 0, 120], "{threads}");
    }
}

#[test]
fn a_system_with_no_rates_runs_on_every_chunk_including_off() {
    let mut world = World::new();
    let entities = one_each(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(tick);
    schedule.build(&mut world).unwrap();
    for _ in 0..7 {
        schedule.run(&mut world);
    }
    assert_eq!(counts(&world, &entities), [7, 7, 7, 7, 7]);
}

#[test]
fn a_rate_of_zero_never_ticks() {
    let mut world = World::new();
    let entities = one_each(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(60, 0, 0)));
    schedule.build(&mut world).unwrap();
    for _ in 0..10 {
        schedule.run(&mut world);
    }
    assert_eq!(counts(&world, &entities), [10, 0, 0, 0, 10]);
}

#[test]
fn rates_follow_the_worlds_step_rate() {
    let mut world = World::with_config(WorldConfig {
        step_hz: 30,
        ..WorldConfig::default()
    })
    .unwrap();
    assert_eq!(world.step_hz(), 30);
    let entities = one_each(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..60 {
        schedule.run(&mut world);
    }
    assert_eq!(counts(&world, &entities), [60, 20, 2, 0, 60]);
}

#[test]
fn a_step_rate_of_zero_is_refused() {
    let result = World::with_config(WorldConfig {
        step_hz: 0,
        ..WorldConfig::default()
    });
    assert!(result.unwrap_err().to_string().contains("step"));
}

#[test]
fn a_rate_that_doesnt_divide_evenly_is_refused_naming_it() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(30, 7, 1)));
    let found = schedule.build(&mut world).unwrap_err();
    assert!(
        matches!(found[0], ScheduleError::BadRate { hz: 7, .. }),
        "{found:?}"
    );
    let message = found[0].to_string();
    assert!(
        message.contains("tick") && message.contains('7'),
        "{message}"
    );
}

#[test]
fn a_rate_above_the_step_rate_is_refused() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(120, 10, 1)));
    let found = schedule.build(&mut world).unwrap_err();
    assert!(
        matches!(found[0], ScheduleError::BadRate { hz: 120, .. }),
        "{found:?}"
    );
}

#[test]
fn rates_are_refused_in_frame_phases() {
    let mut world = World::new();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, tick.tick_rates(Rates::hz(30, 10, 1)));
    phases.build(&mut world).unwrap();

    for phase in Phase::FRAME {
        let mut phases = Phases::new();
        phases.add(phase, tick.tick_rates(Rates::hz(30, 10, 1)));
        let found = phases.build(&mut world).unwrap_err();
        assert_eq!(found[0].phase, phase);
        assert!(
            matches!(found[0].error, ScheduleError::RatesInFramePhase { .. }),
            "{found:?}"
        );
    }
}

#[test]
fn only_steps_advance_the_step_count() {
    let mut world = World::new();
    let entities = one_each(&mut world);
    let mut phases = Phases::new();
    phases.add(Phase::Physics, tick.tick_rates(Rates::hz(30, 10, 1)));
    phases.add(Phase::PostPhysics, (|| {}).named("idle"));
    phases.add(Phase::Presentation, (|| {}).named("idle"));
    phases.build(&mut world).unwrap();
    assert_eq!(world.step(), 0);
    for _ in 0..6 {
        phases.run_step(&mut world);
        phases.run_frame(&mut world);
        phases.run_frame(&mut world);
    }
    assert_eq!(world.step(), 6);
    assert_eq!(counts(&world, &entities), [3, 1, 1, 0, 6]);
}

#[test]
fn a_rated_system_still_reaches_rows_by_entity() {
    fn poke(mut q: Query<&mut Ticks>, target: Res<Entity>) {
        if let Some(ticks) = q.get_mut(*target) {
            ticks.0 += 1;
        }
    }
    let mut world = World::new();
    let e = world.spawn((Ticks(0), band(Band::Off)));
    world.insert_resource(e);
    let mut schedule = Schedule::new();
    schedule.add(poke.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.get::<Ticks>(e), Some(&Ticks(1)));
}

#[test]
fn a_chunks_elapsed_steps_say_how_much_time_it_covers() {
    #[derive(Default)]
    struct Seen(Vec<(Option<Band>, u32)>);
    fn note(mut q: Query<Entity>, mut seen: ResMut<Seen>) {
        q.for_each_chunk(|chunk| seen.0.push((chunk.band(), chunk.elapsed_steps())));
    }
    let mut world = World::new();
    one_each(&mut world);
    world.insert_resource(Seen::default());
    let mut schedule = Schedule::new();
    schedule.add(note.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..60 {
        schedule.run(&mut world);
    }
    let seen = &world.resource::<Seen>().unwrap().0;
    for (value, elapsed) in seen {
        let wanted = match value {
            Some(Band::High) => 2,
            Some(Band::Medium) => 6,
            Some(Band::Low) => 60,
            Some(Band::Off) => panic!("off never ticks"),
            None => 1,
        };
        assert_eq!(*elapsed, wanted, "{value:?}");
    }
    assert!(seen.iter().any(|(value, _)| *value == Some(Band::Low)));
}

#[test]
fn a_system_with_no_rates_sees_one_elapsed_step() {
    fn note(mut q: Query<Entity>) {
        q.for_each_chunk(|chunk| assert_eq!(chunk.elapsed_steps(), 1));
    }
    let mut world = World::new();
    world.spawn((Ticks(0), band(Band::Low)));
    let mut schedule = Schedule::new();
    schedule.add(note);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
}

#[test]
fn a_built_schedule_says_its_rates() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(tick.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    let plan = schedule.describe(&world);
    assert!(plan.contains("30, 10 and 1 Hz"), "{plan}");
}

#[test]
fn commands_from_chunks_only_come_from_chunks_that_are_due() {
    fn record(mut q: Query<&Ticks>, mut commands: Commands) {
        q.par_for_each_chunk_with(&mut commands, |chunk, buffer| {
            if chunk.band() == Some(Band::Low) {
                buffer.spawn(Padding([1; 64]));
            }
        });
    }
    let mut world = World::new();
    world.spawn((Ticks(0), band(Band::Low)));
    world.spawn((Ticks(0), band(Band::High)));
    let mut schedule = Schedule::new();
    schedule.add(record.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..120 {
        schedule.run(&mut world);
    }
    assert_eq!(world.len(), 4, "the low band's chunk ticked twice");
}

// --- Spreading

#[test]
fn a_bands_chunks_spread_evenly_across_its_period() {
    #[derive(Default)]
    struct Visits(Vec<u32>);
    #[derive(Default)]
    struct Current(u32);
    fn visit(mut q: Query<&Padding>, mut current: ResMut<Current>) {
        q.for_each_chunk(|_| current.0 += 1);
    }
    fn close(mut current: ResMut<Current>, mut visits: ResMut<Visits>) {
        visits.0.push(current.0);
        current.0 = 0;
    }
    let mut world = World::new();
    let chunks = 120;
    // Each row is 512 bytes, plus its entity, so these fill exactly this many chunks.
    let per_chunk = world.spawn((WIDE, band(Band::Low)));
    let capacity = world.chunk_stats()[0].capacity;
    world.despawn(per_chunk);
    for _ in 0..capacity * chunks {
        world.spawn((WIDE, band(Band::Low)));
    }
    assert_eq!(world.chunk_stats().len(), chunks as usize);

    world.insert_resource(Visits::default());
    world.insert_resource(Current::default());
    let mut schedule = Schedule::new();
    schedule.add(visit.tick_rates(Rates::hz(30, 10, 1)));
    schedule.add(close.after("visit"));
    schedule.build(&mut world).unwrap();
    for _ in 0..60 {
        schedule.run(&mut world);
    }
    let visits = &world.resource::<Visits>().unwrap().0;
    assert_eq!(
        visits.iter().sum::<u32>(),
        chunks,
        "each chunk once a period"
    );
    assert!(visits.iter().all(|count| *count == 2), "{visits:?}");
}

#[test]
fn spreading_goes_by_a_chunks_place_in_its_band_not_in_its_archetype() {
    // Chunks of two bands take turns being made, so a chunk's number alone would clump each band.
    #[derive(Default)]
    struct Visits(Vec<u32>);
    fn visit(mut q: Query<&Padding>, mut visits: ResMut<Visits>) {
        let mut count = 0;
        q.for_each_chunk(|chunk| {
            if chunk.band() == Some(Band::Medium) {
                count += 1;
            }
        });
        visits.0.push(count);
    }
    let mut world = World::new();
    let probe = world.spawn((WIDE, band(Band::Medium)));
    let capacity = world.chunk_stats()[0].capacity;
    world.despawn(probe);
    for _ in 0..12 {
        for _ in 0..capacity {
            world.spawn((WIDE, band(Band::Medium)));
        }
        for _ in 0..capacity {
            world.spawn((WIDE, band(Band::Low)));
        }
    }
    world.insert_resource(Visits::default());
    let mut schedule = Schedule::new();
    schedule.add(visit.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..6 {
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<Visits>().unwrap().0, [2; 6]);
}

// --- The shared LOD system

fn input(distance: f32) -> LodInput {
    LodInput {
        distance,
        visible: true,
        importance: 1.0,
    }
}

/// A world with the shared system, with no maximum counts and no margin unless changed.
fn lod_world(change: impl FnOnce(&mut LodSettings)) -> (World, Schedule) {
    let mut settings = LodSettings {
        limits: [50.0, 200.0, 800.0],
        max_counts: [u32::MAX; 3],
        invisible_drop: 1,
        margin: 0.0,
    };
    change(&mut settings);
    let mut world = World::new();
    world.insert_resource(settings);
    let mut schedule = Schedule::new();
    schedule.add(update_bands);
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn band_of(world: &World, e: Entity) -> Option<Band> {
    world.const_shared::<Band>(e).copied()
}

#[test]
fn the_defaults_are_the_agreed_ones() {
    let settings = LodSettings::default();
    assert_eq!(settings.limits, [50.0, 200.0, 800.0]);
    assert_eq!(settings.max_counts, [500, 5_000, u32::MAX]);
    assert_eq!(settings.invisible_drop, 1);
    assert_eq!(settings.margin, 0.10);
}

#[test]
fn distance_picks_the_band_and_a_row_gets_one_on_the_first_run() {
    let (mut world, mut schedule) = lod_world(|_| {});
    let rows = [
        (10.0, Band::High),
        (50.0, Band::High),
        (51.0, Band::Medium),
        (200.0, Band::Medium),
        (800.0, Band::Low),
        (801.0, Band::Off),
    ];
    let entities: Vec<Entity> = rows.iter().map(|(d, _)| world.spawn(input(*d))).collect();
    schedule.run(&mut world);
    for (e, (distance, wanted)) in entities.iter().zip(rows) {
        assert_eq!(band_of(&world, *e), Some(wanted), "distance {distance}");
    }
}

#[test]
fn importance_stretches_the_distance_and_nothing_or_nonsense_is_off() {
    let (mut world, mut schedule) = lod_world(|_| {});
    let important = world.spawn(LodInput {
        distance: 100.0,
        visible: true,
        importance: 2.0,
    });
    let dull = world.spawn(LodInput {
        distance: 40.0,
        visible: true,
        importance: 0.5,
    });
    let zero = world.spawn(LodInput {
        distance: 1.0,
        visible: true,
        importance: 0.0,
    });
    let nan = world.spawn(LodInput {
        distance: f32::NAN,
        visible: true,
        importance: 1.0,
    });
    schedule.run(&mut world);
    assert_eq!(band_of(&world, important), Some(Band::High));
    assert_eq!(band_of(&world, dull), Some(Band::Medium));
    assert_eq!(band_of(&world, zero), Some(Band::Off));
    assert_eq!(band_of(&world, nan), Some(Band::Off));
}

#[test]
fn not_visible_drops_a_band_and_stops_at_off() {
    let (mut world, mut schedule) = lod_world(|_| {});
    let hidden = |distance: f32| LodInput {
        distance,
        visible: false,
        importance: 1.0,
    };
    let near = world.spawn(hidden(10.0));
    let far = world.spawn(hidden(700.0));
    let gone = world.spawn(hidden(5000.0));
    schedule.run(&mut world);
    assert_eq!(band_of(&world, near), Some(Band::Medium));
    assert_eq!(band_of(&world, far), Some(Band::Off));
    assert_eq!(band_of(&world, gone), Some(Band::Off));
}

#[test]
fn past_a_maximum_the_highest_scores_drop_with_ties_going_by_entity() {
    let (mut world, mut schedule) = lod_world(|s| s.max_counts = [2, 1, u32::MAX]);
    let a = world.spawn(input(40.0));
    let b = world.spawn(input(10.0));
    let c = world.spawn(input(30.0));
    let d = world.spawn(input(30.0));
    schedule.run(&mut world);
    assert_eq!(band_of(&world, b), Some(Band::High));
    assert_eq!(band_of(&world, c), Some(Band::High), "ties go by entity");
    assert_eq!(band_of(&world, d), Some(Band::Medium));
    assert_eq!(band_of(&world, a), Some(Band::Low), "medium was full too");
}

#[test]
fn a_margin_keeps_a_row_until_it_clears_the_limit_either_way() {
    let (mut world, mut schedule) = lod_world(|s| s.margin = 0.10);
    let e = world.spawn(input(50.0));
    schedule.run(&mut world);
    assert_eq!(band_of(&world, e), Some(Band::High));

    let mut set = |world: &mut World, distance: f32| {
        world.insert(e, input(distance));
        schedule.run(world);
        band_of(world, e)
    };
    assert_eq!(set(&mut world, 54.0), Some(Band::High), "inside the margin");
    assert_eq!(set(&mut world, 56.0), Some(Band::Medium), "clear of it");
    assert_eq!(
        set(&mut world, 46.0),
        Some(Band::Medium),
        "inside the margin"
    );
    assert_eq!(set(&mut world, 44.0), Some(Band::High), "clear of it");
    assert_eq!(
        set(&mut world, 100_000.0),
        Some(Band::Off),
        "bands can be skipped"
    );
    assert_eq!(set(&mut world, 1.0), Some(Band::High));
}

#[test]
fn a_row_staying_in_its_band_doesnt_move() {
    let (mut world, mut schedule) = lod_world(|_| {});
    let rows: Vec<Entity> = (0..50).map(|i| world.spawn(input(i as f32))).collect();
    schedule.run(&mut world);
    let moves = world.row_moves();
    for _ in 0..5 {
        schedule.run(&mut world);
    }
    assert_eq!(world.row_moves(), moves);
    assert!(rows.iter().all(|e| band_of(&world, *e) == Some(Band::High)));
}

#[test]
fn the_shared_system_gives_one_result_on_any_thread_count() {
    let mut results = Vec::new();
    for threads in [1, 2, 4, 8] {
        let mut world = World::with_config(WorldConfig {
            threads: Threads::Exactly(threads),
            ..WorldConfig::default()
        })
        .unwrap();
        world.insert_resource(LodSettings {
            max_counts: [100, 300, u32::MAX],
            ..LodSettings::default()
        });
        world.register_hashed::<Ticks>();
        world.register_hashed_const_shared::<Band>();
        // Under Miri, 400 rows (320 visible) still overflow both band caps; 2,000 run past its
        // time limit there.
        let rows = if cfg!(miri) { 400 } else { 2000 };
        for i in 0..rows {
            world.spawn((
                Ticks(0),
                LodInput {
                    distance: (i % 1000) as f32,
                    visible: i % 5 != 0,
                    importance: 1.0 + (i % 3) as f32,
                },
            ));
        }
        let mut phases = Phases::new();
        phases.add(Phase::PrePhysics, update_bands);
        phases.add(Phase::Physics, tick_chunks.tick_rates(Rates::hz(30, 10, 1)));
        phases.build(&mut world).unwrap();
        for _ in 0..61 {
            phases.run_step(&mut world);
        }
        results.push(world.state_hash());
    }
    assert!(
        results.iter().all(|hash| *hash == results[0]),
        "{results:?}"
    );
}

#[test]
fn the_step_count_is_in_the_world_hash() {
    let mut world = World::new();
    let before = world.state_hash();
    let mut schedule = Schedule::new();
    schedule.add(|| {});
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_ne!(world.state_hash(), before);
}

#[test]
fn every_chunk_gets_its_turn_under_threads() {
    static TOTAL: AtomicU32 = AtomicU32::new(0);
    fn count(mut q: Query<&Padding>) {
        q.par_for_each_chunk(|chunk| {
            TOTAL.fetch_add(chunk.len() as u32, Ordering::Relaxed);
        });
    }
    let mut world = World::with_config(WorldConfig {
        threads: Threads::Exactly(4),
        ..WorldConfig::default()
    })
    .unwrap();
    for _ in 0..500 {
        world.spawn((WIDE, band(Band::Low)));
    }
    let mut schedule = Schedule::new();
    schedule.add(count.tick_rates(Rates::hz(30, 10, 1)));
    schedule.build(&mut world).unwrap();
    for _ in 0..60 {
        schedule.run(&mut world);
    }
    assert_eq!(TOTAL.load(Ordering::Relaxed), 500);
}
