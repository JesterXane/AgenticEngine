//! Messages and removal tracking (`docs/design/ecs.md`, "Change detection, events and observers";
//! `DECISIONS.md`, "ECS Phase 2 plan", step 2, and "ECS messages and removals, step 2").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::message::{Despawned, MessageReader, MessageWriter, Removed};
use engine_ecs::query::Query;
use engine_ecs::schedule::{IntoSystem, Res, ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Poisoned;
impl Component for Poisoned {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit(u32);

/// What a reader got on its last run.
#[derive(Debug, Default)]
struct Got(Vec<u32>);

#[derive(Debug, Default)]
struct Lost(Vec<Entity>);

#[derive(Debug, Default)]
struct Steps(u32);

fn send_one(mut hits: MessageWriter<Hit>, mut steps: ResMut<Steps>) {
    steps.0 += 1;
    hits.send(Hit(steps.0));
}

#[cfg(not(target_arch = "wasm32"))]
fn send_ten(mut hits: MessageWriter<Hit>, steps: Res<Steps>) {
    hits.send(Hit(10 + steps.0));
}

fn read_hits(mut hits: MessageReader<Hit>, mut got: ResMut<Got>) {
    got.0 = hits.read().map(|hit| hit.0).collect();
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Got::default());
    world.insert_resource(Lost::default());
    world.insert_resource(Steps::default());
    world
}

fn got(world: &World) -> Vec<u32> {
    world.resource::<Got>().unwrap().0.clone()
}

fn lost(world: &World) -> Vec<Entity> {
    let mut list = world.resource::<Lost>().unwrap().0.clone();
    list.sort();
    list
}

#[test]
fn a_message_is_read_after_the_sync_point_and_once() {
    let mut world = world();
    let mut schedule = Schedule::new();
    schedule.add(send_one.named("send"));
    schedule.add(read_hits.after("send"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(got(&world), vec![1]);
    schedule.run(&mut world);
    assert_eq!(got(&world), vec![2], "the first was read already");
}

#[test]
fn a_reader_before_the_sender_gets_it_on_its_next_run() {
    let mut world = world();
    let mut schedule = Schedule::new();
    schedule.add(read_hits.named("read"));
    schedule.add(send_one.after("read"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(got(&world), Vec::<u32>::new());
    schedule.run(&mut world);
    assert_eq!(got(&world), vec![1]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn senders_side_by_side_merge_in_built_order() {
    let mut orders = Vec::new();
    for threads in [1, 4] {
        let mut world = World::with_config(engine_ecs::world::WorldConfig {
            threads: engine_ecs::world::Threads::Exactly(threads),
            ..engine_ecs::world::WorldConfig::default()
        })
        .unwrap();
        world.insert_resource(Got::default());
        world.insert_resource(Steps::default());
        let mut schedule = Schedule::new();
        schedule.add(send_one);
        schedule.add(send_ten.after("send_one"));
        schedule.add(read_hits.after("send_ten"));
        schedule.build(&mut world).unwrap();
        schedule.run(&mut world);
        orders.push(got(&world));
    }
    assert_eq!(orders[0], vec![1, 11]);
    assert_eq!(orders[0], orders[1]);
}

#[derive(Debug, Default)]
struct Slow(Vec<u32>);

fn read_hits_slowly(mut hits: MessageReader<Hit>, mut slow: ResMut<Slow>) {
    slow.0.extend(hits.read().map(|hit| hit.0));
}

fn every_third(steps: Res<Steps>) -> bool {
    steps.0.is_multiple_of(3)
}

#[test]
fn a_message_stays_until_every_reader_has_read_it() {
    let mut world = world();
    world.insert_resource(Slow::default());
    let mut schedule = Schedule::new();
    schedule.add(send_one.named("send"));
    schedule.add(read_hits.after("send"));
    schedule.add(read_hits_slowly.after("send").run_if(every_third));
    schedule.build(&mut world).unwrap();
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<Slow>().unwrap().0, vec![1, 2, 3]);
    assert_eq!(world.pending_messages::<Hit>(), 0);
    schedule.run(&mut world);
    assert_eq!(
        world.pending_messages::<Hit>(),
        1,
        "the slow reader hasn't read it"
    );
}

#[test]
fn a_released_reader_holds_nothing_back() {
    let mut world = world();
    let mut readers = Schedule::new();
    readers.add(read_hits);
    readers.build(&mut world).unwrap();
    world.send_message(Hit(7));
    world.send_message(Hit(8));
    assert_eq!(world.pending_messages::<Hit>(), 2);
    readers.release(&mut world);
    assert_eq!(world.pending_messages::<Hit>(), 0);
    world.send_message(Hit(9));
    assert_eq!(
        world.pending_messages::<Hit>(),
        0,
        "no readers, nothing kept"
    );
}

#[test]
fn a_reader_outside_a_schedule_starts_at_the_end_and_reads_once() {
    let mut world = World::new();
    world.send_message(Hit(1));
    let reader = world.add_message_reader::<Hit>();
    world.send_message(Hit(2));
    world.send_message(Hit(3));
    let mut seen = Vec::new();
    world.read_messages::<Hit>(reader, |hit| seen.push(hit.0));
    assert_eq!(seen, vec![2, 3]);
    seen.clear();
    world.read_messages::<Hit>(reader, |hit| seen.push(hit.0));
    assert_eq!(seen, Vec::<u32>::new());
    world.remove_message_reader(reader);
}

fn removed_poison(mut gone: Removed<Poisoned>, mut lost: ResMut<Lost>) {
    lost.0 = gone.read().collect();
}

fn removed_burning(mut gone: Removed<Burning>, mut lost: ResMut<Lost>) {
    lost.0 = gone.read().collect();
}

fn despawned(mut gone: Despawned, mut lost: ResMut<Lost>) {
    lost.0 = gone.read().collect();
}

#[test]
fn removed_lists_what_lost_a_component_by_removal_or_despawn() {
    let mut world = world();
    let a = world.spawn((Position(0.0), Poisoned));
    let b = world.spawn((Position(0.0), Poisoned));
    let c = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(removed_poison);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![]);

    world.remove::<Poisoned>(a);
    world.despawn(b);
    world.despawn(c);
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![a, b], "c never had it");
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![], "seen once");
}

fn cure(mut commands: Commands, mut q: Query<Entity>, mut steps: ResMut<Steps>) {
    steps.0 += 1;
    if steps.0 == 2 {
        q.for_each(|entity| commands.remove::<Poisoned>(entity));
    }
}

#[test]
fn a_commanded_removal_is_seen_by_a_later_system() {
    let mut world = world();
    let a = world.spawn((Position(0.0), Poisoned));
    let mut schedule = Schedule::new();
    schedule.add(cure.named("cure"));
    schedule.add(removed_poison.after("cure"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![]);
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![a]);
}

#[test]
fn sparse_removals_are_tracked_too() {
    let mut world = world();
    let a = world.spawn((Position(0.0),));
    let b = world.spawn((Position(0.0),));
    world.insert(a, Burning(1));
    world.insert(b, Burning(1));
    let mut schedule = Schedule::new();
    schedule.add(removed_burning);
    schedule.build(&mut world).unwrap();
    world.remove::<Burning>(a);
    world.despawn(b);
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![a, b]);
}

#[test]
fn despawned_lists_despawned_entities_only() {
    let mut world = world();
    let a = world.spawn((Position(0.0), Poisoned));
    let b = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(despawned);
    schedule.build(&mut world).unwrap();
    world.remove::<Poisoned>(a);
    world.despawn(b);
    schedule.run(&mut world);
    assert_eq!(lost(&world), vec![b]);
}

#[test]
fn removals_nobody_reads_are_not_kept() {
    let mut world = World::new();
    let a = world.spawn((Position(0.0), Poisoned));
    world.remove::<Poisoned>(a);
    world.despawn(a);
    assert_eq!(world.pending_removals::<Poisoned>(), 0);
}
