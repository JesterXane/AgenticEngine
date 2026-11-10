//! Restoring a snapshot (`DECISIONS.md`, "ECS Phase 3 plan" step 8 and "ECS snapshots, step 7": base
//! and deltas merge into one save, which loads into a fresh world).

use engine_ecs::entity::Entity;
use engine_ecs::reflect::{RelationReflection, StableId};
use engine_ecs::relation::Relation;
use engine_ecs::save::LoadError;
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos(i32);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Tag;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burn(u8);

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

fn types(world: &mut World) {
    world.register::<Pos>().unwrap();
    world.register::<Tag>().unwrap();
    world.register::<Burn>().unwrap();
    world.register_reflected_resource::<Score>();
    world.register_relation::<Owes>();
}

fn restored(snapshots: &Snapshots, index: usize) -> World {
    let mut world = World::new();
    types(&mut world);
    snapshots.restore(index, &mut world).unwrap();
    world
}

/// A world of 2,000 walkers in two archetypes (600 under Miri, where 2,000 run past its time
/// limit), each with a stable id to find it after restoring.
fn crowd() -> (World, Vec<Entity>) {
    let per_archetype = if cfg!(miri) { 300 } else { 1000 };
    let mut world = World::new();
    types(&mut world);
    world.insert_resource(Score(0));
    let mut people = Vec::new();
    for i in 0..per_archetype {
        people.push(world.spawn((Pos(i),)));
    }
    for i in 0..per_archetype {
        people.push(world.spawn((Pos(i), Tag)));
    }
    for e in &people {
        world.give_stable_id(*e);
    }
    (world, people)
}

#[test]
fn each_snapshot_restores_the_world_as_it_was_then() {
    let (mut world, people) = crowd();
    // Stable ids, read before anyone is despawned, find each entity in every restore.
    let ids: Vec<StableId> = people
        .iter()
        .map(|e| world.stable_id(*e).unwrap())
        .collect();
    let mut snapshots = Snapshots::new(SnapshotConfig { base_every: 3 });
    let mut expected = Vec::new();
    for round in 0..7 {
        snapshots.take(&world);
        expected.push((
            world.get::<Pos>(people[10]).cloned(),
            world.contains(people[20]),
            world.get::<Tag>(people[30]).is_some(),
            world.get::<Burn>(people[40]).cloned(),
            world.pair::<Owes>(people[1], people[2]).copied(),
            world.resource::<Score>().cloned(),
        ));
        // Change something different each round.
        match round {
            0 => world.get_mut::<Pos>(people[10]).unwrap().0 = 77,
            1 => {
                world.despawn(people[20]);
            }
            2 => {
                world.insert(people[30], Tag);
            }
            3 => {
                world.insert(people[40], Burn(5));
            }
            4 => {
                world.relate::<Owes>(people[1], people[2], 9);
            }
            5 => world.resource_mut::<Score>().unwrap().0 = 3,
            _ => {}
        }
    }
    for (index, want) in expected.iter().enumerate() {
        let back = restored(&snapshots, index);
        let find = |i: usize| back.find_stable(ids[i]);
        let got = (
            find(10).and_then(|e| back.get::<Pos>(e).cloned()),
            find(20).is_some(),
            find(30).is_some_and(|e| back.get::<Tag>(e).is_some()),
            find(40).and_then(|e| back.get::<Burn>(e).cloned()),
            find(1)
                .zip(find(2))
                .and_then(|(a, b)| back.pair::<Owes>(a, b).copied()),
            back.resource::<Score>().cloned(),
        );
        assert_eq!(&got, want, "snapshot {index}");
    }
}

#[test]
fn restoring_needs_a_fresh_world_and_a_snapshot_that_exists() {
    let (world, _) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    let mut busy = World::new();
    types(&mut busy);
    busy.spawn((Pos(1),));
    assert!(matches!(
        snapshots.restore(0, &mut busy),
        Err(LoadError::NotFresh)
    ));
    let mut fresh = World::new();
    types(&mut fresh);
    assert!(matches!(
        snapshots.restore(5, &mut fresh),
        Err(LoadError::NoSnapshot { index: 5 })
    ));
}

#[test]
fn a_save_still_round_trips_after_being_built_from_a_capture() {
    let (world, people) = crowd();
    let mut back = World::new();
    types(&mut back);
    back.load(&world.save().unwrap()).unwrap();
    // Halfway through the tagged walkers: 1,500 of 2,000, at Pos(500).
    let half = people.len() / 4;
    let e = back
        .find_stable(world.stable_id(people[3 * half]).unwrap())
        .unwrap();
    assert_eq!(back.get::<Pos>(e), Some(&Pos(i32::try_from(half).unwrap())));
    assert!(back.get::<Tag>(e).is_some());
}
