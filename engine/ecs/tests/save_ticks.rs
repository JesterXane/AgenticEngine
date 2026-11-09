//! Saving and loading change ticks (`DECISIONS.md`, "ECS saves, step 6": chunk and row ticks, so
//! `Changed` and `Added` after a restore behave as they would have).

use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Tracked per row.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(track = "entity")]
struct Pos {
    x: i32,
}

/// Tracked per chunk.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Mass(u8);

/// Sparse, with ticks beside each value.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burn(u8);

fn types(world: &mut World) {
    world.register::<Pos>().unwrap();
    world.register::<Mass>().unwrap();
    world.register::<Burn>().unwrap();
}

/// Three walkers; after `mid`, one moves and another's fire grows.
fn scene() -> (World, [Entity; 3], u64) {
    let mut world = World::new();
    types(&mut world);
    let people = [0, 1, 2].map(|i| world.spawn((Pos { x: i }, Mass(1))));
    world.insert(people[0], Burn(1));
    world.insert(people[1], Burn(1));
    for e in people {
        world.give_stable_id(e);
    }
    let mid = world.change_tick();
    world.get_mut::<Pos>(people[0]).unwrap().x = 5;
    world.get_mut::<Burn>(people[1]).unwrap().0 = 2;
    (world, people, mid)
}

fn since(world: &World, text: &str, tick: u64) -> Vec<Entity> {
    let mut found = DslQuery::parse(world, text)
        .unwrap()
        .entities_since(world, tick);
    found.sort();
    found
}

#[test]
fn changes_after_a_tick_still_read_as_changed_after_loading() {
    let (world, people, mid) = scene();
    let mut back = World::new();
    types(&mut back);
    back.load(&world.save().unwrap()).unwrap();
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert_eq!(
        since(&back, "Pos, changed Pos", mid),
        [find(people[0])],
        "per row"
    );
    assert_eq!(
        since(&back, "Burn, changed Burn", mid),
        [find(people[1])],
        "sparse"
    );
    assert!(
        since(&back, "Mass, changed Mass", mid).is_empty(),
        "per chunk"
    );
    assert!(
        since(&back, "Pos, added Pos", mid).is_empty(),
        "added before the tick"
    );
    assert!(back.change_tick() >= world.change_tick());
}

#[test]
fn the_original_reads_the_same() {
    let (world, people, mid) = scene();
    assert_eq!(since(&world, "Pos, changed Pos", mid), [people[0]]);
    assert_eq!(since(&world, "Burn, changed Burn", mid), [people[1]]);
    assert!(since(&world, "Mass, changed Mass", mid).is_empty());
}
