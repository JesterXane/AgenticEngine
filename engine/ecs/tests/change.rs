//! Change ticks: per chunk column, with per-entity ticks opt-in (`docs/design/ecs.md`, "Change
//! detection, events and observers"; `DECISIONS.md`, "ECS Phase 2 plan", step 1, and "ECS change
//! ticks, step 1").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage, Track};
use engine_ecs::dsl::{DslError, DslQuery};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Added, Changed, Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Res, ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity(f64);
impl Component for Velocity {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

/// Tracked per entity, so a change marks its row rather than its chunk.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {
    const TRACK: Track = Track::Entity;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

/// What a reader saw on its last run, sorted.
#[derive(Debug, Default)]
struct Seen(Vec<Entity>);

/// How many times a writer has run.
#[derive(Debug, Default)]
struct Runs(u32);

#[derive(Debug, Default)]
struct Time(f64);

fn sorted(mut list: Vec<Entity>) -> Vec<Entity> {
    list.sort();
    list
}

fn changed_positions(mut q: Query<Entity, Changed<Position>>, mut seen: ResMut<Seen>) {
    seen.0.clear();
    q.for_each(|entity| seen.0.push(entity));
    seen.0.sort();
}

fn added_velocities(mut q: Query<Entity, Added<Velocity>>, mut seen: ResMut<Seen>) {
    seen.0.clear();
    q.for_each(|entity| seen.0.push(entity));
    seen.0.sort();
}

fn changed_health(mut q: Query<Entity, Changed<Health>>, mut seen: ResMut<Seen>) {
    seen.0.clear();
    q.for_each(|entity| seen.0.push(entity));
    seen.0.sort();
}

fn world_with_seen() -> World {
    let mut world = World::new();
    world.insert_resource(Seen::default());
    world.insert_resource(Runs::default());
    world
}

fn built(world: &mut World, schedule: &mut Schedule) {
    schedule.build(world).expect("the schedule builds");
}

fn seen(world: &World) -> Vec<Entity> {
    world.resource::<Seen>().unwrap().0.clone()
}

#[test]
fn changed_finds_only_chunks_written_since_the_systems_last_run() {
    let mut world = world_with_seen();
    let moving = world.spawn((Position(0.0), Velocity(1.0)));
    let still = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(changed_positions);
    built(&mut world, &mut schedule);

    schedule.run(&mut world);
    assert_eq!(
        seen(&world),
        sorted(vec![moving, still]),
        "spawning is a change"
    );
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![], "nothing changed since");

    world.get_mut::<Position>(still).unwrap().0 = 5.0;
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![still], "only the written chunk");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);
}

fn rewrite_changed(mut q: Query<&mut Position, Changed<Position>>, mut runs: ResMut<Runs>) {
    let mut count = 0;
    q.for_each(|position| {
        position.0 += 1.0;
        count += 1;
    });
    runs.0 = count;
}

#[test]
fn a_system_doesnt_see_its_own_writes() {
    let mut world = world_with_seen();
    world.spawn((Position(0.0),));
    world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(rewrite_changed);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(world.resource::<Runs>().unwrap().0, 2);
    schedule.run(&mut world);
    assert_eq!(world.resource::<Runs>().unwrap().0, 0);
}

/// Which run of [`write_when`] writes.
#[derive(Debug)]
struct WriteOn(u32);

/// Writes every position on the run [`WriteOn`] names, and counts its runs.
fn write_when(mut q: Query<&mut Position>, mut runs: ResMut<Runs>, on: Res<WriteOn>) {
    runs.0 += 1;
    if runs.0 == on.0 {
        q.for_each(|position| position.0 += 1.0);
    }
}

#[test]
fn a_write_after_a_reader_is_seen_on_its_next_run_and_only_then() {
    let mut world = world_with_seen();
    world.insert_resource(WriteOn(1));
    let a = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(changed_positions.named("reader"));
    schedule.add(write_when.named("late").after("reader"));
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a], "the spawn");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a], "the late write, a run later");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![], "seen once");
}

