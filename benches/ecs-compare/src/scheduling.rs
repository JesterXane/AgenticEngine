//! `cargo xtask bench-ecs --scheduling`: Phase 1's measurements (`docs/design/ecs.md`, "Performance targets
//! and benchmark plan"; `DECISIONS.md`, "ECS Phase 1 plan", step 10). Scheduling against `bevy_ecs` on
//! one thread and on all of them, speedup as threads are added, the 0.5 ms budget at 100,000 entities, and
//! what a move and a sparse read each cost, for G1's thresholds.
//!
//! Phase 7 runs the crowd measurements (speedup, overhead, storage costs and bands) at 10K, 100K and
//! 1M entities (`DECISIONS.md`, "ECS Phase 7, scale and platform proof"). The budget is a hard check at
//! 100K only, as Gate 1 set it, and reported at the other sizes. The small-systems comparison is sized
//! by its system count, not its entities, so it runs once.

use crate::{
    FLOOR, OVERHEAD_BUDGET_NS, SIZES, break_even, median, paired_ratio, percentile, rounds_for,
};
use std::hint::black_box;
use crate::clock::Instant;
use std::time::Duration;

/// Whether the lines that run on several threads run here. On the web, a world's workers start only
/// once the page's event loop turns, which a run that never yields doesn't allow, so the web runs the
/// one-thread lines (`DECISIONS.md`, "ECS Phase 7 step 4").
const MULTI: bool = cfg!(not(target_arch = "wasm32"));

/// How many small systems a frame runs, for "hundreds of small systems per frame".
const SMALL_SYSTEMS: u64 = 200;
/// How many rows each small system visits.
const ROWS_EACH: u64 = 20;
/// How long a paced frame waits, so workers run out of spins and sleep, as they do in a real game.
const FRAME: Duration = Duration::from_millis(16);

macro_rules! for_200 {
    ($m:ident) => {
        $m!(
            0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35
            36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63 64 65 66 67
            68 69 70 71 72 73 74 75 76 77 78 79 80 81 82 83 84 85 86 87 88 89 90 91 92 93 94 95 96 97 98 99
            100 101 102 103 104 105 106 107 108 109 110 111 112 113 114 115 116 117 118 119 120 121 122 123
            124 125 126 127 128 129 130 131 132 133 134 135 136 137 138 139 140 141 142 143 144 145 146 147
            148 149 150 151 152 153 154 155 156 157 158 159 160 161 162 163 164 165 166 167 168 169 170 171
            172 173 174 175 176 177 178 179 180 181 182 183 184 185 186 187 188 189 190 191 192 193 194 195
            196 197 198 199
        )
    };
}

mod ours {
    use super::{ROWS_EACH, SMALL_SYSTEMS};
    use engine_ecs::bundle::ConstShared;
    use engine_ecs::commands::Commands;
    use engine_ecs::component::{Component, Storage};
    use engine_ecs::entity::Entity;
    use engine_ecs::lod::{Band, LodInput, LodSettings, update_bands};
    use engine_ecs::query::Query;
    use engine_ecs::schedule::{IntoSystem, Phase, Phases, ResMut, Schedule};
    use engine_ecs::world::{Threads, World, WorldConfig};

    #[derive(Clone, Copy)]
    pub struct Small<const N: usize>(pub u64);
    impl<const N: usize> Component for Small<N> {}

    fn small_system<const N: usize>(mut rows: Query<&mut Small<N>>) {
        rows.for_each(|row| row.0 += 1);
    }

    pub fn world_on(threads: Threads) -> World {
        World::with_config(WorldConfig {
            threads,
            ..WorldConfig::default()
        })
        .unwrap()
    }

    pub fn small_systems(threads: Threads) -> (World, Schedule) {
        let mut world = world_on(threads);
        let mut schedule = Schedule::new();
        macro_rules! add {
            ($($n:literal)*) => {$(
                for _ in 0..ROWS_EACH {
                    world.spawn(Small::<$n>(0));
                }
                schedule.add(small_system::<$n>);
            )*};
        }
        for_200!(add);
        const _: () = assert!(SMALL_SYSTEMS == 200);
        schedule.build(&mut world).unwrap();
        (world, schedule)
    }

