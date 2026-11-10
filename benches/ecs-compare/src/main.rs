//! `cargo xtask bench-ecs`: times `engine-ecs` against `bevy_ecs` and `hecs` on this machine.
//!
//! Every scenario runs at 10K, 100K and 1M entities, with 101, 31 and 11 rounds (`DECISIONS.md`, "ECS
//! Phase 7, scale and platform proof").
//!
//! Each round times every ECS once, one after another, so all of them see the same machine load,
//! and a scenario's times are medians over rounds, in nanoseconds per operation. Its ratio to
//! `bevy_ecs`, which decides its target, is the median of each round's own ratio. Iteration gets
//! an untimed warm pass first, so a first touch of cold memory doesn't count. Which ECS goes first
//! rotates each round. Arguments:
//! `--rounds <n>`, `--save` (make this run the device's baseline), `--check` (compare with it),
//! `--device <name>`, `--build <native|web-single|web-threaded>` (whose baseline; default native), `--chunks` (also compare chunk sizes), `--scheduling` (Phase 1's measurements
//! in `scheduling.rs`, instead of the rest), `--relations` (Phase 2's relation-heavy benchmark
//! against `flecs_ecs`, in `relations.rs`, instead of the rest) and `--snapshots` (Phase 3's
//! snapshot, save, restore and template measurements, engine-only, in `snapshots.rs`, instead of the
//! rest) and `--budgets` (Phase 7's agent query and warm restart against their budgets, in
//! `budgets.rs`).

#![allow(dead_code)] // The components hold data that only the timed loops touch.

mod budgets;
mod relations;
mod scheduling;
mod snapshots;

use ecs_compare::{
    REGRESSION, SIZES, Target, baseline_key, fails_check, format_baseline, median, meets,
    paired_ratio, parse_baseline, passes_for, regressions, rounds_for,
};
use std::hint::black_box;
use std::time::Instant;

#[allow(dead_code)]
mod ours {
    use engine_ecs::component::Component;

    #[derive(Clone, Copy)]
    pub struct Position(pub f64, pub f64);
    impl Component for Position {}

    #[derive(Clone, Copy)]
    pub struct Velocity(pub f64, pub f64);
    impl Component for Velocity {}

    #[derive(Clone, Copy)]
    pub struct Extra(pub u64);
    impl Component for Extra {}

    #[derive(Clone, Copy)]
    pub struct Other(pub u64);
    impl Component for Other {}

    /// Enableable, so turning it off moves nothing.
    #[derive(Clone, Copy)]
    pub struct Toggle(pub u64);
    impl Component for Toggle {
        const ENABLEABLE: bool = true;
    }
}

#[allow(dead_code)]
mod bv {
    use bevy_ecs::component::Component;

    #[derive(Component, Clone, Copy)]
    pub struct Position(pub f64, pub f64);

    #[derive(Component, Clone, Copy)]
    pub struct Velocity(pub f64, pub f64);

    #[derive(Component, Clone, Copy)]
    pub struct Extra(pub u64);

    #[derive(Component, Clone, Copy)]
    pub struct Other(pub u64);
}

/// The plain data the `hecs` scenarios use, since it takes any `Send + Sync + 'static` type.
#[allow(dead_code)]
mod he {
    #[derive(Clone, Copy)]
    pub struct Position(pub f64, pub f64);
    #[derive(Clone, Copy)]
    pub struct Velocity(pub f64, pub f64);
    #[derive(Clone, Copy)]
    pub struct Extra(pub u64);
}

/// Times one call, in nanoseconds per operation.
fn time(operations: u64, run: impl FnOnce()) -> f64 {
    let begun = Instant::now();
    run();
    begun.elapsed().as_secs_f64() * 1e9 / operations as f64
}

fn insert_ours(n: u64) -> f64 {
    let mut world = engine_ecs::world::World::new();
    let ns = time(n, || {
        for i in 0..n {
            black_box(world.spawn((ours::Position(i as f64, 0.0), ours::Velocity(1.0, 0.0))));
        }
    });
    black_box(&world);
    ns
}

