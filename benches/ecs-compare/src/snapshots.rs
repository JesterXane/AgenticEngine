//! `--snapshots`: Phase 3's measurements, engine-only (`DECISIONS.md`, "ECS snapshot benchmarks, step
//! 12"). 10K, 100K and 1M entities (`DECISIONS.md`, "ECS Phase 7, scale and platform proof") over three
//! archetypes with reflected `Position`, `Velocity` and `Health`.
//!
//! - **delta** (gated): a delta snapshot with 0, 1, 10, 50 and 100% of entities changed. The changed
//!   entities are a run at the start of each archetype, in chunk order, so 1% of entities touches
//!   about 1% of chunks. A 1% delta must cost under 5% of a base, and a 0% delta under 1%; the other
//!   points are reported.
//! - **base** (reported): a base snapshot of the whole world.
//! - **save** and **load** (reported): the whole world's save, and loading it into a fresh world, with
//!   bytes per entity.
//! - **restore** (reported): restoring a snapshot 59 deltas after its base, each delta 1% changed.
//! - **template spawn** (reported): as many entities as the world holds, from a template, against `spawn_batch` of the same
//!   typed bundle.
//!
//! Each point is a median over rounds, in milliseconds. Each size takes `rounds_for` rounds unless
//! `--rounds` overrides them.

use ecs_compare::{SIZES, median, rounds_for};
use engine_ecs::entity::Entity;
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use std::hint::black_box;
use std::time::Instant;

#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
struct Position {
    x: f32,
    y: f32,
}

#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
struct Velocity {
    x: f32,
    y: f32,
}

#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
struct Health {
    current: u16,
    max: u16,
}

/// The percentages of entities changed for each delta.
const FRACTIONS: [usize; 5] = [0, 1, 10, 50, 100];

/// The gates: a delta with this percentage changed must cost under this share of a base.
const GATES: [(usize, f64); 2] = [(0, 0.01), (1, 0.05)];


pub(crate) fn types(world: &mut World) {
    world.register::<Position>().unwrap();
    world.register::<Velocity>().unwrap();
    world.register::<Health>().unwrap();
}

fn position(i: usize) -> Position {
    Position {
        x: i as f32,
        y: 0.0,
    }
}

/// The world, and each archetype's entities in spawn order, which is chunk order.
pub(crate) fn crowd(entities: usize) -> (World, [Vec<Entity>; 3]) {
    let mut world = World::new();
    types(&mut world);
    let third = entities / 3;
    let a = world.spawn_batch((0..third).map(|i| (position(i),)));
    let b = world.spawn_batch((0..third).map(|i| (position(i), Velocity { x: 1.0, y: 0.0 })));
    let c = world.spawn_batch((0..entities - 2 * third).map(|i| {
        (
            position(i),
            Velocity { x: 1.0, y: 0.0 },
            Health {
                current: 10,
                max: 10,
            },
        )
    }));
    (world, [a, b, c])
}

/// Moves the first `percent` of each archetype's entities.
fn change(world: &mut World, groups: &[Vec<Entity>; 3], percent: usize) {
    for group in groups {
        let count = (group.len() * percent).div_ceil(100);
        for e in &group[..count] {
            world.get_mut::<Position>(*e).unwrap().x += 1.0;
        }
    }
}

fn ms(begun: Instant) -> f64 {
    begun.elapsed().as_secs_f64() * 1e3
}

