//! Systems and chunks on many threads (`docs/design/ecs.md`, "Scheduling and parallelism"). On Wasm a
//! world runs on one thread until step 8, so what needs real threads is left out there, and the rest
//! checks that one thread gives the same answers.

#![cfg(not(loom))]

use engine_ecs::bundle::{ConstShared, PerChunk};
use engine_ecs::commands::Commands;
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::query::{ChunkMut, Query, QueryState, Without};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity(f64);
impl Component for Velocity {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stunned;
impl Component for Stunned {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Total(u32);
impl ChunkComponent for Total {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Time {
    dt: f64,
}

/// A size for loops: smaller under Miri, which is much slower.
const fn sized(native: u32, miri: u32) -> u32 {
    if cfg!(miri) { miri } else { native }
}

/// The thread counts these compare.
fn thread_counts() -> Vec<u32> {
    if cfg!(miri) {
        vec![1, 3]
    } else {
        vec![1, 2, 4, 8]
    }
}

fn world_on(threads: u32) -> World {
    World::with_config(WorldConfig {
        threads: Threads::Exactly(threads),
        ..WorldConfig::default()
    })
    .unwrap()
}

// --- Settings

#[test]
fn a_world_says_how_many_threads_it_has() {
    assert_eq!(world_on(1).threads(), 1);
    assert!(World::new().threads() >= 1);
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(world_on(4).threads(), 4);
}

#[test]
fn zero_threads_is_refused() {
    let result = World::with_config(WorldConfig {
        threads: Threads::Exactly(0),
        ..WorldConfig::default()
    });
    let error = result.unwrap_err();
    assert!(error.to_string().contains("thread"), "{error}");
}

#[test]
fn a_world_can_start_its_threads_ahead_of_time() {
    let world = world_on(1);
    assert_eq!(world.start_threads(), 1, "one thread starts nothing");
    #[cfg(not(target_arch = "wasm32"))]
    {
        let world = world_on(3);
        assert_eq!(world.start_threads(), 3);
        let begun = std::time::Instant::now();
        while world.threads_started() < 3 {
            assert!(
                begun.elapsed().as_secs() < 30,
                "only {}",
                world.threads_started()
            );
            std::thread::yield_now();
        }
    }
}

// --- par_for_each_chunk

/// The plan's own example, with no changes.
fn movement(mut q: Query<(&mut Position, &Velocity), Without<Frozen>>, time: Res<Time>) {
    q.par_for_each_chunk(|mut chunk| {
        for (pos, vel) in chunk.iter_mut() {
            pos.0 += vel.0 * time.dt;
        }
    });
}

#[test]
fn the_plans_example_runs_as_written_on_every_thread_count() {
    for threads in thread_counts() {
        let mut world = world_on(threads);
        world.insert_resource(Time { dt: 0.5 });
        let moving: Vec<Entity> = (0..sized(20_000, 300))
            .map(|i| world.spawn((Position(f64::from(i)), Velocity(2.0))))
            .collect();
        let frozen = world.spawn((Position(1.0), Velocity(2.0), Frozen));

        let mut schedule = Schedule::new();
        schedule.add(movement);
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);

        for (i, entity) in moving.iter().enumerate() {
            let wanted = i as f64 + 1.0;
            assert_eq!(world.get::<Position>(*entity), Some(&Position(wanted)));
        }
        assert_eq!(world.get::<Position>(frozen), Some(&Position(1.0)));
    }
}

#[test]
fn every_chunk_is_visited_once() {
    for threads in thread_counts() {
        let mut world = world_on(threads);
        let count = sized(20_000, 300);
        for i in 0..count {
            world.spawn(Health(i));
        }
        let chunks = world.chunk_stats().len();
        let visits = AtomicUsize::new(0);
        let rows = AtomicU32::new(0);
        QueryState::<&Health>::new(&mut world).par_for_each_chunk(&mut world, |chunk| {
            visits.fetch_add(1, Ordering::Relaxed);
            rows.fetch_add(chunk.len() as u32, Ordering::Relaxed);
        });
        assert_eq!(visits.load(Ordering::Relaxed), chunks);
        assert_eq!(rows.load(Ordering::Relaxed), count);
    }
}

#[test]
fn nothing_to_visit_is_fine() {
    let mut world = world_on(4);
    let mut query = QueryState::<&Health>::new(&mut world);
    query.par_for_each_chunk(&mut world, |_| panic!("no chunks"));
    let e = world.spawn(Health(1));
    world.despawn(e);
    query.par_for_each_chunk(&mut world, |_| panic!("the only chunk is empty"));
}

#[test]
fn filters_enable_bits_and_sparse_values_work_across_threads() {
    for threads in thread_counts() {
        let mut world = world_on(threads);
        let count = sized(10_000, 200);
        let mut burning = Vec::new();
        let mut plain = Vec::new();
        for i in 0..count {
            let e = world.spawn((Health(10), Stunned));
            world.set_enabled::<Stunned>(e, i % 2 == 0);
            if i % 3 == 0 {
                assert!(world.insert(e, Burning(1)));
                burning.push(e);
            } else {
                plain.push(e);
            }
        }
        // Writes both a column and a sparse set, and skips rows with the component off.
        QueryState::<(&mut Health, &mut Burning, &Stunned)>::new(&mut world).par_for_each_chunk(
            &mut world,
            |mut chunk| {
                for (health, burn, _) in chunk.iter_mut() {
                    health.0 -= 1;
                    burn.0 += 1;
                }
            },
        );
        let mut changed = 0;
        for e in &burning {
            let health = world.get::<Health>(*e).unwrap().0;
            let burn = world.get::<Burning>(*e).unwrap().0;
            if world.is_enabled::<Stunned>(*e) == Some(true) {
                assert_eq!((health, burn), (9, 2));
                changed += 1;
            } else {
                assert_eq!((health, burn), (10, 1));
            }
        }
        assert!(changed > 0);
        assert!(
            plain
                .iter()
                .all(|e| world.get::<Health>(*e) == Some(&Health(10)))
        );
    }
}

#[test]
fn per_chunk_values_and_const_shared_values_work_across_threads() {
    for threads in thread_counts() {
        let mut world = world_on(threads);
        let count = sized(10_000, 200);
        for i in 0..count {
            world.spawn((
                Health(1),
                ConstShared::new(Team(i % 3)),
                PerChunk::<Total>::new(),
            ));
        }
        QueryState::<&Health, ChunkMut<Total>>::new(&mut world).par_for_each_chunk(
            &mut world,
            |mut chunk| {
                let team = chunk.const_shared::<Team>().unwrap().0;
                let sum: u32 = chunk.iter_mut().map(|health| health.0).sum();
                chunk.per_chunk_mut::<Total>().unwrap().0 = sum * (team + 1);
            },
        );
        let mut grand = 0;
        QueryState::<Entity, ChunkMut<Total>>::new(&mut world)
            .for_each_chunk(&mut world, |mut chunk| {
                grand += chunk.per_chunk_mut::<Total>().unwrap().0
            });
        let wanted: u32 = (0..count).map(|i| i % 3 + 1).sum();
        assert_eq!(grand, wanted);
    }
}

// --- Commands from parallel chunks

/// Despawns even rows and tags others, recording from every chunk.
fn cull(mut q: Query<(Entity, &Health)>, mut commands: Commands) {
    q.par_for_each_chunk_with(&mut commands, |mut chunk, buffer| {
        for (entity, health) in chunk.iter_mut() {
            if health.0 % 2 == 0 {
                buffer.despawn(entity);
            } else if health.0 % 3 == 0 {
                buffer.insert(entity, Frozen);
            } else {
                buffer.spawn(Health(health.0 * 2));
            }
        }
    });
}

/// Every entity that has health, by its handle, with its row order kept.
fn survivors(world: &mut World) -> Vec<(Entity, u32, bool)> {
    let mut found = Vec::new();
    QueryState::<(Entity, &Health, Option<&Frozen>)>::new(world).for_each(world, |(e, h, f)| {
        found.push((e, h.0, f.is_some()));
    });
    found
}

#[test]
fn commands_from_parallel_chunks_give_one_result_on_any_thread_count() {
    let mut results = Vec::new();
    for threads in thread_counts() {
        let mut world = world_on(threads);
        for i in 0..sized(20_000, 300) {
            world.spawn(Health(i));
        }
        let mut schedule = Schedule::new();
        schedule.add(cull);
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
        schedule.run(&mut world);
        results.push(survivors(&mut world));
    }
    assert!(!results[0].is_empty());
    for result in &results[1..] {
        assert!(*result == results[0], "thread counts disagree");
    }
}

#[test]
fn chunk_buffers_apply_in_the_order_a_plain_visit_reaches_their_chunks() {
    fn note(mut q: Query<&Health>, mut commands: Commands) {
        q.par_for_each_chunk_with(&mut commands, |chunk, buffer| {
            buffer.spawn(Position(f64::from(chunk.column::<Health>().unwrap()[0].0)));
        });
    }
    for threads in thread_counts() {
        let mut world = world_on(threads);
        // Under Miri, enough rows for several 16 KB chunks (300 fit in one).
        for i in 0..sized(20_000, 3_000) {
            world.spawn(Health(i));
        }
        let mut firsts = Vec::new();
        QueryState::<&Health>::new(&mut world).for_each_chunk(&mut world, |chunk| {
            firsts.push(f64::from(chunk.column::<Health>().unwrap()[0].0));
        });
        assert!(firsts.len() > 1, "this needs several chunks");

        let mut schedule = Schedule::new();
        schedule.add(note);
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);

        let mut seen = Vec::new();
        QueryState::<&Position>::new(&mut world).for_each(&mut world, |p| seen.push(p.0));
        assert_eq!(seen, firsts);
    }
}

#[test]
fn a_systems_own_commands_come_before_its_chunks() {
    fn system(mut q: Query<&Health>, mut commands: Commands) {
        commands.spawn(Health(100));
        q.par_for_each_chunk_with(&mut commands, |_, buffer| {
            buffer.spawn(Health(200));
        });
    }
    let mut world = world_on(2);
    world.spawn(Health(1));
    let mut schedule = Schedule::new();
    schedule.add(system);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let healths: Vec<u32> = survivors(&mut world).iter().map(|s| s.1).collect();
    assert_eq!(healths, [1, 100, 200]);
}

#[test]
fn parallel_commands_can_be_used_in_two_visits_and_many_runs() {
    fn system(mut q: Query<&Health>, mut commands: Commands) {
        q.par_for_each_chunk_with(&mut commands, |_, buffer| {
            buffer.spawn(Position(1.0));
        });
        q.par_for_each_chunk_with(&mut commands, |_, buffer| {
            buffer.spawn(Position(2.0));
        });
    }
    let mut world = world_on(2);
    world.spawn(Health(1));
    let mut schedule = Schedule::new();
    schedule.add(system);
    schedule.build(&mut world).unwrap();
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    let mut seen = Vec::new();
    QueryState::<&Position>::new(&mut world).for_each(&mut world, |p| seen.push(p.0));
    assert_eq!(seen, [1.0, 2.0, 1.0, 2.0, 1.0, 2.0]);
}

// --- Systems side by side

#[cfg(not(target_arch = "wasm32"))]
mod threads {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    /// Waits for `flag`, up to a limit, so a schedule that doesn't run side by side fails instead of
    /// hanging.
    fn wait_for(flag: &AtomicBool) {
        let start = Instant::now();
        while !flag.load(Ordering::SeqCst) {
            assert!(
                start.elapsed().as_secs() < 30,
                "the other system never ran alongside"
            );
            std::thread::yield_now();
        }
    }

