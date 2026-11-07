//! Reactive queries: observers of entities entering and leaving a query's match (`docs/design/ecs.md`,
//! "Hooks, observers and messages"; `DECISIONS.md`, "ECS Phase 2 plan", step 5, and "ECS reactive
//! queries, step 5").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::observer::{Enters, Leaves, Trigger};
use engine_ecs::query::{Changed, Query, With, Without};
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Enemy(u32);
impl Component for Enemy {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct InRange;
impl Component for InRange {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shield;
impl Component for Shield {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Marked;
impl Component for Marked {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Debug, Default)]
struct Log(Vec<String>);

type Threat = (With<Enemy>, With<InRange>);

fn entered(trigger: Trigger<Enters<Threat>>, enemies: Query<&Enemy>, mut log: ResMut<Log>) {
    let id = enemies.get(trigger.entity().unwrap()).unwrap().0;
    log.0.push(format!("enter {id}"));
}

fn left(trigger: Trigger<Leaves<Threat>>, enemies: Query<&Enemy>, mut log: ResMut<Log>) {
    // Leaving fires before the change, so the entity can still be read.
    let id = enemies.get(trigger.entity().unwrap()).unwrap().0;
    log.0.push(format!("leave {id}"));
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world.observe(entered);
    world.observe(left);
    world
}

fn log(world: &World) -> Vec<String> {
    world.resource::<Log>().unwrap().0.clone()
}

#[test]
fn gaining_the_last_needed_component_enters_and_losing_it_leaves() {
    let mut world = world();
    let e = world.spawn((Enemy(1),));
    assert_eq!(log(&world), Vec::<String>::new());
    world.insert(e, InRange);
    assert_eq!(log(&world), ["enter 1"]);
    world.remove::<InRange>(e);
    assert_eq!(log(&world), ["enter 1", "leave 1"]);
}

#[test]
fn a_change_that_keeps_the_match_as_it_was_fires_nothing() {
    let mut world = world();
    let e = world.spawn((Enemy(1), InRange));
    world.resource_mut::<Log>().unwrap().0.clear();
    world.insert(e, Position(0.0));
    world.insert(e, InRange);
    world.remove::<Position>(e);
    let f = world.spawn((Position(0.0),));
    world.insert(f, InRange);
    assert_eq!(log(&world), Vec::<String>::new());
}

#[test]
fn spawning_into_a_match_enters_and_despawning_leaves() {
    let mut world = world();
    let e = world.spawn((Enemy(2), InRange));
    assert_eq!(log(&world), ["enter 2"]);
    world.despawn(e);
    assert_eq!(log(&world), ["enter 2", "leave 2"]);
}

type Moving = (With<Enemy>, Without<Frozen>);

fn moving_left(trigger: Trigger<Leaves<Moving>>, mut log: ResMut<Log>) {
    log.0
        .push(format!("stopped {:?}", trigger.entity().is_some()));
}

#[test]
fn gaining_an_excluded_component_leaves() {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world.observe(moving_left);
    let e = world.spawn((Enemy(3),));
    world.insert(e, Frozen);
    assert_eq!(log(&world), ["stopped true"]);
}

type Shielded = (With<Enemy>, With<Shield>);

fn shield_on(_: Trigger<Enters<Shielded>>, mut log: ResMut<Log>) {
    log.0.push("on".to_owned());
}

fn shield_off(_: Trigger<Leaves<Shielded>>, mut log: ResMut<Log>) {
    log.0.push("off".to_owned());
}

#[test]
fn turning_an_enableable_component_off_and_on_leaves_and_enters() {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world.observe(shield_on);
    world.observe(shield_off);
    let e = world.spawn((Enemy(4), Shield));
    world.set_enabled::<Shield>(e, false);
    world.set_enabled::<Shield>(e, false);
    world.set_enabled::<Shield>(e, true);
    assert_eq!(log(&world), ["on", "off", "on"]);
}

type Tagged = (With<Enemy>, With<Marked>);

fn tagged(_: Trigger<Enters<Tagged>>, mut log: ResMut<Log>) {
    log.0.push("tagged".to_owned());
}

#[test]
fn sparse_components_count() {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world.observe(tagged);
    let e = world.spawn((Enemy(5),));
    world.insert(e, Marked);
    assert_eq!(log(&world), ["tagged"]);
}

fn bring_in_range(mut commands: Commands, mut q: Query<Entity, With<Enemy>>) {
    q.for_each(|entity| commands.insert(entity, InRange));
}

#[test]
fn commands_enter_while_they_apply() {
    let mut world = world();
    world.spawn((Enemy(6),));
    world.spawn((Enemy(7),));
    let mut schedule = Schedule::new();
    schedule.add(bring_in_range);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let mut entered = log(&world);
    entered.sort();
    assert_eq!(entered, ["enter 6", "enter 7"]);
}

fn changed_is_refused(_: Trigger<Enters<(With<Enemy>, Changed<Enemy>)>>) {}

#[test]
#[should_panic(expected = "Changed")]
fn a_reactive_query_takes_presence_filters_only() {
    let mut world = World::new();
    world.observe(changed_is_refused);
}