fn insert_bevy(n: u64) -> f64 {
    let mut world = bevy_ecs::world::World::new();
    let ns = time(n, || {
        for i in 0..n {
            black_box(
                world
                    .spawn((bv::Position(i as f64, 0.0), bv::Velocity(1.0, 0.0)))
                    .id(),
            );
        }
    });
    black_box(&world);
    ns
}

fn insert_hecs(n: u64) -> f64 {
    let mut world = hecs::World::new();
    let ns = time(n, || {
        for i in 0..n {
            black_box(world.spawn((he::Position(i as f64, 0.0), he::Velocity(1.0, 0.0))));
        }
    });
    black_box(&world);
    ns
}

fn batch_ours(n: u64) -> f64 {
    let mut world = engine_ecs::world::World::new();
    let ns = time(n, || {
        black_box(world.spawn_batch(
            (0..n).map(|i| (ours::Position(i as f64, 0.0), ours::Velocity(1.0, 0.0))),
        ));
    });
    black_box(&world);
    ns
}

fn batch_bevy(n: u64) -> f64 {
    let mut world = bevy_ecs::world::World::new();
    let ns = time(n, || {
        world.spawn_batch((0..n).map(|i| (bv::Position(i as f64, 0.0), bv::Velocity(1.0, 0.0))));
    });
    black_box(&world);
    ns
}

fn iterate_ours(
    world: &mut engine_ecs::world::World,
    query: &mut engine_ecs::query::QueryState<(
        &'static mut ours::Position,
        &'static ours::Velocity,
    )>,
    n: u64,
) -> f64 {
    let passes = passes_for(n);
    time(n * passes, || {
        for _ in 0..passes {
            query.for_each_chunk(world, |mut chunk| {
                for (p, v) in chunk.iter_mut() {
                    p.0 += v.0;
                    p.1 += v.1;
                }
            });
        }
    })
}

fn iterate_bevy(
    world: &mut bevy_ecs::world::World,
    query: &mut bevy_ecs::query::QueryState<(&'static mut bv::Position, &'static bv::Velocity)>,
    n: u64,
) -> f64 {
    let passes = passes_for(n);
    time(n * passes, || {
        for _ in 0..passes {
            for (mut p, v) in query.iter_mut(world) {
                p.0 += v.0;
                p.1 += v.1;
            }
        }
    })
}

fn iterate_hecs(world: &mut hecs::World, n: u64) -> f64 {
    let passes = passes_for(n);
    time(n * passes, || {
        for _ in 0..passes {
            for (p, v) in world.query_mut::<(&mut he::Position, &he::Velocity)>() {
                p.0 += v.0;
                p.1 += v.1;
            }
        }
    })
}

/// One add and one remove each, per entity: both directions of an archetype move.
fn add_remove_ours(n: u64) -> f64 {
    let mut world = engine_ecs::world::World::new();
    let made = world.spawn_batch((0..n).map(|i| ours::Position(i as f64, 0.0)));
    time(n * 2, || {
        for e in &made {
            world.insert(*e, ours::Extra(1));
        }
        for e in &made {
            black_box(world.remove::<ours::Extra>(*e));
        }
    })
}

fn add_remove_bevy(n: u64) -> f64 {
    let mut world = bevy_ecs::world::World::new();
    let made: Vec<_> = world
        .spawn_batch((0..n).map(|i| bv::Position(i as f64, 0.0)))
        .collect();
    time(n * 2, || {
        for e in &made {
            world.entity_mut(*e).insert(bv::Extra(1));
        }
        for e in &made {
            world.entity_mut(*e).remove::<bv::Extra>();
        }
    })
}

fn add_remove_hecs(n: u64) -> f64 {
    let mut world = hecs::World::new();
    let made: Vec<_> = (0..n)
        .map(|i| world.spawn((he::Position(i as f64, 0.0),)))
        .collect();
    time(n * 2, || {
        for e in &made {
            world.insert_one(*e, he::Extra(1)).unwrap();
        }
        for e in &made {
            black_box(world.remove_one::<he::Extra>(*e).unwrap());
        }
    })
}

/// The plan's answer to the same need: turning a component off and on with enable bits.
fn toggle_ours(n: u64) -> f64 {
    let mut world = engine_ecs::world::World::new();
    let made = world.spawn_batch((0..n).map(|i| (ours::Position(i as f64, 0.0), ours::Toggle(1))));
    time(n * 2, || {
        for e in &made {
            world.set_enabled::<ours::Toggle>(*e, false);
        }
        for e in &made {
            world.set_enabled::<ours::Toggle>(*e, true);
        }
    })
}