    #[derive(Clone, Copy)]
    pub struct Position(pub f64, pub f64);
    impl Component for Position {}
    #[derive(Clone, Copy)]
    pub struct Velocity(pub f64, pub f64);
    impl Component for Velocity {}
    #[derive(Clone, Copy)]
    pub struct Tag;
    impl Component for Tag {}

    /// Work per row, so a chunk takes long enough for threads to pay off.
    fn heavy(position: &mut Position, velocity: &Velocity) {
        let (mut x, mut y) = (position.0, position.1);
        for _ in 0..600 {
            x = (x + velocity.0).sqrt() + y * 0.5;
            y = (y + velocity.1).sqrt() + x * 0.25;
        }
        position.0 = x;
        position.1 = y;
    }

    pub fn crowd(threads: Threads, rows: u64) -> World {
        let mut world = world_on(threads);
        world.spawn_batch((0..rows).map(|i| (Position(i as f64, 1.0), Velocity(1.0, 0.5))));
        world
    }

    fn par_heavy(mut rows: Query<(&mut Position, &Velocity)>) {
        rows.par_for_each_chunk(|mut chunk| {
            for (position, velocity) in chunk.iter_mut() {
                heavy(position, velocity);
            }
        });
    }

    fn par_light(mut rows: Query<(&mut Position, &Velocity)>) {
        rows.par_for_each_chunk(|mut chunk| {
            for (position, velocity) in chunk.iter_mut() {
                position.0 += velocity.0;
                position.1 += velocity.1;
            }
        });
    }

    pub fn work_schedule(world: &mut World, is_heavy: bool) -> Schedule {
        let mut schedule = Schedule::new();
        if is_heavy {
            schedule.add(par_heavy);
        } else {
            schedule.add(par_light);
        }
        schedule.build(world).unwrap();
        schedule
    }

    fn idle_visit(mut rows: Query<&Position>) {
        rows.for_each_chunk(|chunk| {
            std::hint::black_box(chunk.len());
        });
    }

    fn flip_tags(
        mut rows: Query<(Entity, Option<&Tag>), engine_ecs::query::With<Velocity>>,
        mut commands: Commands,
        mut left: ResMut<u32>,
    ) {
        *left = 1000;
        rows.for_each_chunk(|mut chunk| {
            for (entity, tag) in chunk.iter_mut() {
                if *left == 0 {
                    return;
                }
                *left -= 1;
                if tag.is_some() {
                    commands.remove::<Tag>(entity);
                } else {
                    commands.insert(entity, Tag);
                }
            }
        });
    }

    /// The ECS's own cost at 100,000 rows, leaving out what a game's systems do with a row: 20 systems
    /// visiting every chunk across step and frame phases, and 1% of rows changing archetype each step (my
    /// judgment of a busy frame).
    pub fn overhead_frame(threads: Threads, rows: u64) -> (World, Phases) {
        let mut world = crowd(threads, rows);
        world.insert_resource(0u32);
        let mut phases = Phases::new();
        for index in 0..18 {
            let phase = Phase::ALL[index % Phase::ALL.len()];
            phases.add(phase, idle_visit.named(&format!("visit {index}")));
        }
        phases.add(Phase::PrePhysics, flip_tags);
        phases.add(Phase::Presentation, idle_visit.named("draw"));
        phases.build(&mut world).unwrap();
        (world, phases)
    }

    #[derive(Clone, Copy)]
    pub struct Sparse(pub u64);
    impl Component for Sparse {
        const STORAGE: Storage = Storage::Sparse;
    }

    pub fn lod_world(threads: Threads, rows: u32) -> (World, Schedule) {
        let mut world = world_on(threads);
        world.insert_resource(LodSettings::default());
        world.spawn_batch((0..rows).map(|i| {
            (
                LodInput {
                    distance: (i % 1000) as f32,
                    visible: i % 7 != 0,
                    importance: 1.0,
                },
                ConstShared::new(Band::High),
            )
        }));
        let mut schedule = Schedule::new();
        schedule.add(update_bands);
        schedule.build(&mut world).unwrap();
        (world, schedule)
    }
}

