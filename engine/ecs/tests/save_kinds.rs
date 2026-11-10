//! Saving and loading the special component kinds (`DECISIONS.md`, "ECS saves, step 6": `Shared` and
//! `ConstShared` values with each entity's reference, and `PerChunk` values).

use engine_ecs::bundle::{ConstShared, PerChunk, Shared};
use engine_ecs::component::{ChunkComponent, SharedComponent};
use engine_ecs::entity::Entity;
use engine_ecs::reflect::{ChunkReflection, SharedReflection};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

/// Shared by every member of a team.
#[derive(Reflect, Clone, Debug, PartialEq, Eq, Hash)]
#[component(id = "game::Team")]
struct Team(String);
impl SharedComponent for Team {
    const REFLECT: Option<SharedReflection> = Some(SharedReflection::of::<Team>());
}

/// One per chunk, summing what its rows hold.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
struct Bounds {
    low: i32,
    high: i32,
}
impl ChunkComponent for Bounds {
    const REFLECT: Option<ChunkReflection> = Some(ChunkReflection::of::<Bounds>());
}

/// Not reflected: left out.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Mood(u8);
impl SharedComponent for Mood {}

fn types(world: &mut World) {
    world.register::<Name>().unwrap();
    world.register_shared::<Team>();
    world.register_const_shared::<Team>();
    world.register_per_chunk::<Bounds>().unwrap();
}

fn loaded(bytes: &[u8]) -> World {
    let mut world = World::new();
    types(&mut world);
    world.load(bytes).unwrap();
    world
}

fn village() -> (World, Vec<Entity>) {
    let mut world = World::new();
    types(&mut world);
    let mut people = Vec::new();
    for (name, team) in [("Ada", "red"), ("Bo", "red"), ("Cy", "blue")] {
        let e = world.spawn((Name(name.into()), Shared::new(Team(team.into()))));
        people.push(e);
    }
    for (name, biome) in [("Dee", "forest"), ("Eli", "forest"), ("Fay", "marsh")] {
        let e = world.spawn((
            Name(name.into()),
            ConstShared::new(Team(biome.into())),
            PerChunk::<Bounds>::new(),
        ));
        people.push(e);
    }
    *world.chunk_component_mut::<Bounds>(people[3]).unwrap() = Bounds { low: -3, high: 9 };
    world.set_shared(people[0], Mood(1));
    for e in &people {
        world.give_stable_id(*e);
    }
    (world, people)
}

#[test]
fn shared_values_come_back_deduplicated_with_each_entitys_reference() {
    let (world, people) = village();
    let back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert_eq!(
        back.shared::<Team>(find(people[0])),
        Some(&Team("red".into()))
    );
    assert_eq!(
        back.shared::<Team>(find(people[1])),
        Some(&Team("red".into()))
    );
    assert_eq!(
        back.shared::<Team>(find(people[2])),
        Some(&Team("blue".into()))
    );
    assert_eq!(
        back.shared_value_count::<Team>(),
        2,
        "equal values stored once"
    );
    assert_eq!(
        back.shared::<Mood>(find(people[0])),
        None,
        "not reflected, not saved"
    );
}

#[test]
fn const_shared_values_regroup_their_chunks() {
    let (world, people) = village();
    let back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert_eq!(
        back.const_shared::<Team>(find(people[3])),
        Some(&Team("forest".into()))
    );
    assert_eq!(
        back.const_shared::<Team>(find(people[5])),
        Some(&Team("marsh".into()))
    );
    assert_eq!(back.const_value_count::<Team>(), 2);
}

#[test]
fn a_chunks_value_comes_back_on_the_chunk_its_rows_land_in() {
    let (world, people) = village();
    let back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert_eq!(
        back.chunk_component::<Bounds>(find(people[3])),
        Some(&Bounds { low: -3, high: 9 })
    );
    assert_eq!(
        back.chunk_component::<Bounds>(find(people[5])),
        Some(&Bounds::default()),
        "the marsh chunk kept its own"
    );
}

#[test]
fn shared_and_const_shared_of_one_type_have_their_own_stable_ids() {
    // Two kinds of one type with one stable id would be refused as they register.
    let mut world = World::new();
    types(&mut world);
    world.spawn((
        Shared::new(Team("a".into())),
        ConstShared::new(Team("b".into())),
    ));
}
