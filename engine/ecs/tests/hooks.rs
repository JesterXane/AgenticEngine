//! Component hooks (`docs/design/ecs.md`, "Hooks, observers and messages"; `DECISIONS.md`, "ECS Phase
//! 2 plan", step 3, and "ECS hooks, step 3").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Hooks, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::hook::HookWorld;
use engine_ecs::query::Query;
use engine_ecs::schedule::{IntoSystem, ResMut, Schedule};
use engine_ecs::world::World;
use std::collections::BTreeMap;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// What fired, in order.
#[derive(Debug, Default)]
struct Log(Vec<String>);

fn note(world: &mut HookWorld<'_>, line: String) {
    world.resource_mut::<Log>().unwrap().0.push(line);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, entity| {
            let value = world.get::<Health>(entity).unwrap().0;
            note(world, format!("add Health {value}"));
        }),
        on_insert: Some(|world, entity| {
            let value = world.get::<Health>(entity).unwrap().0;
            note(world, format!("insert Health {value}"));
        }),
        on_replace: Some(|world, entity| {
            let value = world.get::<Health>(entity).unwrap().0;
            note(world, format!("replace Health {value}"));
        }),
        on_remove: Some(|world, entity| {
            let value = world.get::<Health>(entity).unwrap().0;
            note(world, format!("remove Health {value}"));
        }),
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Armor;
impl Component for Armor {
    const HOOKS: Hooks = Hooks {
        on_remove: Some(|world, _| note(world, "remove Armor".to_owned())),
        ..Hooks::NONE
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world
}

fn log(world: &World) -> Vec<String> {
    world.resource::<Log>().unwrap().0.clone()
}

#[test]
fn add_and_insert_fire_after_the_value_is_in_place() {
    let mut world = world();
    world.spawn((Health(3), Position(0.0)));
    assert_eq!(log(&world), ["add Health 3", "insert Health 3"]);
}

#[test]
fn replacing_fires_replace_with_the_old_value_then_insert_with_the_new() {
    let mut world = world();
    let e = world.spawn((Health(3),));
    world.resource_mut::<Log>().unwrap().0.clear();
    world.insert(e, Health(5));
    assert_eq!(log(&world), ["replace Health 3", "insert Health 5"]);
}

#[test]
fn removing_fires_replace_and_remove_while_the_value_is_still_there() {
    let mut world = world();
    let e = world.spawn((Health(3), Position(0.0)));
    world.resource_mut::<Log>().unwrap().0.clear();
    assert_eq!(world.remove::<Health>(e), Some(Health(3)));
    assert_eq!(log(&world), ["replace Health 3", "remove Health 3"]);
}

#[test]
fn a_component_gained_by_insert_fires_add() {
    let mut world = world();
    let e = world.spawn((Position(0.0),));
    world.insert(e, Health(7));
    assert_eq!(log(&world), ["add Health 7", "insert Health 7"]);
}

#[test]
fn despawning_fires_each_components_hooks_in_component_order() {
    let mut world = world();
    // Health registers before Armor, so it fires first.
    let e = world.spawn((Health(1), Armor));
    world.resource_mut::<Log>().unwrap().0.clear();
    world.despawn(e);
    assert_eq!(
        log(&world),
        ["replace Health 1", "remove Health 1", "remove Armor"]
    );
}

fn heal_by_command(mut commands: Commands, mut q: Query<Entity>) {
    q.for_each(|entity| commands.insert(entity, Health(9)));
}

#[test]
fn hooks_fire_for_commands_too() {
    let mut world = world();
    world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(heal_by_command);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(log(&world), ["add Health 9", "insert Health 9"]);
}

/// A name, indexed by a hook so it can be looked up.
#[derive(Clone, Debug, PartialEq)]
struct Name(&'static str);
impl Component for Name {
    const HOOKS: Hooks = Hooks {
        on_insert: Some(|world, entity| {
            let name = world.get::<Name>(entity).unwrap().0;
            world
                .resource_mut::<Index>()
                .unwrap()
                .0
                .insert(name, entity);
        }),
        on_replace: Some(|world, entity| {
            let name = world.get::<Name>(entity).unwrap().0;
            world.resource_mut::<Index>().unwrap().0.remove(name);
        }),
        ..Hooks::NONE
    };
}

#[derive(Debug, Default)]
struct Index(BTreeMap<&'static str, Entity>);

#[test]
fn a_hook_keeps_an_index_current() {
    let mut world = World::new();
    world.insert_resource(Index::default());
    let ada = world.spawn((Name("ada"),));
    let bo = world.spawn((Name("bo"),));
    world.insert(bo, Name("cy"));
    world.despawn(ada);
    let index = &world.resource::<Index>().unwrap().0;
    assert_eq!(index.iter().collect::<Vec<_>>(), [(&"cy", &bo)]);
}

/// Dying leaves a corpse, through a hook's command, and the corpse's own hook fires in turn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dead;
impl Component for Dead {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, entity| {
            world.commands().spawn((Corpse(entity),));
        }),
        ..Hooks::NONE
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Corpse(Entity);
impl Component for Corpse {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, _| note(world, "corpse".to_owned())),
        ..Hooks::NONE
    };
}

fn kill_all(mut commands: Commands, mut q: Query<Entity, engine_ecs::query::With<Position>>) {
    q.for_each(|entity| commands.insert(entity, Dead));
}

#[derive(Debug, Default)]
struct Corpses(usize);

fn count_corpses(mut q: Query<&Corpse>, mut count: ResMut<Corpses>) {
    count.0 = 0;
    q.for_each(|_| count.0 += 1);
}

#[test]
fn a_hooks_commands_apply_in_the_same_flush_and_fire_hooks_in_turn() {
    let mut world = world();
    world.insert_resource(Corpses::default());
    world.spawn((Position(0.0),));
    world.spawn((Position(1.0),));
    let mut schedule = Schedule::new();
    schedule.add(kill_all.named("kill"));
    schedule.add(count_corpses.after("kill"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(
        world.resource::<Corpses>().unwrap().0,
        2,
        "seen by the next system"
    );
    assert_eq!(log(&world), ["corpse", "corpse"]);
}

#[test]
fn a_hooks_commands_apply_after_a_direct_call_too() {
    let mut world = world();
    let e = world.spawn((Position(0.0),));
    world.insert(e, Dead);
    assert_eq!(log(&world), ["corpse"]);
}

/// Each insert records another, forever.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Echo(u32);
impl Component for Echo {
    const HOOKS: Hooks = Hooks {
        on_insert: Some(|world, entity| {
            let next = world.get::<Echo>(entity).unwrap().0 + 1;
            world.commands().insert(entity, Echo(next));
        }),
        ..Hooks::NONE
    };
}

#[test]
#[should_panic(expected = "Echo")]
fn hooks_that_never_stop_recording_fail_naming_the_chain() {
    let mut world = World::new();
    world.spawn((Echo(0),));
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, _| note(world, "add Burning".to_owned())),
        on_remove: Some(|world, _| note(world, "remove Burning".to_owned())),
        ..Hooks::NONE
    };
}

#[test]
fn sparse_components_have_hooks_too() {
    let mut world = world();
    let e = world.spawn((Position(0.0),));
    world.insert(e, Burning(1));
    world.despawn(e);
    assert_eq!(log(&world), ["add Burning", "remove Burning"]);
}

/// Raises a sibling component when it's added.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Buff;
impl Component for Buff {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, entity| {
            world.get_mut::<Position>(entity).unwrap().0 += 10.0;
        }),
        ..Hooks::NONE
    };
}

#[test]
fn a_hook_can_change_a_component_in_place() {
    let mut world = World::new();
    let e = world.spawn((Position(1.0),));
    world.insert(e, Buff);
    assert_eq!(world.get::<Position>(e), Some(&Position(11.0)));
}