mod bv {
    use super::ROWS_EACH;
    use bevy_ecs::component::Component;
    use bevy_ecs::schedule::{Schedule, SystemExecutor};
    use bevy_ecs::system::Query;
    use bevy_ecs::world::World;

    #[derive(Component, Clone, Copy)]
    pub struct Small<const N: usize>(pub u64);

    fn small_system<const N: usize>(mut rows: Query<&mut Small<N>>) {
        for mut row in &mut rows {
            row.0 += 1;
        }
    }

    pub fn small_systems(executor: impl SystemExecutor + 'static) -> (World, Schedule) {
        let mut world = World::new();
        let mut schedule = Schedule::default();
        schedule.set_executor(executor);
        macro_rules! add {
            ($($n:literal)*) => {$(
                for _ in 0..ROWS_EACH {
                    world.spawn(Small::<$n>(0));
                }
                schedule.add_systems(small_system::<$n>);
            )*};
        }
        for_200!(add);
        (world, schedule)
    }
}

/// Times `run`, in nanoseconds.
fn timed(run: impl FnOnce()) -> f64 {
    let began = Instant::now();
    run();
    began.elapsed().as_nanos() as f64
}

/// A frame's time, per run, over frames spaced so workers sleep between them.
fn paced(frames: u32, mut run: impl FnMut()) -> (f64, f64) {
    let mut samples = Vec::with_capacity(frames as usize);
    for _ in 0..frames {
        // A page's main thread can't block, so on the web paced frames run back to back.
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::sleep(FRAME);
        samples.push(timed(&mut run));
    }
    (median(&samples), percentile(&samples, 0.99))
}

fn scheduling_against_bevy(rounds: u32) -> bool {
    use bevy_ecs::schedule::{MultiThreadedExecutor, SingleThreadedExecutor};
    use engine_ecs::world::Threads;
    let mut met = true;
    let systems = SMALL_SYSTEMS as f64;
    say!(
        "\nSmall systems: {SMALL_SYSTEMS} systems of {ROWS_EACH} rows, ns per system per frame"
    );
    say!("executor | engine-ecs | bevy_ecs | ratio | result");
    let cases: [(&str, Threads, bool); 2] = [
        ("one thread", Threads::Exactly(1), false),
        ("all cores, running flat out", Threads::PerCore, true),
    ];
    for (label, threads, multi) in cases {
        if multi && !MULTI {
            continue;
        }
        let (mut our_world, mut our_schedule) = ours::small_systems(threads);
        let (mut bevy_world, mut bevy_schedule) = if multi {
            bv::small_systems(MultiThreadedExecutor::new())
        } else {
            bv::small_systems(SingleThreadedExecutor::new())
        };
        // Warm passes: bevy builds its schedule on its first run.
        for _ in 0..20 {
            our_schedule.run(&mut our_world);
            bevy_schedule.run(&mut bevy_world);
        }
        let (mut our_times, mut bevy_times) = (Vec::new(), Vec::new());
        for round in 0..rounds {
            let mut first = || our_times.push(timed(|| our_schedule.run(&mut our_world)) / systems);
            let mut second =
                || bevy_times.push(timed(|| bevy_schedule.run(&mut bevy_world)) / systems);
            if round % 2 == 0 {
                first();
                second();
            } else {
                second();
                first();
            }
        }
        let ratio = paired_ratio(&our_times, &bevy_times);
        let ok = ratio <= FLOOR;
        met &= ok;
        say!(
            "{label} | {:.1} | {:.1} | {ratio:.2} | {}",
            median(&our_times),
            median(&bevy_times),
            if ok { "pass" } else { "MISS" }
        );
    }

    say!("\nThe same, one frame every 16 ms, so workers sleep between frames: us per frame");
    say!("executor | engine-ecs median | p99 | bevy_ecs median | p99");
    let frames = (rounds * 2).clamp(60, 240);
    let (mut our_world, mut our_schedule) = ours::small_systems(Threads::Exactly(1));
    let (mut bevy_world, mut bevy_schedule) = bv::small_systems(SingleThreadedExecutor::new());
    bevy_schedule.run(&mut bevy_world);
    let (ours_median, ours_p99) = paced(frames, || our_schedule.run(&mut our_world));
    let (bevy_median, bevy_p99) = paced(frames, || bevy_schedule.run(&mut bevy_world));
    say!(
        "one thread | {:.1} | {:.1} | {:.1} | {:.1}",
        ours_median / 1e3,
        ours_p99 / 1e3,
        bevy_median / 1e3,
        bevy_p99 / 1e3
    );
    if MULTI {
        let (mut our_world, mut our_schedule) = ours::small_systems(Threads::PerCore);
        let (mut bevy_world, mut bevy_schedule) = bv::small_systems(MultiThreadedExecutor::new());
        bevy_schedule.run(&mut bevy_world);
        let (ours_median, ours_p99) = paced(frames, || our_schedule.run(&mut our_world));
        let (bevy_median, bevy_p99) = paced(frames, || bevy_schedule.run(&mut bevy_world));
        say!(
            "all cores | {:.1} | {:.1} | {:.1} | {:.1}",
            ours_median / 1e3,
            ours_p99 / 1e3,
            bevy_median / 1e3,
            bevy_p99 / 1e3
        );
    }
    met
}