#[test]
fn a_write_before_a_reader_is_seen_on_the_same_run_and_only_then() {
    let mut world = world_with_seen();
    world.insert_resource(WriteOn(2));
    let a = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(changed_positions.named("reader"));
    schedule.add(write_when.named("early").before("reader"));
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a], "the spawn");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a], "the early write, the same run");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);
}

#[test]
fn added_marks_the_chunks_that_gained_the_component() {
    let mut world = world_with_seen();
    let plain = world.spawn((Position(0.0),));
    let moving = world.spawn((Position(0.0), Velocity(1.0)));
    let mut schedule = Schedule::new();
    schedule.add(added_velocities);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![moving], "spawned with it");
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);

    // It moves into the chunk `moving` is in, and that chunk gained a velocity, so both pass:
    // `Velocity` is tracked per chunk.
    world.insert(plain, Velocity(2.0));
    schedule.run(&mut world);
    assert_eq!(seen(&world), sorted(vec![plain, moving]), "gained it");

    // Moving for another reason brings no addition with it.
    world.insert(moving, Frozen);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);

    // Replacing a value it already has is a change, not an addition.
    world.insert(plain, Velocity(3.0));
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);
}

#[test]
fn a_moved_row_brings_its_recent_change_into_its_new_chunk() {
    let mut world = world_with_seen();
    let a = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(changed_positions);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    world.get_mut::<Position>(a).unwrap().0 = 1.0;
    world.insert(a, Frozen);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a]);
}

#[test]
fn per_entity_tracking_tells_rows_of_one_chunk_apart() {
    let mut world = world_with_seen();
    let rows: Vec<Entity> = (0..3).map(|i| world.spawn((Health(i),))).collect();
    let mut schedule = Schedule::new();
    schedule.add(changed_health);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(seen(&world), rows);

    world.get_mut::<Health>(rows[1]).unwrap().0 = 9;
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![rows[1]], "only the row written");
}

#[test]
fn untracked_changes_cover_the_whole_chunk() {
    let mut world = world_with_seen();
    let rows: Vec<Entity> = (0..3)
        .map(|i| world.spawn((Position(f64::from(i)),)))
        .collect();
    let mut schedule = Schedule::new();
    schedule.add(changed_positions);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    world.get_mut::<Position>(rows[1]).unwrap().0 = 9.0;
    schedule.run(&mut world);
    assert_eq!(
        seen(&world),
        rows,
        "the chunk changed, so all its rows pass"
    );
}

fn heal_one(mut q: Query<(Entity, &mut Health)>, target: Res<Target>) {
    if let Some((_, health)) = q.get_mut(target.0) {
        health.0 += 1;
    }
}

#[derive(Debug)]
struct Target(Entity);

#[test]
fn a_tracked_row_reached_through_a_query_is_marked_alone() {
    let mut world = world_with_seen();
    let rows: Vec<Entity> = (0..3).map(|i| world.spawn((Health(i),))).collect();
    world.insert_resource(Target(rows[2]));
    let mut schedule = Schedule::new();
    schedule.add(heal_one.named("heal"));
    schedule.add(changed_health.after("heal"));
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![rows[2]]);
}

#[test]
fn a_tracked_rows_ticks_move_with_it_when_another_row_leaves() {
    let mut world = world_with_seen();
    let rows: Vec<Entity> = (0..3).map(|i| world.spawn((Health(i),))).collect();
    let mut schedule = Schedule::new();
    schedule.add(changed_health);
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    world.get_mut::<Health>(rows[2]).unwrap().0 = 7;
    // The last row moves into the first's place.
    world.despawn(rows[0]);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![rows[2]]);
}

fn added_burning(mut q: Query<Entity, Added<Burning>>, mut seen: ResMut<Seen>) {
    seen.0.clear();
    q.for_each(|entity| seen.0.push(entity));
    seen.0.sort();
}

fn changed_burning(mut q: Query<Entity, Changed<Burning>>, mut seen: ResMut<Seen>) {
    seen.0.clear();
    q.for_each(|entity| seen.0.push(entity));
    seen.0.sort();
}