/// Prints every point at every size and says whether the gates were met.
pub fn run(rounds: Option<u32>) -> bool {
    let mut met = true;
    for entities in SIZES {
        let rounds = rounds.unwrap_or_else(|| rounds_for(entities)).max(1);
        println!("
{entities} entities, {rounds} rounds");
        met &= run_at(rounds, entities as usize);
    }
    met
}

/// Every point at one size; true if its gates were met.
fn run_at(rounds: u32, entities: usize) -> bool {
    let (mut world, groups) = crowd(entities);
    let never = SnapshotConfig {
        base_every: u32::MAX,
    };

    // Bases, then a delta at each fraction, each after a fresh base so the deltas don't pile up.
    let mut base = Vec::new();
    let mut deltas: Vec<Vec<f64>> = FRACTIONS.iter().map(|_| Vec::new()).collect();
    let mut rows: Vec<usize> = vec![0; FRACTIONS.len()];
    for _ in 0..rounds {
        let mut snapshots = Snapshots::new(never);
        let begun = Instant::now();
        snapshots.take(&world);
        base.push(ms(begun));
        for (k, percent) in FRACTIONS.iter().enumerate() {
            let mut snapshots = Snapshots::new(never);
            snapshots.take(&world);
            change(&mut world, &groups, *percent);
            let begun = Instant::now();
            snapshots.take(&world);
            deltas[k].push(ms(begun));
            rows[k] = snapshots.get(1).unwrap().row_count();
            black_box(&snapshots);
        }
    }
    let base_ms = median(&base);
    println!("snapshot | ms | rows held | share of a base | gate | result");
    println!("base | {base_ms:.3} | {entities} | 1.000 | - | -");
    let mut met = true;
    for (k, percent) in FRACTIONS.iter().enumerate() {
        let delta = median(&deltas[k]);
        let share = delta / base_ms;
        let gate = GATES.iter().find(|(p, _)| p == percent).map(|(_, g)| *g);
        let result = match gate {
            Some(limit) if share < limit => "pass",
            Some(_) => {
                met = false;
                "MISS"
            }
            None => "report only",
        };
        let gate = gate.map_or("-".to_owned(), |g| format!("< {g:.2}"));
        println!(
            "delta {percent}% | {delta:.3} | {} | {share:.3} | {gate} | {result}",
            rows[k]
        );
    }

    // Saving and loading the whole world.
    let mut save = Vec::new();
    let mut load = Vec::new();
    let mut bytes = 0;
    for _ in 0..rounds.min(11) {
        let begun = Instant::now();
        let saved = world.save().unwrap();
        save.push(ms(begun));
        bytes = saved.len();
        let mut fresh = World::new();
        types(&mut fresh);
        let begun = Instant::now();
        fresh.load(&saved).unwrap();
        load.push(ms(begun));
        black_box(&fresh);
    }
    println!(
        "save | {:.3} ms | {bytes} bytes, {:.1} per entity",
        median(&save),
        bytes as f64 / entities as f64
    );
    println!("load | {:.3} ms", median(&load));

    // Restoring 59 deltas after a base.
    let mut snapshots = Snapshots::new(SnapshotConfig { base_every: 60 });
    for _ in 0..60 {
        change(&mut world, &groups, 1);
        snapshots.take(&world);
    }
    let mut restore = Vec::new();
    for _ in 0..rounds.min(11) {
        let mut fresh = World::new();
        types(&mut fresh);
        let begun = Instant::now();
        snapshots.restore(59, &mut fresh).unwrap();
        restore.push(ms(begun));
        black_box(&fresh);
    }
    println!("restore 59 deltas after a base | {:.3} ms", median(&restore));

    // A template's bulk spawn against spawn_batch of the same bundle.
    let mut template = Vec::new();
    let mut batch = Vec::new();
    for _ in 0..rounds {
        let mut fresh = World::new();
        types(&mut fresh);
        fresh
            .load_traits_json(
                r#"[{"trait": "Mover", "components": {"Position": {"x": 0, "y": 0},
                    "Velocity": {"x": 1, "y": 0}, "Health": {"current": 10, "max": 10}}}]"#,
            )
            .unwrap();
        fresh
            .load_templates_json(r#"[{"template": "Mover", "traits": ["Mover"]}]"#)
            .unwrap();
        let begun = Instant::now();
        black_box(fresh.spawn_template("Mover", entities).unwrap());
        template.push(ms(begun));

        let mut fresh = World::new();
        types(&mut fresh);
        let begun = Instant::now();
        black_box(fresh.spawn_batch((0..entities).map(|_| {
            (
                Position { x: 0.0, y: 0.0 },
                Velocity { x: 1.0, y: 0.0 },
                Health {
                    current: 10,
                    max: 10,
                },
            )
        })));
        batch.push(ms(begun));
    }
    let (template, batch) = (median(&template), median(&batch));
    println!(
        "template spawn {entities} | {template:.3} ms | spawn_batch {batch:.3} ms | {:.2}x",
        template / batch
    );
    met
}