/// Two separate adds and then two removes per entity, each pair recorded then applied. Coalescing
/// makes each pair one move. Both ECSs run a warm-up cycle first, so buffers have the capacity a
/// game's would by its second frame, and only the second cycle is timed.
fn commands_ours(n: u64) -> f64 {
    let mut world = engine_ecs::world::World::new();
    let made = world.spawn_batch((0..n).map(|i| ours::Position(i as f64, 0.0)));
    let mut buffer = engine_ecs::commands::CommandBuffer::new();
    let mut cycle = || {
        for e in &made {
            buffer.insert(*e, ours::Extra(1));
            buffer.insert(*e, ours::Other(2));
        }
        black_box(world.apply(&mut buffer));
        for e in &made {
            buffer.remove::<ours::Extra>(*e);
            buffer.remove::<ours::Other>(*e);
        }
        black_box(world.apply(&mut buffer));
    };
    cycle();
    time(n * 4, cycle)
}

fn commands_bevy(n: u64) -> f64 {
    use bevy_ecs::system::Commands;
    use bevy_ecs::world::CommandQueue;
    let mut world = bevy_ecs::world::World::new();
    let made: Vec<_> = world
        .spawn_batch((0..n).map(|i| bv::Position(i as f64, 0.0)))
        .collect();
    let mut queue = CommandQueue::default();
    let mut cycle = || {
        let mut commands = Commands::new(&mut queue, &world);
        for e in &made {
            commands.entity(*e).insert(bv::Extra(1));
            commands.entity(*e).insert(bv::Other(2));
        }
        queue.apply(&mut world);
        let mut commands = Commands::new(&mut queue, &world);
        for e in &made {
            commands.entity(*e).remove::<bv::Extra>();
            commands.entity(*e).remove::<bv::Other>();
        }
        queue.apply(&mut world);
    };
    cycle();
    time(n * 4, cycle)
}