#[test]
fn sparse_components_are_tracked_per_entity() {
    let mut world = world_with_seen();
    let rows: Vec<Entity> = (0..3)
        .map(|i| world.spawn((Position(f64::from(i)),)))
        .collect();
    let mut added = Schedule::new();
    added.add(added_burning);
    built(&mut world, &mut added);
    added.run(&mut world);
    assert_eq!(seen(&world), vec![]);
    world.insert(rows[1], Burning(3));
    added.run(&mut world);
    assert_eq!(seen(&world), vec![rows[1]]);

    let mut changed = Schedule::new();
    changed.add(changed_burning);
    built(&mut world, &mut changed);
    changed.run(&mut world);
    world.insert(rows[2], Burning(1));
    world.get_mut::<Burning>(rows[1]).unwrap().0 = 4;
    changed.run(&mut world);
    assert_eq!(seen(&world), sorted(vec![rows[1], rows[2]]));
    changed.run(&mut world);
    assert_eq!(seen(&world), vec![]);
}

fn give_velocity(mut commands: Commands, mut q: Query<Entity>, mut runs: ResMut<Runs>) {
    runs.0 += 1;
    if runs.0 == 2 {
        q.for_each(|entity| commands.insert(entity, Velocity(1.0)));
    }
}

#[test]
fn commands_applied_before_a_reader_are_seen_that_run_and_not_again() {
    let mut world = world_with_seen();
    let a = world.spawn((Position(0.0),));
    let mut schedule = Schedule::new();
    schedule.add(give_velocity.named("give"));
    schedule.add(added_velocities.after("give"));
    built(&mut world, &mut schedule);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![a]);
    schedule.run(&mut world);
    assert_eq!(seen(&world), vec![]);
}

#[test]
fn a_query_outside_a_schedule_keeps_its_own_place() {
    let mut world = World::new();
    let a = world.spawn((Position(0.0),));
    let b = world.spawn((Position(0.0), Velocity(0.0)));
    let mut query = QueryState::<Entity, Changed<Position>>::new(&mut world);
    let collect = |query: &mut QueryState<Entity, Changed<Position>>, world: &mut World| {
        let mut found = Vec::new();
        query.for_each(world, |entity| found.push(entity));
        sorted(found)
    };
    assert_eq!(collect(&mut query, &mut world), sorted(vec![a, b]));
    assert_eq!(collect(&mut query, &mut world), vec![]);
    world.insert(b, Position(2.0));
    assert_eq!(collect(&mut query, &mut world), vec![b]);
}

