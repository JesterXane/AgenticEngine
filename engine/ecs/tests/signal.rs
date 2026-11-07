//! Signals and sleeping entities (`docs/design/ecs.md`, G10, "Hooks, observers and messages";
//! `DECISIONS.md`, "ECS Phase 2 plan", step 6, and "ECS signals and sleep, step 6").

use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::observer::Trigger;
use engine_ecs::query::{Query, With};
use engine_ecs::schedule::{Res, ResMut, Schedule};
use engine_ecs::signal::{Asleep, Signal};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mind(u32);
impl Component for Mind {}

/// A piece of gossip, a signal's payload.
#[derive(Clone, Debug, PartialEq)]
struct Gossip(&'static str);

#[derive(Debug, Default)]
struct Log(Vec<String>);

#[derive(Debug, Default)]
struct Awake(Vec<u32>);

fn count_awake(mut q: Query<&Mind>, mut awake: ResMut<Awake>) {
    awake.0.clear();
    q.for_each(|mind| awake.0.push(mind.0));
}

fn heard(trigger: Trigger<Signal<Gossip>>, minds: Query<&Mind>, mut log: ResMut<Log>) {
    let mind = minds.get(trigger.entity().unwrap()).unwrap().0;
    log.0
        .push(format!("{mind} heard {}", trigger.event().payload.0));
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world.insert_resource(Awake::default());
    world
}

fn awake(world: &World) -> Vec<u32> {
    world.resource::<Awake>().unwrap().0.clone()
}

fn log(world: &World) -> Vec<String> {
    world.resource::<Log>().unwrap().0.clone()
}

fn counting() -> Schedule {
    let mut schedule = Schedule::new();
    schedule.add(count_awake);
    schedule
}

#[test]
fn queries_skip_sleeping_entities_unless_they_name_asleep() {
    let mut world = world();
    let a = world.spawn((Mind(1),));
    world.spawn((Mind(2),));
    world.sleep(a);
    assert!(world.is_asleep(a));
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(awake(&world), [2]);

    let mut sleepers = engine_ecs::query::QueryState::<&Mind, With<Asleep>>::new(&mut world);
    let mut found = Vec::new();
    sleepers.for_each(&mut world, |mind| found.push(mind.0));
    assert_eq!(found, [1], "a query naming Asleep reaches sleepers");

    world.wake(a);
    schedule.run(&mut world);
    let mut now = awake(&world);
    now.sort();
    assert_eq!(now, [1, 2]);
}

fn look_up(minds: Query<&Mind>, target: Res<Target>, mut log: ResMut<Log>) {
    log.0
        .push(format!("{:?}", minds.get(target.0).map(|m| m.0)));
}

#[derive(Debug)]
struct Target(Entity);

#[test]
fn a_lookup_skips_a_sleeping_entity_too() {
    let mut world = world();
    let a = world.spawn((Mind(1),));
    world.insert_resource(Target(a));
    world.sleep(a);
    let mut schedule = Schedule::new();
    schedule.add(look_up);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(log(&world), ["None"]);
}

#[test]
fn a_text_query_skips_sleepers_too() {
    let mut world = world();
    let a = world.spawn((Mind(1),));
    world.spawn((Mind(2),));
    world.sleep(a);
    assert_eq!(DslQuery::parse(&world, "Mind").unwrap().count(&world), 1);
    assert_eq!(
        DslQuery::parse(&world, "Mind, with Asleep")
            .unwrap()
            .count(&world),
        1
    );
}

#[test]
fn a_signal_wakes_its_entity_and_reaches_observers() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    world.sleep(a);
    world.signal(a, Gossip("news"));
    assert!(!world.is_asleep(a));
    assert_eq!(log(&world), ["1 heard news"]);
}

#[test]
fn a_delayed_signal_arrives_as_its_step_begins() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    world.sleep(a);
    // A tenth of a second at the default 60 Hz is six steps.
    world.signal_after(a, Gossip("late"), 0.1);
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    for _ in 0..6 {
        schedule.run(&mut world);
        assert_eq!(awake(&world), Vec::<u32>::new(), "step {}", world.step());
    }
    schedule.run(&mut world);
    assert_eq!(log(&world), ["1 heard late"]);
    assert_eq!(awake(&world), [1], "awake for the step it arrived in");
}

#[test]
fn a_delay_rounds_up_to_a_whole_step() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    world.signal_after(a, Gossip("soon"), 0.001);
    assert_eq!(log(&world), Vec::<String>::new());
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    schedule.run(&mut world);
    assert_eq!(log(&world), ["1 heard soon"]);
}

#[test]
fn signals_due_together_arrive_in_the_order_sent() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    let b = world.spawn((Mind(2),));
    world.signal_after(b, Gossip("first"), 0.05);
    world.signal_after(a, Gossip("second"), 0.05);
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    for _ in 0..4 {
        schedule.run(&mut world);
    }
    assert_eq!(log(&world), ["2 heard first", "1 heard second"]);
}

#[test]
fn a_signal_to_a_despawned_entity_is_dropped() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    world.signal_after(a, Gossip("lost"), 0.02);
    world.despawn(a);
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    assert_eq!(log(&world), Vec::<String>::new());
}

fn put_to_sleep_and_call_back(mut commands: Commands, mut q: Query<Entity, With<Mind>>) {
    q.for_each(|entity| {
        commands.sleep(entity);
        commands.signal_after(entity, Gossip("morning"), 0.02);
    });
}

#[test]
fn commands_can_sleep_and_signal() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    let mut once = Schedule::new();
    once.add(put_to_sleep_and_call_back);
    once.build(&mut world).unwrap();
    once.run(&mut world);
    assert!(world.is_asleep(a));
    let mut schedule = counting();
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    schedule.run(&mut world);
    assert_eq!(log(&world), ["1 heard morning"]);
    assert!(!world.is_asleep(a));
}

#[test]
fn a_zero_delay_arrives_at_once() {
    let mut world = world();
    world.observe(heard);
    let a = world.spawn((Mind(1),));
    world.signal_after(a, Gossip("now"), 0.0);
    assert_eq!(log(&world), ["1 heard now"]);
}

#[test]
#[should_panic(expected = "NaN")]
fn a_nan_delay_is_refused() {
    let mut world = world();
    let a = world.spawn((Mind(1),));
    world.signal_after(a, Gossip("never"), f64::NAN);
}