macro_rules! fragmented {
    ($($name:ident)*) => {
        mod frag_ours {
            use engine_ecs::component::Component;
            #[derive(Clone, Copy)]
            pub struct Data(pub f64);
            impl Component for Data {}
            $(#[derive(Clone, Copy)] pub struct $name(pub f64); impl Component for $name {})*
            pub fn fill(world: &mut engine_ecs::world::World) {
                $(for _ in 0..20 { world.spawn(($name(0.0), Data(1.0))); })*
            }
        }
        mod frag_bevy {
            use bevy_ecs::component::Component;
            #[derive(Component, Clone, Copy)]
            pub struct Data(pub f64);
            $(#[derive(Component, Clone, Copy)] pub struct $name(pub f64);)*
            pub fn fill(world: &mut bevy_ecs::world::World) {
                $(for _ in 0..20 { world.spawn(($name(0.0), Data(1.0))); })*
            }
        }
        mod frag_hecs {
            #[derive(Clone, Copy)]
            pub struct Data(pub f64);
            $(#[derive(Clone, Copy)] pub struct $name(pub f64);)*
            pub fn fill(world: &mut hecs::World) {
                $(for _ in 0..20 { world.spawn(($name(0.0), Data(1.0))); })*
            }
        }
    };
}

fragmented!(A B C D E F G H I J K L M N O P Q R S T U V W X Y Z);

/// 26 archetypes of 20 entities each.
const FRAGMENTED_ROWS: u64 = 26 * 20;

macro_rules! markers {
    ($($bit:literal $name:ident)*) => {
        /// The scaled fragmented scenario's worlds: `size / 20` archetypes of 20, each a combination of
        /// 16 markers (`DECISIONS.md`, "ECS Phase 7 step 1, fragmented at scale").
        mod mark_ours {
            use engine_ecs::component::Component;
            $(#[derive(Clone, Copy)] pub struct $name; impl Component for $name {})*
            pub fn fill(world: &mut engine_ecs::world::World, size: u64) {
                for archetype in 0..ecs_compare::fragment_archetypes(size) {
                    for _ in 0..ecs_compare::FRAGMENT_ROWS {
                        let e = world.spawn((super::frag_ours::Data(1.0),));
                        for bit in ecs_compare::marker_bits(archetype) {
                            match bit {
                                $($bit => world.insert(e, $name),)*
                                _ => unreachable!(),
                            }
                        }
                    }
                }
            }
        }
        mod mark_bevy {
            use bevy_ecs::component::Component;
            $(#[derive(Component, Clone, Copy)] pub struct $name;)*
            pub fn fill(world: &mut bevy_ecs::world::World, size: u64) {
                for archetype in 0..ecs_compare::fragment_archetypes(size) {
                    for _ in 0..ecs_compare::FRAGMENT_ROWS {
                        let mut e = world.spawn(super::frag_bevy::Data(1.0));
                        for bit in ecs_compare::marker_bits(archetype) {
                            match bit {
                                $($bit => { e.insert($name); })*
                                _ => unreachable!(),
                            }
                        }
                    }
                }
            }
        }
        mod mark_hecs {
            $(#[derive(Clone, Copy)] pub struct $name;)*
            pub fn fill(world: &mut hecs::World, size: u64) {
                for archetype in 0..ecs_compare::fragment_archetypes(size) {
                    for _ in 0..ecs_compare::FRAGMENT_ROWS {
                        let e = world.spawn((super::frag_hecs::Data(1.0),));
                        for bit in ecs_compare::marker_bits(archetype) {
                            match bit {
                                $($bit => world.insert_one(e, $name).unwrap(),)*
                                _ => unreachable!(),
                            }
                        }
                    }
                }
            }
        }
    };
}

markers!(0 M0 1 M1 2 M2 3 M3 4 M4 5 M5 6 M6 7 M7 8 M8 9 M9 10 M10 11 M11 12 M12 13 M13 14 M14 15 M15);

/// Times enough passes over a fragmented world of `rows` rows for the clock to resolve them.
fn fragmented_sample(rows: u64, mut pass: impl FnMut()) -> f64 {
    let passes = passes_for(rows);
    time(rows * passes, || {
        for _ in 0..passes {
            pass();
        }
    })
}

/// One scenario's samples from each ECS, in nanoseconds per operation.
#[derive(Default)]
struct Samples {
    ours: Vec<f64>,
    bevy: Vec<f64>,
    hecs: Vec<f64>,
}

struct Scenario {
    name: String,
    target: Target,
    samples: Samples,
}

fn scenario(name: impl Into<String>, target: Target) -> Scenario {
    Scenario {
        name: name.into(),
        target,
        samples: Samples::default(),
    }
}

/// Runs the three ECSs' samples, starting from a different one each round.
fn rotate(round: usize, runs: [&mut dyn FnMut(); 3]) {
    for i in 0..runs.len() {
        runs[(round + i) % 3]();
    }
}

/// The fragmented scenario's three worlds and their queries.
struct Fragmented {
    rows: u64,
    ours: engine_ecs::world::World,
    ours_query: engine_ecs::query::QueryState<&'static mut frag_ours::Data>,
    bevy: bevy_ecs::world::World,
    bevy_query: bevy_ecs::query::QueryState<&'static mut frag_bevy::Data>,
    hecs: hecs::World,
}

impl Fragmented {
    /// The original: 26 archetypes of 20.
    fn letters() -> Fragmented {
        let mut ours = engine_ecs::world::World::new();
        frag_ours::fill(&mut ours);
        let mut bevy = bevy_ecs::world::World::new();
        frag_bevy::fill(&mut bevy);
        let mut hecs = hecs::World::new();
        frag_hecs::fill(&mut hecs);
        Fragmented::around(FRAGMENTED_ROWS, ours, bevy, hecs)
    }

    /// `size / 20` archetypes of 20, from the markers.
    fn scaled(size: u64) -> Fragmented {
        let mut ours = engine_ecs::world::World::new();
        mark_ours::fill(&mut ours, size);
        let mut bevy = bevy_ecs::world::World::new();
        mark_bevy::fill(&mut bevy, size);
        let mut hecs = hecs::World::new();
        mark_hecs::fill(&mut hecs, size);
        Fragmented::around(size, ours, bevy, hecs)
    }

    fn around(
        rows: u64,
        mut ours: engine_ecs::world::World,
        mut bevy: bevy_ecs::world::World,
        hecs: hecs::World,
    ) -> Fragmented {
        let ours_query = engine_ecs::query::QueryState::<&mut frag_ours::Data>::new(&mut ours);
        let bevy_query = bevy.query::<&mut frag_bevy::Data>();
        Fragmented {
            rows,
            ours,
            ours_query,
            bevy,
            bevy_query,
            hecs,
        }
    }

    /// One sample of each ECS, after an untimed warm pass.
    fn sample(&mut self, order: usize, s: &mut Samples) {
        let rows = self.rows;
        let Fragmented {
            ours,
            ours_query,
            bevy,
            bevy_query,
            hecs,
            ..
        } = self;
        rotate(
            order,
            [
                &mut || {
                    let mut pass = || {
                        ours_query.for_each_chunk(ours, |mut chunk| {
                            for d in chunk.iter_mut() {
                                d.0 *= 1.000_001;
                            }
                        });
                    };
                    pass();
                    s.ours.push(fragmented_sample(rows, pass));
                },
                &mut || {
                    let mut pass = || {
                        for mut d in bevy_query.iter_mut(bevy) {
                            d.0 *= 1.000_001;
                        }
                    };
                    pass();
                    s.bevy.push(fragmented_sample(rows, pass));
                },
                &mut || {
                    let mut pass = || {
                        for d in hecs.query_mut::<&mut frag_hecs::Data>() {
                            d.0 *= 1.000_001;
                        }
                    };
                    pass();
                    s.hecs.push(fragmented_sample(rows, pass));
                },
            ],
        );
    }
}

/// Runs every scenario at every size in [`SIZES`], one sample of each ECS at a time, with
/// [`rounds_for`] rounds at each size unless `rounds` overrides them. The original fragmented 520 runs
/// with the smallest size.
fn run_all(rounds: Option<u32>) -> Vec<Scenario> {
    let mut all = Vec::new();
    for (at, n) in SIZES.iter().copied().enumerate() {
        let rounds = rounds.unwrap_or_else(|| rounds_for(n));
        let mut insert = scenario(format!("insert {n}"), Target::Match);
        let mut batch = scenario(format!("insert-batch {n}"), Target::Match);
        let mut iterate = scenario(format!("iterate {n}"), Target::Match);
        let mut fragmented = scenario(format!("fragmented {n}"), Target::Match);
        let mut letters = scenario("fragmented 520", Target::Match);
        let mut add_remove = scenario(format!("add-remove {n}"), Target::Match);
        let mut toggle = scenario(format!("toggle-vs-add-remove {n}"), Target::Beat);
        let mut commands = scenario(format!("commands-coalesced {n}"), Target::Beat);

        // Worlds to iterate over are made once a size, as a game's would be.
        eprintln!("size {n}: making the worlds");
        let mut ours_world = engine_ecs::world::World::new();
        ours_world.spawn_batch(
            (0..n).map(|i| (ours::Position(i as f64, 0.0), ours::Velocity(1.0, 0.0))),
        );
        let mut ours_query = engine_ecs::query::QueryState::new(&mut ours_world);
        let mut bevy_world = bevy_ecs::world::World::new();
        bevy_world.spawn_batch((0..n).map(|i| (bv::Position(i as f64, 0.0), bv::Velocity(1.0, 0.0))));
        let mut bevy_query = bevy_world.query::<(&mut bv::Position, &bv::Velocity)>();
        let mut hecs_world = hecs::World::new();
        for i in 0..n {
            hecs_world.spawn((he::Position(i as f64, 0.0), he::Velocity(1.0, 0.0)));
        }
        let mut scaled = Fragmented::scaled(n);
        let mut original = (at == 0).then(Fragmented::letters);

        for round in 0..rounds {
            eprint!("\rsize {n}: round {}/{rounds}", round + 1);
            let order = round as usize;
            let s = &mut insert.samples;
            rotate(
                order,
                [
                    &mut || s.ours.push(insert_ours(n)),
                    &mut || s.bevy.push(insert_bevy(n)),
                    &mut || s.hecs.push(insert_hecs(n)),
                ],
            );
            let s = &mut batch.samples;
            rotate(
                order,
                [
                    &mut || s.ours.push(batch_ours(n)),
                    &mut || s.bevy.push(batch_bevy(n)),
                    &mut || {},
                ],
            );
            let s = &mut iterate.samples;
            rotate(
                order,
                [
                    &mut || {
                        iterate_ours(&mut ours_world, &mut ours_query, n);
                        s.ours.push(iterate_ours(&mut ours_world, &mut ours_query, n));
                    },
                    &mut || {
                        iterate_bevy(&mut bevy_world, &mut bevy_query, n);
                        s.bevy.push(iterate_bevy(&mut bevy_world, &mut bevy_query, n));
                    },
                    &mut || {
                        iterate_hecs(&mut hecs_world, n);
                        s.hecs.push(iterate_hecs(&mut hecs_world, n));
                    },
                ],
            );
            scaled.sample(order, &mut fragmented.samples);
            if let Some(original) = &mut original {
                original.sample(order, &mut letters.samples);
            }
            let s = &mut add_remove.samples;
            rotate(
                order,
                [
                    &mut || s.ours.push(add_remove_ours(n)),
                    &mut || s.bevy.push(add_remove_bevy(n)),
                    &mut || s.hecs.push(add_remove_hecs(n)),
                ],
            );
            let s = &mut toggle.samples;
            rotate(
                order,
                [
                    &mut || s.ours.push(toggle_ours(n)),
                    &mut || s.bevy.push(add_remove_bevy(n)),
                    &mut || {},
                ],
            );
            let s = &mut commands.samples;
            rotate(
                order,
                [
                    &mut || s.ours.push(commands_ours(n)),
                    &mut || s.bevy.push(commands_bevy(n)),
                    &mut || {},
                ],
            );
        }
        eprintln!();
        all.extend([insert, batch, iterate, fragmented]);
        if original.is_some() {
            all.push(letters);
        }
        all.extend([add_remove, toggle, commands]);
    }
    all
}

/// Prints each chunk size's cost for the plan's "benchmarked in Phase 0".
fn compare_chunks(rounds: u32) {
    const N: u64 = 100_000;
    println!(
        "chunk bytes | insert ns | iterate ns | add-remove ns | rows per chunk | chunks | MiB"
    );
    for chunk_bytes in [4096, 8192, 16_384, 32_768, 65_536] {
        let config = engine_ecs::world::WorldConfig {
            chunk_bytes,
            ..Default::default()
        };
        let (mut insert, mut iterate, mut moves) = (Vec::new(), Vec::new(), Vec::new());
        let mut shape = (0, 0);
        for _ in 0..rounds {
            let mut world = engine_ecs::world::World::with_config(config).unwrap();
            insert.push(time(N, || {
                for i in 0..N {
                    black_box(
                        world.spawn((ours::Position(i as f64, 0.0), ours::Velocity(1.0, 0.0))),
                    );
                }
            }));
            let mut query = engine_ecs::query::QueryState::new(&mut world);
            iterate.push(iterate_ours(&mut world, &mut query, N));
            let stats = world.chunk_stats();
            shape = (stats[0].capacity, stats.len());

            let mut world = engine_ecs::world::World::with_config(config).unwrap();
            let made = world.spawn_batch((0..10_000u64).map(|i| ours::Position(i as f64, 0.0)));
            moves.push(time(20_000, || {
                for e in &made {
                    world.insert(*e, ours::Extra(1));
                }
                for e in &made {
                    black_box(world.remove::<ours::Extra>(*e));
                }
            }));
        }
        let mib = shape.1 as f64 * f64::from(chunk_bytes) / (1024.0 * 1024.0);
        println!(
            "{chunk_bytes} | {:.2} | {:.3} | {:.2} | {} | {} | {mib:.1}",
            median(&insert),
            median(&iterate),
            median(&moves),
            shape.0,
            shape.1
        );
    }
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).cloned()
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // A warm restart's child (`--budgets`): restore and exit.
    if args.iter().any(|a| a == engine_reload::warm::RESTORE_FLAG) {
        return budgets::restore_child(&args);
    }
    // `--rounds` overrides each size's own count; the chunk-size comparison takes it or 101.
    let rounds_given: Option<u32> =
        arg_value(&args, "--rounds").map(|r| r.parse().expect("a round count"));
    let rounds = rounds_given.unwrap_or(101);
    let rounds_said = match rounds_given {
        Some(rounds) => format!("{rounds} at every size"),
        None => SIZES
            .map(|n| format!("{} at {n}", rounds_for(n)))
            .join(", "),
    };
    let device = arg_value(&args, "--device")
        .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
        .unwrap_or_else(|| "unknown-device".to_owned());
    // Which build this is: `native` here; the web page passes its own (`DECISIONS.md`, "ECS Phase 7").
    let build = arg_value(&args, "--build").unwrap_or_else(|| "native".to_owned());
    let path = format!(
        "{}/baselines/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        baseline_key(&device, &build)
    );

    if args.iter().any(|a| a == "--relations") {
        let met = relations::run(rounds_given);
        println!(
            "
rounds: {rounds_said}; device: {device}; build: {build}"
        );
        return if met {
            println!("All gated lines met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated lines missed.");
            std::process::ExitCode::FAILURE
        };
    }

    if args.iter().any(|a| a == "--snapshots") {
        let met = snapshots::run(rounds_given);
        println!("
rounds: {rounds_said}; device: {device}; build: {build}");
        return if met {
            println!("All gated lines met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated lines missed.");
            std::process::ExitCode::FAILURE
        };
    }

    if args.iter().any(|a| a == "--budgets") {
        let met = budgets::run(rounds_given);
        println!("\nrounds: {rounds_said}; device: {device}; build: {build}");
        return if met {
            println!("All gated budgets met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated budgets missed.");
            std::process::ExitCode::FAILURE
        };
    }

    if args.iter().any(|a| a == "--scheduling") {
        let met = scheduling::run(rounds_given);
        println!("\nrounds: {rounds_said}; device: {device}; build: {build}");
        return if met {
            println!("All hard checks met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Hard checks missed.");
            std::process::ExitCode::FAILURE
        };
    }

    let scenarios = run_all(rounds_given);
    println!("scenario | engine-ecs ns | bevy_ecs ns | ratio | hecs ns | target | result");
    let mut passed = true;
    let mut lines = Vec::new();
    for s in &scenarios {
        let ours = median(&s.samples.ours);
        let bevy = median(&s.samples.bevy);
        let ratio = paired_ratio(&s.samples.ours, &s.samples.bevy);
        let ok = meets(s.target, ratio);
        passed &= ok;
        let hecs = if s.samples.hecs.is_empty() {
            "-".to_owned()
        } else {
            format!("{:.3}", median(&s.samples.hecs))
        };
        println!(
            "{} | {ours:.3} | {bevy:.3} | {:.2} | {hecs} | {:?} | {}",
            s.name,
            ratio,
            s.target,
            if ok { "pass" } else { "MISS" }
        );
        lines.push((s.name.clone(), ours));
    }

    if args.iter().any(|a| a == "--chunks") {
        compare_chunks(rounds.min(25));
    }

    if args.iter().any(|a| a == "--check") {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let slower = regressions(&parse_baseline(&text), &lines);
                for (name, ratio) in &slower {
                    if fails_check(name) {
                        println!(
                            "REGRESSION: {name} is {ratio:.2}x its baseline (limit {REGRESSION})"
                        );
                        passed = false;
                    } else {
                        println!(
                            "report only: {name} is {ratio:.2}x its baseline (limit {REGRESSION})"
                        );
                    }
                }
            }
            Err(error) => {
                println!("no baseline at {path}: {error}");
                passed = false;
            }
        }
    }
    if args.iter().any(|a| a == "--save") {
        std::fs::create_dir_all(format!("{}/baselines", env!("CARGO_MANIFEST_DIR"))).unwrap();
        std::fs::write(&path, format_baseline(&lines)).unwrap();
        println!("saved {path}");
    }

    println!("rounds: {rounds_said}; device: {device}; build: {build}");
    if passed {
        println!("All targets met.");
        std::process::ExitCode::SUCCESS
    } else {
        println!("Targets missed.");
        std::process::ExitCode::FAILURE
    }
}