    #[derive(Default)]
    struct Flags {
        a: AtomicBool,
        b: AtomicBool,
    }

    #[test]
    fn systems_that_dont_conflict_run_at_once() {
        fn one(_: Query<&mut Position>, flags: Res<Flags>) {
            flags.a.store(true, Ordering::SeqCst);
            wait_for(&flags.b);
        }
        fn two(_: Query<&mut Velocity>, flags: Res<Flags>) {
            flags.b.store(true, Ordering::SeqCst);
            wait_for(&flags.a);
        }
        let mut world = world_on(2);
        world.insert_resource(Flags::default());
        let mut schedule = Schedule::new();
        schedule.add(one);
        schedule.add(two);
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
    }

    #[test]
    fn reading_systems_run_at_once() {
        fn one(_: Query<&Position>, flags: Res<Flags>) {
            flags.a.store(true, Ordering::SeqCst);
            wait_for(&flags.b);
        }
        fn two(_: Query<&Position>, flags: Res<Flags>) {
            flags.b.store(true, Ordering::SeqCst);
            wait_for(&flags.a);
        }
        let mut world = world_on(2);
        world.insert_resource(Flags::default());
        let mut schedule = Schedule::new();
        schedule.add(one);
        schedule.add(two);
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
    }

    #[test]
    fn a_system_really_runs_on_another_thread() {
        // Each waits until one has run on a thread other than the caller, so a worker left asleep fails
        // this at the time limit. Starting a thread can take tens of milliseconds, so no shorter limit.
        #[derive(Default)]
        struct Seen {
            elsewhere: AtomicBool,
        }
        fn note(seen: Res<Seen>, caller: Res<std::thread::ThreadId>) {
            if std::thread::current().id() != *caller {
                seen.elsewhere.store(true, Ordering::SeqCst);
            }
            wait_for(&seen.elsewhere);
        }
        let mut world = world_on(4);
        world.insert_resource(Seen::default());
        world.insert_resource(std::thread::current().id());
        let mut schedule = Schedule::new();
        for index in 0..8 {
            schedule.add(note.named(&format!("note {index}")));
        }
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
        assert!(
            world
                .resource::<Seen>()
                .unwrap()
                .elsewhere
                .load(Ordering::SeqCst)
        );
    }