fn speedup(rounds: u32, rows: u64) {
    use engine_ecs::world::Threads;
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    for (label, is_heavy) in [
        ("heavy rows (about 5 us each)", true),
        ("light rows (about 1 ns each)", false),
    ] {
        say!("\nSpeedup with threads, par_for_each_chunk over {rows} {label}");
        say!("threads | ms per pass | speedup");
        let mut base = 0.0;
        for threads in [1, 2, 4, 8, 12, 16, cores] {
            if threads > cores {
                continue;
            }
            let mut world = ours::crowd(Threads::Exactly(threads), rows);
            let mut schedule = ours::work_schedule(&mut world, is_heavy);
            world.start_threads();
            while world.threads_started() < threads {
                std::thread::yield_now();
            }
            schedule.run(&mut world);
            let mut samples = Vec::new();
            for _ in 0..rounds.min(41) {
                samples.push(timed(|| schedule.run(&mut world)));
            }
            let took = median(&samples);
            if threads == 1 {
                base = took;
            }
            say!("{threads} | {:.3} | {:.2}", took / 1e6, base / took);
        }
    }
}

/// The budget is a hard check at 100K only (Gate 1); at other sizes it's reported.
fn overhead(rounds: u32, rows: u64) -> bool {
    use engine_ecs::world::Threads;
    let gated = rows == 100_000;
    say!(
        "\nECS overhead at {rows} entities: 20 systems visiting every chunk, 1% of rows changing archetype{}",
        if gated { "" } else { " (reported, not gated)" }
    );
    say!("threads | step and frame, median ms | p99 ms | budget");
    let frames = (rounds * 2).clamp(60, 240);
    let mut met = true;
    for (label, threads) in [
        ("one", Threads::Exactly(1)),
        ("all cores", Threads::PerCore),
    ] {
        if label != "one" && !MULTI {
            continue;
        }
        let (mut world, mut phases) = ours::overhead_frame(threads, rows);
        phases.run_step(&mut world);
        phases.run_frame(&mut world);
        let (took, p99) = paced(frames, || {
            phases.run_step(&mut world);
            phases.run_frame(&mut world);
        });
        let ok = took <= OVERHEAD_BUDGET_NS;
        if gated {
            met &= ok;
        }
        say!(
            "{label} | {:.3} | {:.3} | {}",
            took / 1e6,
            p99 / 1e6,
            if ok { "pass" } else { "OVER" }
        );
    }
    met
}

