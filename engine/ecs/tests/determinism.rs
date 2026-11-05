//! Deterministic mode and the world hash (`docs/design/ecs.md`, "Deterministic mode"; `DECISIONS.md`,
//! "ECS deterministic mode" and "ECS determinism, step 6").

#![cfg(not(loom))]

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::{ConstShared, PerChunk, Shared};
use engine_ecs::commands::{CommandBuffer, Commands};
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Res, ResMut, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

macro_rules! hashed_value {
    ($name:ident, $inner:ty) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        struct $name($inner);
        impl StateHash for $name {
            fn hash_state(&self, hasher: &mut StateHasher) {
                self.0.hash_state(hasher);
            }
        }
    };
}

hashed_value!(Position, f64);
impl Component for Position {}
hashed_value!(Velocity, f64);
impl Component for Velocity {}
hashed_value!(Health, u32);
impl Component for Health {}
hashed_value!(Burning, u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}
hashed_value!(Glow, u32);
impl Component for Glow {
    const ENABLEABLE: bool = true;
}
hashed_value!(Bounds, u32);
impl ChunkComponent for Bounds {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}
impl StateHash for Team {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}
impl StateHash for Frozen {
    fn hash_state(&self, _: &mut StateHasher) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
struct Clock(u32);
impl StateHash for Clock {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

fn deterministic() -> World {
    World::with_config(WorldConfig {
        deterministic: true,
        ..WorldConfig::default()
    })
    .unwrap()
}

fn on_threads(threads: u32, deterministic: bool) -> World {
    World::with_config(WorldConfig {
        threads: Threads::Exactly(threads),
        deterministic,
        ..WorldConfig::default()
    })
    .unwrap()
}

/// Entities in the order rows are stored, which is the order commands placed them.
fn stored<T: Component>(world: &mut World) -> Vec<Entity> {
    let mut found = Vec::new();
    QueryState::<(Entity, &T)>::new(world).for_each(world, |(e, _)| found.push(e));
    found
}

// --- The flag

#[test]
fn the_flag_is_off_by_default() {
    assert!(!World::new().is_deterministic());
    assert!(deterministic().is_deterministic());
    assert!(!WorldConfig::default().deterministic);
}

#[test]
fn off_commands_apply_in_recorded_order() {
    let mut world = World::new();
    let entities: Vec<Entity> = (0..4).map(|i| world.spawn(Health(i))).collect();
    let mut buffer = CommandBuffer::new();
    for e in entities.iter().rev() {
        buffer.insert(*e, Frozen);
    }
    world.apply(&mut buffer);
    let reversed: Vec<Entity> = entities.iter().rev().copied().collect();
    assert_eq!(stored::<Frozen>(&mut world), reversed);
}

#[test]
fn on_commands_apply_by_entity() {
    let mut world = deterministic();
    let entities: Vec<Entity> = (0..4).map(|i| world.spawn(Health(i))).collect();
    let mut buffer = CommandBuffer::new();
    for e in entities.iter().rev() {
        buffer.insert(*e, Frozen);
    }
    world.apply(&mut buffer);
    assert_eq!(stored::<Frozen>(&mut world), entities);
}

#[test]
fn on_buffers_given_to_apply_all_count_as_systems_in_order() {
    let mut world = deterministic();
    let e: Vec<Entity> = (0..4).map(|i| world.spawn(Health(i))).collect();
    let mut first = CommandBuffer::new();
    first.insert(e[3], Frozen);
    first.insert(e[2], Frozen);
    let mut second = CommandBuffer::new();
    second.insert(e[1], Frozen);
    second.insert(e[0], Frozen);
    world.apply_all(&mut [&mut first, &mut second]);
    assert_eq!(stored::<Frozen>(&mut world), [e[2], e[3], e[0], e[1]]);
}

#[test]
fn on_systems_come_first_then_entities_and_a_systems_chunks_count_with_it() {
    #[derive(Clone, Default)]
    struct Targets(Vec<Entity>);
    fn second(targets: Res<Targets>, mut commands: Commands) {
        commands.insert(targets.0[1], Frozen);
        commands.insert(targets.0[0], Frozen);
    }
    fn first(targets: Res<Targets>, mut q: Query<&Health>, mut commands: Commands) {
        // These come from the system's own buffer and from a chunk's, and sort together.
        commands.insert(targets.0[3], Frozen);
        let target = targets.0[2];
        q.par_for_each_chunk_with(&mut commands, |_, buffer| buffer.insert(target, Frozen));
    }
    let mut world = deterministic();
    let e: Vec<Entity> = (0..4).map(|i| world.spawn(Health(i))).collect();
    world.insert_resource(Targets(e.clone()));
    let mut schedule = Schedule::new();
    schedule.add(first);
    schedule.add(second);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(stored::<Frozen>(&mut world), [e[2], e[3], e[0], e[1]]);
}

#[test]
fn on_spawns_follow_a_systems_entities_in_recorded_order() {
    let mut world = deterministic();
    let a = world.spawn(Health(0));
    let b = world.spawn(Health(1));
    let mut buffer = CommandBuffer::new();
    let spawned_first = buffer.spawn((Health(10), Frozen));
    buffer.insert(b, Frozen);
    let spawned_second = buffer.spawn((Health(11), Frozen));
    buffer.insert(a, Frozen);
    let applied = world.apply(&mut buffer);
    assert_eq!(
        stored::<Frozen>(&mut world),
        [
            a,
            b,
            applied.entity(spawned_first).unwrap(),
            applied.entity(spawned_second).unwrap()
        ]
    );
}

#[test]
fn on_an_entity_touched_by_two_systems_goes_with_the_first() {
    let mut world = deterministic();
    let e: Vec<Entity> = (0..3).map(|i| world.spawn(Health(i))).collect();
    let mut first = CommandBuffer::new();
    first.insert(e[2], Frozen);
    let mut second = CommandBuffer::new();
    second.insert(e[0], Frozen);
    second.insert(e[2], Velocity(1.0));
    world.apply_all(&mut [&mut first, &mut second]);
    assert_eq!(stored::<Frozen>(&mut world), [e[2], e[0]]);
    assert_eq!(world.get::<Velocity>(e[2]), Some(&Velocity(1.0)));
}

/// Applies random commands, which must leave the same values whichever way they're ordered.
fn random_commands(world: &mut World, seed: u64) -> Vec<(Entity, u32, bool)> {
    let mut rng = Pcg32::new(seed, 11);
    let mut alive: Vec<Entity> = (0..200).map(|i| world.spawn(Health(i))).collect();
    for _ in 0..40 {
        let mut one = CommandBuffer::new();
        let mut two = CommandBuffer::new();
        for _ in 0..60 {
            let buffer = if rng.next_u32().is_multiple_of(2) {
                &mut one
            } else {
                &mut two
            };
            let target = alive[(rng.next_u32() as usize) % alive.len()];
            match rng.next_u32() % 4 {
                0 => buffer.insert(target, Frozen),
                1 => buffer.remove::<Frozen>(target),
                2 => buffer.insert(target, Health(rng.next_u32() % 1000)),
                _ => buffer.insert(target, Velocity(1.0)),
            }
        }
        world.apply_all(&mut [&mut one, &mut two]);
    }
    alive.sort();
    let mut values: Vec<(Entity, u32, bool)> = alive
        .iter()
        .map(|e| {
            let frozen = world.get::<Frozen>(*e).is_some();
            (*e, world.get::<Health>(*e).unwrap().0, frozen)
        })
        .collect();
    values.sort_by_key(|v| v.0);
    alive.clear();
    values
}

#[test]
fn sorting_changes_where_rows_go_and_not_what_they_hold() {
    for seed in 0..8 {
        let plain = random_commands(&mut World::new(), seed);
        let sorted = random_commands(&mut deterministic(), seed);
        assert_eq!(plain, sorted, "seed {seed}");
    }
}

// --- The hash

fn hash_of(build: impl FnOnce(&mut World)) -> u64 {
    let mut world = World::new();
    world.register_hashed::<Position>();
    world.register_hashed::<Health>();
    build(&mut world);
    world.state_hash()
}

#[test]
fn the_same_build_gives_the_same_hash() {
    let build = |world: &mut World| {
        world.spawn((Position(1.5), Health(2)));
        world.spawn(Position(2.5));
    };
    assert_eq!(hash_of(build), hash_of(build));
}

#[test]
fn a_hashed_value_changes_it_and_an_unhashed_one_doesnt() {
    let base = hash_of(|w| {
        w.spawn((Position(1.0), Velocity(1.0)));
    });
    assert_ne!(
        base,
        hash_of(|w| {
            w.spawn((Position(2.0), Velocity(1.0)));
        })
    );
    assert_eq!(
        base,
        hash_of(|w| {
            w.spawn((Position(1.0), Velocity(9.0)));
        })
    );
}

#[test]
fn floats_hash_by_their_bits() {
    let zero = hash_of(|w| {
        w.spawn(Position(0.0));
    });
    let negative = hash_of(|w| {
        w.spawn(Position(-0.0));
    });
    assert_ne!(zero, negative);
}

#[test]
fn row_order_changes_it() {
    let one = hash_of(|w| {
        w.spawn(Health(1));
        w.spawn(Health(2));
    });
    let two = hash_of(|w| {
        w.spawn(Health(2));
        w.spawn(Health(1));
    });
    assert_ne!(one, two);
}

#[test]
fn which_entity_holds_a_value_changes_it() {
    let one = hash_of(|w| {
        w.spawn(Health(1));
    });
    let two = hash_of(|w| {
        let dead = w.spawn(Health(1));
        w.despawn(dead);
        w.spawn(Health(1));
    });
    assert_ne!(one, two, "the second has a newer generation");
}

#[test]
fn entities_with_nothing_hashed_still_count() {
    let none = hash_of(|_| {});
    let some = hash_of(|w| {
        w.spawn(Velocity(1.0));
    });
    assert_ne!(none, some);
}

#[test]
fn tag_presence_counts() {
    let hash = |tagged: bool| {
        let mut world = World::new();
        world.register_hashed::<Frozen>();
        let e = world.spawn(Health(1));
        if tagged {
            world.insert(e, Frozen);
        }
        world.state_hash()
    };
    assert_ne!(hash(false), hash(true));
}

#[test]
fn enable_bits_count() {
    let hash = |on: bool| {
        let mut world = World::new();
        world.register_hashed::<Glow>();
        let e = world.spawn(Glow(1));
        world.set_enabled::<Glow>(e, on);
        world.state_hash()
    };
    assert_ne!(hash(false), hash(true));
}

#[test]
fn sparse_values_count() {
    let hash = |value: Option<u32>| {
        let mut world = World::new();
        world.register_hashed::<Burning>();
        let e = world.spawn(Health(1));
        if let Some(value) = value {
            world.insert(e, Burning(value));
        }
        world.state_hash()
    };
    assert_ne!(hash(None), hash(Some(1)));
    assert_ne!(hash(Some(1)), hash(Some(2)));
    assert_eq!(hash(Some(2)), hash(Some(2)));
}

#[test]
fn shared_values_count() {
    let hash = |team: u32| {
        let mut world = World::new();
        world.register_hashed_shared::<Team>();
        world.spawn((Health(1), Shared::new(Team(team))));
        world.state_hash()
    };
    assert_ne!(hash(1), hash(2));
}

#[test]
fn const_shared_values_count() {
    let hash = |team: u32| {
        let mut world = World::new();
        world.register_hashed_const_shared::<Team>();
        world.spawn((Health(1), ConstShared::new(Team(team))));
        world.state_hash()
    };
    assert_ne!(hash(1), hash(2));
}

#[test]
fn per_chunk_values_count() {
    let hash = |value: u32| {
        let mut world = World::new();
        world.register_hashed_per_chunk::<Bounds>();
        let e = world.spawn((Health(1), PerChunk::<Bounds>::new()));
        world.chunk_component_mut::<Bounds>(e).unwrap().0 = value;
        world.state_hash()
    };
    assert_ne!(hash(1), hash(2));
}

#[test]
fn resources_count_once_opted_in() {
    let hash = |opted: bool, value: Option<u32>| {
        let mut world = World::new();
        if opted {
            world.register_hashed_resource::<Clock>();
        }
        if let Some(value) = value {
            world.insert_resource(Clock(value));
        }
        world.state_hash()
    };
    assert_eq!(hash(false, Some(1)), hash(false, Some(2)));
    assert_ne!(hash(true, Some(1)), hash(true, Some(2)));
    assert_ne!(
        hash(true, None),
        hash(true, Some(0)),
        "a missing one differs from a zero"
    );
    assert_eq!(hash(true, None), hash(true, None));
}

#[test]
fn registering_twice_changes_nothing() {
    let mut world = World::new();
    world.register_hashed::<Health>();
    world.register_hashed_resource::<Clock>();
    world.spawn(Health(1));
    let once = world.state_hash();
    world.register_hashed::<Health>();
    world.register_hashed_resource::<Clock>();
    assert_eq!(world.state_hash(), once);
}

#[test]
fn hashing_changes_nothing_in_the_world() {
    let mut world = World::new();
    world.register_hashed::<Health>();
    world.spawn(Health(1));
    assert_eq!(world.state_hash(), world.state_hash());
}

// --- The lint

#[test]
fn nothing_opted_in_means_no_lint() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.insert_resource(Clock(1));
    assert!(world.lints().is_empty(), "{:?}", world.lints());
}

#[test]
fn once_opted_in_what_isnt_hashed_is_listed_by_name() {
    let mut world = World::new();
    world.register_hashed::<Health>();
    world.spawn((Health(1), Velocity(1.0)));
    world.insert_resource(Clock(1));
    let lints = world.lints();
    assert_eq!(lints.len(), 2, "{lints:?}");
    assert!(lints.iter().any(|l| l.contains("Velocity")), "{lints:?}");
    assert!(lints.iter().any(|l| l.contains("Clock")), "{lints:?}");
    assert!(!lints.iter().any(|l| l.contains("Health")), "{lints:?}");

    world.register_hashed::<Velocity>();
    world.register_hashed_resource::<Clock>();
    assert!(world.lints().is_empty(), "{:?}", world.lints());
}

#[test]
fn shared_kinds_and_opting_in_a_resource_alone_are_listed_too() {
    let mut world = World::new();
    world.register_hashed_resource::<Clock>();
    world.spawn((Health(1), Shared::new(Team(1)), PerChunk::<Bounds>::new()));
    let lints = world.lints();
    assert_eq!(lints.len(), 3, "{lints:?}");
    assert!(
        lints.iter().any(|l| l.contains("Shared<Team>")),
        "{lints:?}"
    );
    assert!(
        lints.iter().any(|l| l.contains("PerChunk<Bounds>")),
        "{lints:?}"
    );
}

// --- Repeat runs

/// A busy schedule with commands, chunks and every storage kind, for a seed.
fn busy(world: &mut World, seed: u64, steps: u32) -> u64 {
    #[derive(Clone)]
    struct Rng(Pcg32);
    impl StateHash for Rng {
        fn hash_state(&self, hasher: &mut StateHasher) {
            self.0.hash_state(hasher);
        }
    }
    fn spawner(mut rng: ResMut<Rng>, mut commands: Commands) {
        for _ in 0..60 {
            let value = rng.0.next_u32() % 40 + 1;
            commands.spawn((
                Position(f64::from(value)),
                Velocity(f64::from(value) / 8.0),
                Health(value),
            ));
        }
    }
    fn mover(mut q: Query<(&mut Position, &Velocity)>) {
        q.par_for_each_chunk(|mut chunk| {
            for (position, velocity) in chunk.iter_mut() {
                position.0 += velocity.0;
            }
        });
    }
    fn hurt(mut q: Query<&mut Health>, mut clock: ResMut<Clock>) {
        clock.0 += 1;
        q.par_for_each_chunk(|mut chunk| {
            for health in chunk.iter_mut() {
                health.0 = health.0.saturating_sub(1);
            }
        });
    }
    fn burn(mut q: Query<(Entity, &Health)>, mut commands: Commands) {
        q.par_for_each_chunk_with(&mut commands, |mut chunk, buffer| {
            for (entity, health) in chunk.iter_mut() {
                if health.0 == 0 {
                    buffer.despawn(entity);
                } else if health.0 % 11 == 0 {
                    buffer.insert(entity, Burning(health.0));
                } else if health.0 % 7 == 0 {
                    buffer.insert(entity, Frozen);
                }
            }
        });
    }
    fn spread(mut q: Query<&mut Burning>) {
        q.par_for_each_chunk(|mut chunk| {
            for burning in chunk.iter_mut() {
                burning.0 += 1;
            }
        });
    }
    world.insert_resource(Rng(Pcg32::new(seed, 5)));
    world.insert_resource(Clock(0));
    world.register_hashed::<Position>();
    world.register_hashed::<Velocity>();
    world.register_hashed::<Health>();
    world.register_hashed::<Burning>();
    world.register_hashed::<Frozen>();
    world.register_hashed_resource::<Clock>();
    world.register_hashed_resource::<Rng>();
    let mut schedule = Schedule::new();
    schedule.add(spawner);
    schedule.add(mover.after("spawner").in_set("work"));
    schedule.add(hurt.after("spawner").in_set("work"));
    schedule.add(burn.after("work"));
    schedule.add(spread.after("burn"));
    schedule.build(world).unwrap();
    for _ in 0..steps {
        schedule.run(world);
    }
    assert!(world.lints().is_empty(), "{:?}", world.lints());
    world.state_hash()
}

/// The thread counts these compare. Every one of them, twice over, gives one hash.
fn thread_counts() -> Vec<u32> {
    if cfg!(target_arch = "wasm32") || cfg!(miri) {
        vec![1, 3]
    } else {
        vec![1, 2, 3, 4, 8, 16]
    }
}

fn busy_steps() -> u32 {
    if cfg!(miri) { 3 } else { 40 }
}

/// What the busy schedule hashes to, as golden constants. Changing one means simulation behavior
/// changed: the commit message must say what and why.
const BUSY_PLAIN: u64 = 14189733063098124033;
const BUSY_SORTED: u64 = 9417078584573653575;

#[test]
fn repeat_runs_match_on_any_thread_count_with_the_flag_off() {
    for threads in thread_counts() {
        for _ in 0..2 {
            let hash = busy(&mut on_threads(threads, false), 7, busy_steps());
            if !cfg!(miri) {
                assert_eq!(hash, BUSY_PLAIN, "{threads} threads");
            }
        }
    }
}

#[test]
fn repeat_runs_match_on_any_thread_count_with_the_flag_on() {
    for threads in thread_counts() {
        for _ in 0..2 {
            let hash = busy(&mut on_threads(threads, true), 7, busy_steps());
            if !cfg!(miri) {
                assert_eq!(hash, BUSY_SORTED, "{threads} threads");
            }
        }
    }
}

#[test]
fn the_seed_and_the_flag_each_change_the_result() {
    let steps = busy_steps();
    let base = busy(&mut on_threads(1, false), 7, steps);
    assert_ne!(base, busy(&mut on_threads(1, false), 8, steps));
    assert_ne!(base, busy(&mut on_threads(1, true), 7, steps));
}