    /// Which threads ran something, and how many times.
    #[derive(Default)]
    struct Threads2 {
        elsewhere: AtomicU32,
        here: AtomicU32,
    }

    impl Threads2 {
        fn note(&self, caller: std::thread::ThreadId) {
            if std::thread::current().id() == caller {
                self.here.fetch_add(1, Ordering::SeqCst);
            } else {
                self.elsewhere.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    /// Runs `run` until a stretch of 10 runs stays on the calling thread. One slow run, from the system
    /// taking a thread away say, can send work back to sharing for a run, so what holds is that it
    /// settles. Sharing forever fails this at the time limit.
    fn settles_on_the_calling_thread(seen: impl Fn() -> &'static Threads2, mut run: impl FnMut()) {
        let began = Instant::now();
        loop {
            seen().elsewhere.store(0, Ordering::SeqCst);
            for _ in 0..10 {
                run();
            }
            if seen().elsewhere.load(Ordering::SeqCst) == 0 {
                return;
            }
            assert!(began.elapsed().as_secs() < 30, "it never settled");
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "settling is judged by wall-clock timings, which Miri slows about a thousandfold; runs natively and on Wasm (owner, Nov 10)"
    )]
    fn systems_too_small_to_share_settle_on_the_calling_thread() {
        static SEEN: Threads2 = Threads2 {
            elsewhere: AtomicU32::new(0),
            here: AtomicU32::new(0),
        };
        fn note(caller: Res<std::thread::ThreadId>) {
            SEEN.note(*caller);
        }
        let mut world = world_on(4);
        world.insert_resource(std::thread::current().id());
        let mut schedule = Schedule::new();
        for index in 0..8 {
            schedule.add(note.named(&format!("note {index}")));
        }
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
        settles_on_the_calling_thread(|| &SEEN, || schedule.run(&mut world));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "settling is judged by wall-clock timings, which Miri slows about a thousandfold; runs natively and on Wasm (owner, Nov 10)"
    )]
    fn a_stage_of_many_small_systems_finds_its_way_back_from_sharing() {
        // Its first run shares, since nothing's known, and times run high while shared.
        static SEEN: Threads2 = Threads2 {
            elsewhere: AtomicU32::new(0),
            here: AtomicU32::new(0),
        };
        fn note(caller: Res<std::thread::ThreadId>) {
            SEEN.note(*caller);
        }
        let mut world = world_on(8);
        world.insert_resource(std::thread::current().id());
        let mut schedule = Schedule::new();
        for index in 0..100 {
            schedule.add(note.named(&format!("note {index}")));
        }
        schedule.build(&mut world).unwrap();
        settles_on_the_calling_thread(
            || &SEEN,
            || {
                schedule.run(&mut world);
                std::thread::sleep(std::time::Duration::from_millis(2));
            },
        );
    }

    #[test]
    fn one_big_system_is_enough_to_share_a_stage() {
        // The two together stay under what a stage of small systems needs, so only the big one's own
        // time can make this share. The big one runs first, here, leaving the small one to be stolen.
        static SEEN: Threads2 = Threads2 {
            elsewhere: AtomicU32::new(0),
            here: AtomicU32::new(0),
        };
        fn big() {
            let began = Instant::now();
            while began.elapsed().as_micros() < 300 {
                std::hint::spin_loop();
            }
        }
        fn small(caller: Res<std::thread::ThreadId>) {
            SEEN.note(*caller);
        }
        let mut world = world_on(4);
        world.insert_resource(std::thread::current().id());
        let mut schedule = Schedule::new();
        schedule.add(big);
        schedule.add(small);
        schedule.build(&mut world).unwrap();
        // The first runs share in any case, with nothing known yet, so they don't count.
        for _ in 0..3 {
            schedule.run(&mut world);
        }
        // A long hiccup in `big` could push a stage over the small systems' limit for a run, so what tells
        // sharing apart is how often: a tenth of a stretch of runs.
        let began = Instant::now();
        loop {
            SEEN.elsewhere.store(0, Ordering::SeqCst);
            for _ in 0..200 {
                schedule.run(&mut world);
            }
            if SEEN.elsewhere.load(Ordering::SeqCst) >= 20 {
                break;
            }
            assert!(began.elapsed().as_secs() < 30, "it never shared");
        }
    }

    #[test]
    fn a_stage_that_grows_goes_back_to_sharing() {
        #[derive(Default)]
        struct Slow(AtomicBool);
        fn note(seen: Res<Threads2>, caller: Res<std::thread::ThreadId>, slow: Res<Slow>) {
            seen.note(*caller);
            if slow.0.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        let mut world = world_on(4);
        world.insert_resource(Threads2::default());
        world.insert_resource(Slow::default());
        world.insert_resource(std::thread::current().id());
        let mut schedule = Schedule::new();
        for index in 0..8 {
            schedule.add(note.named(&format!("note {index}")));
        }
        schedule.build(&mut world).unwrap();
        for _ in 0..5 {
            schedule.run(&mut world);
        }
        world
            .resource::<Slow>()
            .unwrap()
            .0
            .store(true, Ordering::SeqCst);
        world
            .resource::<Threads2>()
            .unwrap()
            .elsewhere
            .store(0, Ordering::SeqCst);
        let began = Instant::now();
        while world
            .resource::<Threads2>()
            .unwrap()
            .elsewhere
            .load(Ordering::SeqCst)
            == 0
        {
            assert!(
                began.elapsed().as_secs() < 30,
                "it never went back to sharing"
            );
            schedule.run(&mut world);
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "settling is judged by wall-clock timings, which Miri slows about a thousandfold; runs natively and on Wasm (owner, Nov 10)"
    )]
    fn a_chunk_visit_too_small_to_share_settles_on_the_calling_thread() {
        static SEEN: Threads2 = Threads2 {
            elsewhere: AtomicU32::new(0),
            here: AtomicU32::new(0),
        };
        // Three chunks taking 25 us each is under what's worth sharing, and long enough that a worker
        // still spinning from the visit before would take one if offered.
        fn spin() {
            let began = Instant::now();
            while began.elapsed().as_micros() < 25 {
                std::hint::spin_loop();
            }
        }
        let mut world = world_on(4);
        let first = world.spawn(Health(1));
        let capacity = world.chunk_stats()[0].capacity;
        world.despawn(first);
        for _ in 0..capacity * 2 + 1 {
            world.spawn(Health(1));
        }
        assert_eq!(world.chunk_stats().len(), 3);
        let caller = std::thread::current().id();
        let mut query = QueryState::<&Health>::new(&mut world);
        query.par_for_each_chunk(&mut world, |_| SEEN.note(caller));
        settles_on_the_calling_thread(
            || &SEEN,
            || {
                query.par_for_each_chunk(&mut world, |_| {
                    SEEN.note(caller);
                    spin();
                });
            },
        );
    }

    #[test]
    fn a_chunk_visit_that_takes_time_is_shared() {
        let mut world = world_on(4);
        for _ in 0..2000 {
            world.spawn(Health(1));
        }
        let caller = std::thread::current().id();
        let seen = Threads2::default();
        let mut query = QueryState::<&Health>::new(&mut world);
        let began = Instant::now();
        while seen.elsewhere.load(Ordering::SeqCst) == 0 {
            assert!(began.elapsed().as_secs() < 30, "it never shared");
            query.par_for_each_chunk(&mut world, |_| {
                seen.note(caller);
                std::thread::sleep(std::time::Duration::from_micros(200));
            });
        }
    }

    /// Fails if two holders of this overlap.
    #[derive(Default)]
    struct Overlap {
        held: AtomicBool,
        count: AtomicU32,
    }

    impl Overlap {
        fn hold(&self) {
            assert!(
                !self.held.swap(true, Ordering::SeqCst),
                "two conflicting systems overlapped"
            );
            self.count.fetch_add(1, Ordering::SeqCst);
            for _ in 0..200 {
                std::hint::spin_loop();
            }
            self.held.store(false, Ordering::SeqCst);
        }
    }

    #[derive(Clone, Copy, Default)]
    struct Shared(u32);

    fn holder(mut shared: ResMut<Shared>, overlap: Res<Overlap>) {
        shared.0 += 1;
        overlap.hold();
    }

    #[test]
    fn ordered_systems_never_overlap() {
        let mut world = world_on(8);
        world.insert_resource(Shared::default());
        world.insert_resource(Overlap::default());
        let mut schedule = Schedule::new();
        schedule.add(holder.named("s0"));
        for i in 1..16 {
            schedule.add(holder.named(&format!("s{i}")).after(&format!("s{}", i - 1)));
        }
        schedule.build(&mut world).unwrap();
        for _ in 0..sized(200, 3) {
            schedule.run(&mut world);
        }
        assert_eq!(world.resource::<Shared>().unwrap().0, 16 * sized(200, 3));
    }

    #[test]
    fn a_pair_that_opted_out_still_doesnt_overlap_and_keeps_the_order_added() {
        #[derive(Clone, Default)]
        struct Log(Vec<&'static str>);
        fn first(mut log: ResMut<Log>, overlap: Res<Overlap>) {
            log.0.push("first");
            overlap.hold();
        }
        fn second(mut log: ResMut<Log>, overlap: Res<Overlap>) {
            log.0.push("second");
            overlap.hold();
        }
        let mut world = world_on(8);
        world.insert_resource(Log::default());
        world.insert_resource(Overlap::default());
        let mut schedule = Schedule::new();
        schedule.add(first.ambiguous_with("second"));
        schedule.add(second);
        schedule.build(&mut world).unwrap();
        for _ in 0..sized(500, 5) {
            schedule.run(&mut world);
            let log = world.resource_mut::<Log>().unwrap();
            assert_eq!(log.0, ["first", "second"]);
            log.0.clear();
        }
    }

    #[test]
    fn a_panic_in_a_system_comes_back_to_the_caller_and_the_world_stays_usable() {
        fn bad(_: Query<&Position>) {
            panic!("system failed");
        }
        fn fine(_: Query<&Velocity>) {}
        let mut world = world_on(4);
        world.spawn(Position(1.0));
        let mut schedule = Schedule::new();
        schedule.add(fine);
        schedule.add(bad);
        schedule.build(&mut world).unwrap();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            schedule.run(&mut world);
        }));
        let payload = caught.expect_err("the panic comes back");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"system failed"));
        assert_eq!(world.len(), 1);
    }

