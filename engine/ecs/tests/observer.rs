//! Observers (`docs/design/ecs.md`, "Hooks, observers and messages"; `DECISIONS.md`, "ECS Phase 2
//! plan", step 4, and "ECS observers, step 4").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Hooks};
use engine_ecs::entity::Entity;
use engine_ecs::observer::{Event, OnAdd, OnInsert, OnRemove, Trigger};
use engine_ecs::query::{Query, With};
use engine_ecs::schedule::{IntoSystem, Res, ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Debug, Default)]
struct Log(Vec<String>);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {
    const HOOKS: Hooks = Hooks {
        on_add: Some(|world, _| {
            world
                .resource_mut::<Log>()
                .unwrap()
                .0
                .push("hook".to_owned())
        }),
        ..Hooks::NONE
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

/// A game's own event.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Alarm(u32);
impl Event for Alarm {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Open;
impl Event for Open {}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world
}

fn log(world: &World) -> Vec<String> {
    world.resource::<Log>().unwrap().0.clone()
}

fn on_health_added(trigger: Trigger<OnAdd<Health>>, health: Query<&Health>, mut log: ResMut<Log>) {
    let entity = trigger.entity().unwrap();
    let value = health.get(entity).unwrap().0;
    log.0.push(format!("observer {value}"));
}

fn on_health_removed(
    trigger: Trigger<OnRemove<Health>>,
    health: Query<&Health>,
    mut log: ResMut<Log>,
) {
    let value = health.get(trigger.entity().unwrap()).unwrap().0;
    log.0.push(format!("removed {value}"));
}

#[test]
fn a_component_change_reaches_its_observers_after_the_hook() {
    let mut world = world();
    world.observe(on_health_added);
    world.observe(on_health_removed);
    let e = world.spawn((Health(4),));
    assert_eq!(log(&world), ["hook", "observer 4"]);
    world.despawn(e);
    assert_eq!(log(&world), ["hook", "observer 4", "removed 4"]);
}

fn on_alarm(trigger: Trigger<Alarm>, mut log: ResMut<Log>) {
    let at = trigger
        .entity()
        .map_or("everywhere".to_owned(), |e| format!("{e:?}"));
    log.0.push(format!("alarm {} {at}", trigger.event().0));
}

#[test]
fn a_games_own_event_reaches_its_observers() {
    let mut world = world();
    world.observe(on_alarm);
    world.trigger(Alarm(3));
    assert_eq!(log(&world), ["alarm 3 everywhere"]);
}

fn door_log(_: Trigger<Open>, mut log: ResMut<Log>) {
    log.0.push("this door".to_owned());
}

fn any_door_log(trigger: Trigger<Open>, mut log: ResMut<Log>) {
    log.0
        .push(format!("a door {:?}", trigger.entity().unwrap()));
}

#[test]
fn an_observer_can_watch_only_some_entities() {
    let mut world = world();
    let a = world.spawn((Position(0.0),));
    let b = world.spawn((Position(1.0),));
    world.observe_entities(door_log, &[a]);
    world.observe(any_door_log);
    world.trigger_at(Open, b);
    assert_eq!(log(&world), [format!("a door {b:?}")]);
    world.trigger_at(Open, a);
    assert_eq!(
        log(&world),
        [
            format!("a door {b:?}"),
            "this door".to_owned(),
            format!("a door {a:?}")
        ]
    );
}

fn first(_: Trigger<Alarm>, mut log: ResMut<Log>) {
    log.0.push("first".to_owned());
}

fn second(_: Trigger<Alarm>, mut log: ResMut<Log>) {
    log.0.push("second".to_owned());
}

fn early(_: Trigger<Alarm>, mut log: ResMut<Log>) {
    log.0.push("early".to_owned());
}

#[test]
fn observers_run_in_registration_order_unless_ordered() {
    let mut world = world();
    world.observe(first);
    world.observe(second);
    world.observe(early.before("first"));
    world.trigger(Alarm(0));
    assert_eq!(log(&world), ["early", "first", "second"]);
}

#[derive(Debug, Default)]
struct Quiet(bool);

fn when_loud(quiet: Res<Quiet>) -> bool {
    !quiet.0
}

#[test]
fn an_observers_run_condition_is_honored() {
    let mut world = world();
    world.insert_resource(Quiet(true));
    world.observe(on_alarm.run_if(when_loud));
    world.trigger(Alarm(1));
    assert_eq!(log(&world), Vec::<String>::new());
    world.resource_mut::<Quiet>().unwrap().0 = false;
    world.trigger(Alarm(2));
    assert_eq!(log(&world), ["alarm 2 everywhere"]);
}

#[test]
fn a_removed_observer_stops() {
    let mut world = world();
    let id = world.observe(on_alarm);
    world.trigger(Alarm(1));
    world.remove_observer(id);
    world.trigger(Alarm(2));
    assert_eq!(log(&world), ["alarm 1 everywhere"]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Dead;
impl Component for Dead {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Corpse;
impl Component for Corpse {}

fn leave_corpse(_: Trigger<OnInsert<Dead>>, mut commands: Commands) {
    commands.spawn((Corpse,));
}

fn kill_all(mut commands: Commands, mut q: Query<Entity, With<Position>>) {
    q.for_each(|entity| commands.insert(entity, Dead));
}

fn sound_alarm(mut commands: Commands) {
    commands.trigger(Alarm(9));
}

#[derive(Debug, Default)]
struct Corpses(usize);

fn count_corpses(mut q: Query<&Corpse>, mut count: ResMut<Corpses>) {
    count.0 = 0;
    q.for_each(|_| count.0 += 1);
}

#[test]
fn an_observers_commands_apply_in_the_same_flush() {
    let mut world = world();
    world.insert_resource(Corpses::default());
    world.observe(leave_corpse);
    world.spawn((Position(0.0),));
    world.spawn((Position(1.0),));
    let mut schedule = Schedule::new();
    schedule.add(kill_all.named("kill"));
    schedule.add(count_corpses.after("kill"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Corpses>().unwrap().0, 2);
}

#[test]
fn a_commanded_trigger_fires_when_commands_apply() {
    let mut world = world();
    world.observe(on_alarm);
    let mut schedule = Schedule::new();
    schedule.add(sound_alarm);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(log(&world), ["alarm 9 everywhere"]);
}

fn not_an_observer(mut log: ResMut<Log>) {
    log.0.clear();
}

#[test]
#[should_panic(expected = "Trigger")]
fn an_observer_needs_a_trigger() {
    let mut world = world();
    world.observe(not_an_observer);
}

/// Each alarm raises another, forever.
fn echo(trigger: Trigger<Alarm>, mut commands: Commands) {
    commands.trigger(Alarm(trigger.event().0 + 1));
}

#[test]
#[should_panic(expected = "echo")]
fn observers_that_never_stop_fail_naming_the_chain() {
    let mut world = World::new();
    world.observe(echo);
    world.trigger(Alarm(0));
}

fn ping(_: Trigger<Alarm>) {}

fn pong(_: Trigger<Alarm>) {}

#[test]
#[should_panic(expected = "cycle")]
fn observers_ordered_in_a_circle_are_refused() {
    let mut world = World::new();
    world.observe(ping);
    world.observe(pong.before("ping"));
    // `pong` runs before `ping`; this one would run after `ping` and before `pong`.
    world.observe(ping.named("ping_again").after("ping").before("pong"));
}