#[cfg(not(target_arch = "wasm32"))]
fn writer_a(mut q: Query<&mut Position>) {
    q.par_for_each_chunk(|mut chunk| {
        for position in chunk.iter_mut() {
            position.0 += 1.0;
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn writer_b(mut q: Query<&mut Velocity>) {
    q.par_for_each_chunk(|mut chunk| {
        for velocity in chunk.iter_mut() {
            velocity.0 += 1.0;
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn reader(q: Query<(&Position, &Velocity)>, mut runs: ResMut<Runs>) {
    let _ = q;
    runs.0 += 1;
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ticks_are_the_same_on_any_thread_count() {
    use engine_ecs::world::{Threads, WorldConfig};
    let mut ticks = Vec::new();
    for threads in [1, 2, 4] {
        let mut world = World::with_config(WorldConfig {
            threads: Threads::Exactly(threads),
            ..WorldConfig::default()
        })
        .unwrap();
        world.insert_resource(Runs::default());
        for i in 0..2_000 {
            world.spawn((Position(f64::from(i)), Velocity(0.0)));
        }
        let mut schedule = Schedule::new();
        schedule.add(writer_a);
        schedule.add(writer_b);
        schedule.add(reader.after("writer_a").after("writer_b"));
        built(&mut world, &mut schedule);
        for _ in 0..5 {
            schedule.run(&mut world);
        }
        ticks.push(world.change_tick());
    }
    assert!(ticks.iter().all(|tick| *tick == ticks[0]), "{ticks:?}");
}

fn watch_time(time: Res<Time>, mut seen: ResMut<Runs>) {
    seen.0 = u32::from(time.is_changed());
}

fn advance_time(mut time: ResMut<Time>) {
    time.0 += 1.0;
}

#[test]
fn resources_say_whether_they_changed_since_the_reader_last_ran() {
    let mut world = world_with_seen();
    world.insert_resource(Time(0.0));
    let mut watch = Schedule::new();
    watch.add(watch_time);
    built(&mut world, &mut watch);
    watch.run(&mut world);
    assert_eq!(
        world.resource::<Runs>().unwrap().0,
        1,
        "inserting is a change"
    );
    watch.run(&mut world);
    assert_eq!(world.resource::<Runs>().unwrap().0, 0);
    world.resource_mut::<Time>().unwrap().0 = 4.0;
    watch.run(&mut world);
    assert_eq!(
        world.resource::<Runs>().unwrap().0,
        1,
        "changed through the world"
    );

    let mut both = Schedule::new();
    both.add(advance_time.named("advance"));
    both.add(watch_time.after("advance"));
    built(&mut world, &mut both);
    both.run(&mut world);
    both.run(&mut world);
    assert_eq!(
        world.resource::<Runs>().unwrap().0,
        1,
        "taking ResMut marks it"
    );
}

#[test]
fn the_query_language_says_added_and_changed_against_a_tick_it_is_given() {
    let mut world = World::new();
    let a = world.spawn((Position(0.0),));
    let b = world.spawn((Position(0.0), Velocity(0.0)));

    let text = DslQuery::parse(&world, "changed Position").unwrap();
    let typed = QueryState::<Entity, Changed<Position>>::new(&mut world);
    assert_eq!(text.plan(), typed.plan());
    let text_added = DslQuery::parse(&world, "added Velocity").unwrap();
    let typed_added = QueryState::<Entity, Added<Velocity>>::new(&mut world);
    assert_eq!(text_added.plan(), typed_added.plan());

    let mark = world.change_tick();
    assert_eq!(text.entities_since(&world, mark), vec![]);
    world.get_mut::<Position>(a).unwrap().0 = 1.0;
    assert_eq!(text.entities_since(&world, mark), vec![a]);
    assert_eq!(sorted(text.entities_since(&world, 0)), sorted(vec![a, b]));
    assert_eq!(text_added.entities_since(&world, mark), vec![]);
    // `a` joins `b`'s chunk, which gained a velocity, so both pass, as a typed query's would.
    world.insert(a, Velocity(1.0));
    assert_eq!(
        sorted(text_added.entities_since(&world, mark)),
        sorted(vec![a, b])
    );

    assert!(
        matches!(text.try_entities(&world), Err(DslError::NeedsTick { .. })),
        "a changed term needs a tick to compare against"
    );
}

#[test]
fn a_batch_spawned_over_many_chunks_is_added_in_every_one() {
    use engine_ecs::dsl::DslQuery;
    let mut world = World::new();
    world.spawn((Position(0.0), Velocity(0.0), Health(0)));
    let before = world.change_tick();
    // Enough rows to fill several chunks, with chunk-tracked and row-tracked components.
    let made =
        world.spawn_batch((0..5_000).map(|i| (Position(f64::from(i)), Velocity(0.0), Health(1))));
    assert!(
        world.chunk_stats().len() >= 3,
        "the batch spans several chunks"
    );
    let since = |text: &str, tick: u64| {
        DslQuery::parse(&world, text)
            .unwrap()
            .count_since(&world, tick)
    };
    // Chunk ticks cover the whole chunk, so the row spawned first shares the batch's first chunk and
    // counts too; the row-tracked Health tells rows apart.
    for (text, rows) in [
        ("added Position", 5_001),
        ("changed Velocity", 5_001),
        ("added Health", 5_000),
    ] {
        assert_eq!(since(text, before), rows, "{text}");
    }
    // Nothing is new to a reader that has seen the batch.
    let after = world.change_tick();
    for text in ["added Position", "changed Velocity", "added Health"] {
        assert_eq!(since(text, after), 0, "{text}");
    }
    assert_eq!(made.len(), 5_000);
}