    #[test]
    fn a_panic_in_a_chunk_visit_comes_back_too() {
        let mut world = world_on(4);
        for _ in 0..sized(5_000, 100) {
            world.spawn(Health(1));
        }
        let mut query = QueryState::<&Health>::new(&mut world);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            query.par_for_each_chunk(&mut world, |_| panic!("chunk failed"));
        }));
        assert!(caught.is_err());
        let mut count = 0;
        query.for_each(&mut world, |_| count += 1);
        assert_eq!(count, sized(5_000, 100));
    }

    #[test]
    fn a_world_and_its_pool_can_move_between_threads() {
        let mut world = world_on(4);
        for i in 0..sized(5_000, 100) {
            world.spawn(Health(i));
        }
        let mut query = QueryState::<&mut Health>::new(&mut world);
        query.par_for_each_chunk(&mut world, |mut chunk| {
            for health in chunk.iter_mut() {
                health.0 += 1;
            }
        });
        let world = std::thread::spawn(move || {
            query.par_for_each_chunk(&mut world, |mut chunk| {
                for health in chunk.iter_mut() {
                    health.0 += 1;
                }
            });
            world
        })
        .join()
        .unwrap();
        assert_eq!(world.len(), sized(5_000, 100));
    }

    #[test]
    fn a_pool_starts_only_when_needed() {
        // Thousands of worlds would be thousands of threads otherwise.
        for _ in 0..sized(2_000, 20) {
            let mut world = world_on(8);
            world.spawn(Health(1));
        }
    }
}