fn storage_costs(rounds: u32, rows: u64) {
    use engine_ecs::commands::CommandBuffer;
    use engine_ecs::entity::Entity;
    use engine_ecs::query::QueryState;
    use engine_ecs::world::Threads;
    use ours::{Position, Sparse, Tag, Velocity, world_on};

    let rows_made = rows;
    #[derive(Clone, Copy)]
    struct Chunked(u64);
    impl engine_ecs::component::Component for Chunked {}

    let mut world = world_on(Threads::Exactly(1));
    world.spawn_batch((0..rows_made).map(|i| {
        (
            Position(i as f64, 1.0),
            Velocity(1.0, 0.5),
            Chunked(i),
            Sparse(i),
        )
    }));
    // The sparse values above need their own inserts, which the bundle did as it spawned them.
    let mut chunked = QueryState::<&Chunked>::new(&mut world);
    let mut sparse = QueryState::<&Sparse>::new(&mut world);
    let (mut read_chunked, mut read_sparse) = (Vec::new(), Vec::new());
    for _ in 0..rounds.min(41) {
        read_chunked.push(
            timed(|| {
                chunked.for_each(&mut world, |row| {
                    black_box(row.0);
                })
            }) / rows_made as f64,
        );
        read_sparse.push(
            timed(|| {
                sparse.for_each(&mut world, |row| {
                    black_box(row.0);
                })
            }) / rows_made as f64,
        );
    }
    let (read_chunked, read_sparse) = (median(&read_chunked), median(&read_sparse));

    // A change: one add or one remove, each measured as half of the pair.
    let changes = rows_made;
    let mut world = world_on(Threads::Exactly(1));
    let entities: Vec<Entity> = (0..changes)
        .map(|i| world.spawn((Position(i as f64, 1.0), Velocity(1.0, 0.5))))
        .collect();
    let (mut move_cost, mut sparse_cost) = (Vec::new(), Vec::new());
    for _ in 0..rounds.min(41) {
        move_cost.push(
            timed(|| {
                for entity in &entities {
                    world.insert(*entity, Tag);
                }
                for entity in &entities {
                    world.remove::<Tag>(*entity);
                }
            }) / (changes * 2) as f64,
        );
        sparse_cost.push(
            timed(|| {
                for entity in &entities {
                    world.insert(*entity, Sparse(1));
                }
                for entity in &entities {
                    world.remove::<Sparse>(*entity);
                }
            }) / (changes * 2) as f64,
        );
    }
    let (move_cost, sparse_cost) = (median(&move_cost), median(&sparse_cost));
    black_box(CommandBuffer::new());
    say!("\nWhat G1's thresholds weigh at {rows_made} rows, ns");
    say!("read a row, chunked | {read_chunked:.2}");
    say!("read a row, sparse | {read_sparse:.2}");
    say!("add or remove, moving a row | {move_cost:.1}");
    say!("add or remove, sparse | {sparse_cost:.1}");
    let extra = read_sparse - read_chunked;
    let saved = move_cost - sparse_cost;
    say!(
        "break-even, read once a step at 60 Hz: {:.2} changes per row per second",
        break_even(60.0, extra, saved)
    );
    say!(
        "break-even as visits per change: {:.1}",
        saved / extra.max(f64::EPSILON)
    );
}

fn lod_cost(rounds: u32, rows: u64) {
    use engine_ecs::world::Threads;
    let (mut world, mut schedule) = ours::lod_world(Threads::Exactly(1), rows as u32);
    schedule.run(&mut world);
    let mut samples = Vec::new();
    for _ in 0..rounds.min(21) {
        samples.push(timed(|| schedule.run(&mut world)));
    }
    say!(
        "\nupdate_bands over {rows} rows, with the default maximum counts: {:.2} ms a run",
        median(&samples) / 1e6
    );
}

/// Runs every Phase 1 measurement, returning whether the hard checks hold: scheduling within 10% of
/// `bevy_ecs`, and the budget.
///
/// Each size takes [`rounds_for`] rounds unless `rounds` overrides them; the small-systems comparison
/// takes the 10K count.
pub fn run(rounds: Option<u32>) -> bool {
    let mut met = run_small_systems(rounds.unwrap_or_else(|| rounds_for(SIZES[0])));
    for rows in SIZES {
        met &= run_size(rows, rounds.unwrap_or_else(|| rounds_for(rows)));
    }
    met
}

/// The small-systems comparison against `bevy_ecs`; true if within 10%.
pub fn run_small_systems(rounds: u32) -> bool {
    scheduling_against_bevy(rounds)
}

/// The crowd measurements at one size; true unless the gated budget was missed.
pub fn run_size(rows: u64, rounds: u32) -> bool {
    if MULTI {
        speedup(rounds, rows);
    }
    let met = overhead(rounds, rows);
    storage_costs(rounds, rows);
    lod_cost(rounds, rows);
    met
}