// --- One result on any thread count

/// A schedule with everything: orders, sets, conditions, sync points and an exclusive system.
fn busy_schedule() -> Schedule {
    fn spawner(mut commands: Commands, mut made: ResMut<u32>) {
        if *made < 400 {
            for i in 0..40 {
                commands.spawn((Position(f64::from(i)), Velocity(1.0), Health(i)));
            }
            *made += 40;
        }
    }
    fn mover(mut q: Query<(&mut Position, &Velocity)>) {
        q.par_for_each_chunk(|mut chunk| {
            for (position, velocity) in chunk.iter_mut() {
                position.0 += velocity.0;
            }
        });
    }
    fn hurt(mut q: Query<&mut Health>) {
        q.par_for_each_chunk(|mut chunk| {
            for health in chunk.iter_mut() {
                health.0 = health.0.saturating_sub(1);
            }
        });
    }
    fn reap(mut q: Query<(Entity, &Health)>, mut commands: Commands) {
        q.par_for_each_chunk_with(&mut commands, |mut chunk, buffer| {
            for (entity, health) in chunk.iter_mut() {
                if health.0 == 0 {
                    buffer.despawn(entity);
                }
            }
        });
    }
    fn exclusive(world: &mut World) {
        *world.resource_mut::<f64>().unwrap() = f64::from(world.len());
    }
    let mut schedule = Schedule::new();
    schedule.add(spawner);
    schedule.add(mover.after("spawner").in_set("work"));
    schedule.add(hurt.after("spawner").in_set("work"));
    schedule.add(reap.after("work").run_if(|made: Res<u32>| *made >= 80));
    schedule.add_exclusive("count", exclusive).after("reap");
    schedule
}

#[test]
fn a_busy_schedule_gives_one_result_on_any_thread_count() {
    let mut results = Vec::new();
    for threads in thread_counts() {
        let mut world = world_on(threads);
        world.insert_resource(0u32);
        world.insert_resource(0.0f64);
        let mut schedule = busy_schedule();
        schedule.build(&mut world).unwrap();
        for _ in 0..sized(30, 4) {
            schedule.run(&mut world);
        }
        let mut positions = Vec::new();
        QueryState::<(Entity, &Position)>::new(&mut world).for_each(&mut world, |(e, p)| {
            positions.push((e, p.0.to_bits()));
        });
        results.push((positions, world.resource::<f64>().copied(), world.len()));
    }
    for result in &results[1..] {
        assert!(*result == results[0], "thread counts disagree");
    }
}

#[test]
fn phases_run_side_by_side_within_each_phase() {
    fn one(mut q: Query<&mut Position>) {
        q.for_each(|p| p.0 += 1.0);
    }
    fn two(mut q: Query<&mut Velocity>) {
        q.for_each(|v| v.0 += 1.0);
    }
    for threads in thread_counts() {
        let mut world = world_on(threads);
        let e = world.spawn((Position(0.0), Velocity(0.0)));
        let mut phases = Phases::new();
        phases.add(Phase::Physics, one);
        phases.add(Phase::Physics, two);
        phases.add(Phase::Presentation, one);
        phases.build(&mut world).unwrap();
        phases.run_step(&mut world);
        phases.run_frame(&mut world);
        assert_eq!(world.get::<Position>(e), Some(&Position(2.0)));
        assert_eq!(world.get::<Velocity>(e), Some(&Velocity(1.0)));
    }
}
