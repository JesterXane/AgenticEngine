//! Systems as plain functions, with access read from their signatures (`docs/design/ecs.md`,
//! "Scheduling and parallelism"; `DECISIONS.md`, "ECS Phase 1 plan", step 3).

use engine_ecs::bundle::PerChunk;
use engine_ecs::commands::Commands;
use engine_ecs::component::{ChunkComponent, Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::query::{ChunkMut, ChunkRef, Query, With, Without};
use engine_ecs::schedule::{IntoSystem, Res, ResMut, Schedule, ScheduleError};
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
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Time {
    dt: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Log(Vec<&'static str>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds(u32);
impl ChunkComponent for Bounds {}

/// The plan's own example, but for the name of its chunk visit.
fn movement(mut q: Query<(&mut Position, &Velocity), Without<Frozen>>, time: Res<Time>) {
    q.for_each_chunk(|mut chunk| {
        for (pos, vel) in chunk.iter_mut() {
            pos.0 += vel.0 * time.dt;
        }
    });
}

fn run_once(world: &mut World, schedule: &mut Schedule) {
    schedule.build(world).expect("the schedule builds");
    schedule.run(world);
}

#[test]
fn the_plans_example_runs() {
    let mut world = World::new();
    world.insert_resource(Time { dt: 0.5 });
    let moving = world.spawn((Position(1.0), Velocity(2.0)));
    let frozen = world.spawn((Position(1.0), Velocity(2.0), Frozen));

    let mut schedule = Schedule::new();
    schedule.add(movement);
    run_once(&mut world, &mut schedule);

    assert_eq!(world.get::<Position>(moving), Some(&Position(2.0)));
    assert_eq!(world.get::<Position>(frozen), Some(&Position(1.0)));
}

#[test]
fn a_schedule_runs_again_and_sees_new_archetypes() {
    fn tally(mut q: Query<&Health>, mut count: ResMut<u32>) {
        q.for_each(|health| *count += health.0);
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(tally);
    schedule.build(&mut world).unwrap();

    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&0));
    world.spawn(Health(1));
    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&1));
    world.spawn((Health(10), Position(0.0)));
    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&12));
}

#[test]
fn a_system_can_take_no_parameters_or_many() {
    fn none() {}
    fn many(
        _: Query<&Health>,
        _: Query<&Position>,
        _: Query<&Velocity>,
        _: Query<Entity>,
        _: Res<Time>,
        _: Commands,
    ) {
    }
    let mut world = World::new();
    world.insert_resource(Time::default());
    let mut schedule = Schedule::new();
    schedule.add(none);
    schedule.add(many);
    run_once(&mut world, &mut schedule);
}

#[test]
fn closures_are_systems_too() {
    let mut world = World::new();
    world.insert_resource(0u32);
    let amount = 7;
    let mut schedule = Schedule::new();
    schedule.add((move |mut count: ResMut<u32>| *count += amount).named("add"));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<u32>(), Some(&7));
}

#[test]
fn a_systems_name_comes_from_its_function() {
    fn sim_step() {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(sim_step);
    schedule.add((|| {}).named("custom"));
    schedule.build(&mut world).unwrap();
    assert_eq!(schedule.order(), ["sim_step", "custom"]);
}

// --- Order

fn log_a(mut log: ResMut<Log>) {
    log.0.push("a");
}
fn log_b(mut log: ResMut<Log>) {
    log.0.push("b");
}
fn log_c(mut log: ResMut<Log>) {
    log.0.push("c");
}

fn log_world() -> World {
    let mut world = World::new();
    world.insert_resource(Log::default());
    world
}

#[test]
fn systems_run_in_the_order_added_unless_told_otherwise() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("log_b").ambiguous_with("log_c"));
    schedule.add(log_b.ambiguous_with("log_c"));
    schedule.add(log_c);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Log>().unwrap().0, ["a", "b", "c"]);
}

#[test]
fn before_and_after_set_the_order() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("log_b"));
    schedule.add(log_b.after("log_c"));
    schedule.add(log_c);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Log>().unwrap().0, ["c", "b", "a"]);

    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.before("log_a"));
    schedule.add(log_c.before("log_b"));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Log>().unwrap().0, ["c", "b", "a"]);
}

#[test]
fn a_set_orders_its_members_together() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("early"));
    schedule.add(log_b.in_set("early"));
    schedule.add(log_c.in_set("early").ambiguous_with("log_b"));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Log>().unwrap().0, ["b", "c", "a"]);
}

#[test]
fn run_conditions_decide_each_run() {
    fn count(mut n: ResMut<u32>) {
        *n += 1;
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    world.insert_resource(false);
    let mut schedule = Schedule::new();
    schedule.add(count.run_if(|on: Res<bool>| *on));
    schedule.build(&mut world).unwrap();

    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&0));
    *world.resource_mut::<bool>().unwrap() = true;
    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&1));
}

#[test]
fn a_condition_sees_what_earlier_systems_did() {
    fn open(mut gate: ResMut<bool>) {
        *gate = true;
    }
    fn count(mut n: ResMut<u32>) {
        *n += 1;
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    world.insert_resource(false);
    let mut schedule = Schedule::new();
    schedule.add(open);
    schedule.add(count.after("open").run_if(|gate: Res<bool>| *gate));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<u32>(), Some(&1));
}

#[test]
fn every_condition_has_to_hold() {
    fn count(mut n: ResMut<u32>) {
        *n += 1;
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(count.run_if(|| true).run_if(|| false));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<u32>(), Some(&0));
}

#[test]
fn a_conditions_reads_count_toward_its_systems_access() {
    fn count(mut n: ResMut<u32>) {
        *n += 1;
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    world.insert_resource(false);
    let mut schedule = Schedule::new();
    schedule.add(count.run_if(|on: Res<bool>| *on));
    schedule.build(&mut world).unwrap();
    let plan = schedule.describe(&world);
    assert!(plan.contains("reads bool"), "{plan}");
    assert!(plan.contains("writes u32"), "{plan}");
}

#[test]
fn a_condition_may_read_what_its_system_writes() {
    fn bump(mut n: ResMut<u32>) {
        *n += 1;
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(bump.run_if(|n: Res<u32>| *n < 2));
    schedule.build(&mut world).unwrap();
    for _ in 0..5 {
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<u32>(), Some(&2));
}

#[test]
fn a_condition_that_writes_is_refused() {
    fn system() {}
    fn gate(mut n: ResMut<u32>) -> bool {
        *n += 1;
        true
    }
    fn query_gate(_: Query<&mut Health>) -> bool {
        true
    }
    fn command_gate(_: Commands) -> bool {
        true
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(system.run_if(gate).run_if(query_gate).run_if(command_gate));
    let found = errors(&mut world, &mut schedule);
    assert_eq!(found.len(), 3, "{found:?}");
    for error in &found {
        assert!(
            matches!(error, ScheduleError::ConditionWrites { .. }),
            "{error:?}"
        );
        assert!(error.to_string().contains("system"), "{error}");
    }
}

#[test]
fn a_conditions_missing_resource_is_refused() {
    fn system() {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(system.run_if(|_: Res<Time>| true));
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::MissingResource { .. }),
        "{found:?}"
    );
}

// --- Commands and sync points

fn spawner(mut commands: Commands) {
    commands.spawn(Health(1));
}

fn counter(mut q: Query<&Health>, mut n: ResMut<u32>) {
    *n = 0;
    q.for_each(|_| *n += 1);
}

#[test]
fn commands_apply_when_the_schedule_ends_with_no_system_needing_them_sooner() {
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(spawner);
    schedule.add(counter.before("spawner"));
    schedule.build(&mut world).unwrap();
    assert_eq!(schedule.sync_points(), 0);

    schedule.run(&mut world);
    assert_eq!(world.len(), 1);
    assert_eq!(world.resource::<u32>(), Some(&0), "it ran first");
    schedule.run(&mut world);
    assert_eq!(world.len(), 2);
    assert_eq!(
        world.resource::<u32>(),
        Some(&1),
        "last run's spawn applied"
    );
}

#[test]
fn a_sync_point_goes_in_where_a_later_system_needs_the_result() {
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(spawner);
    schedule.add(counter.after("spawner"));
    schedule.build(&mut world).unwrap();
    assert_eq!(schedule.sync_points(), 1);

    schedule.run(&mut world);
    assert_eq!(world.len(), 1);
    assert_eq!(world.resource::<u32>(), Some(&1), "it saw this run's spawn");
}

#[test]
fn an_order_with_no_commands_needs_no_sync_point() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.after("log_a"));
    schedule.add(log_c.after("log_b"));
    schedule.build(&mut world).unwrap();
    assert_eq!(schedule.sync_points(), 0);
}

#[test]
fn commands_from_several_systems_apply_in_system_order() {
    fn first(mut commands: Commands) {
        commands.spawn(Health(1));
    }
    fn second(mut commands: Commands) {
        commands.spawn(Health(2));
    }
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(first);
    schedule.add(second.after("first"));
    schedule.add((|| {}).named("last").after("second"));
    run_once(&mut world, &mut schedule);
    let mut seen = Vec::new();
    let mut query = engine_ecs::query::QueryState::<&Health>::new(&mut world);
    query.for_each(&mut world, |health| seen.push(health.0));
    assert_eq!(seen, [1, 2]);
}

#[test]
fn an_exclusive_system_gets_the_whole_world_at_a_sync_point() {
    fn make(mut commands: Commands) {
        commands.spawn(Health(5));
    }
    fn exclusive(world: &mut World) {
        let e = world.spawn(Health(6));
        world.insert(e, Position(0.0));
        *world.resource_mut::<u32>().unwrap() = world.len();
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(make);
    schedule.add_exclusive("exclusive", exclusive).after("make");
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<u32>(), Some(&2), "make's spawn came first");
}

// --- Random access

#[test]
fn a_query_can_read_one_entity() {
    fn lookup(
        q: Query<(&Position, Option<&Health>)>,
        target: Res<Option<Entity>>,
        mut out: ResMut<f64>,
    ) {
        if let Some(target) = *target
            && let Some((position, health)) = q.get(target)
        {
            *out = position.0 + f64::from(health.map_or(0, |h| h.0));
        }
    }
    let mut world = World::new();
    let a = world.spawn((Position(10.0), Health(1)));
    world.insert_resource(Some(a));
    world.insert_resource(0.0f64);
    let mut schedule = Schedule::new();
    schedule.add(lookup);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<f64>(), Some(&11.0));
}

#[test]
fn a_query_says_when_an_entity_doesnt_qualify() {
    fn check(
        q: Query<&Health, With<Frozen>>,
        targets: Res<Vec<Entity>>,
        mut found: ResMut<Vec<bool>>,
    ) {
        for target in targets.iter() {
            found.push(q.get(*target).is_some());
        }
    }
    let mut world = World::new();
    let yes = world.spawn((Health(1), Frozen));
    let no = world.spawn(Health(2));
    let gone = world.spawn((Health(3), Frozen));
    world.despawn(gone);
    world.insert_resource(vec![yes, no, gone]);
    world.insert_resource(Vec::<bool>::new());
    let mut schedule = Schedule::new();
    schedule.add(check);
    run_once(&mut world, &mut schedule);
    assert_eq!(
        world.resource::<Vec<bool>>().unwrap(),
        &[true, false, false]
    );
}

#[test]
fn a_query_can_change_one_entity() {
    fn poke(mut q: Query<&mut Health>, target: Res<Entity>) {
        if let Some(health) = q.get_mut(*target) {
            health.0 += 1;
        }
    }
    let mut world = World::new();
    let a = world.spawn(Health(1));
    world.spawn(Health(10));
    world.insert_resource(a);
    let mut schedule = Schedule::new();
    schedule.add(poke);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.get::<Health>(a), Some(&Health(2)));
}

#[test]
fn queries_can_nest_when_their_access_doesnt_conflict() {
    fn pair(mut outer: Query<&mut Position>, mut inner: Query<&Velocity>) {
        outer.for_each(|position| {
            inner.for_each(|velocity| position.0 += velocity.0);
        });
    }
    let mut world = World::new();
    let a = world.spawn((Position(0.0), Velocity(1.0)));
    let b = world.spawn((Position(0.0), Velocity(2.0)));
    let mut schedule = Schedule::new();
    schedule.add(pair);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.get::<Position>(a), Some(&Position(3.0)));
    assert_eq!(world.get::<Position>(b), Some(&Position(3.0)));
}

#[test]
fn sparse_terms_work_in_systems() {
    fn burn(mut q: Query<(&mut Health, &Burning)>) {
        q.for_each(|(health, burning)| health.0 -= burning.0);
    }
    let mut world = World::new();
    let a = world.spawn((Health(10), Burning(3)));
    let b = world.spawn(Health(10));
    let mut schedule = Schedule::new();
    schedule.add(burn);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.get::<Health>(a), Some(&Health(7)));
    assert_eq!(world.get::<Health>(b), Some(&Health(10)));
}

#[test]
fn a_query_filters_one_entity_as_it_does_all_of_them() {
    fn check(
        q: Query<Entity, Without<Frozen>>,
        targets: Res<Vec<Entity>>,
        mut found: ResMut<Vec<bool>>,
    ) {
        for target in targets.iter() {
            found.push(q.get(*target).is_some());
        }
    }
    let mut world = World::new();
    let free = world.spawn(Health(1));
    let frozen = world.spawn((Health(2), Frozen));
    world.insert_resource(vec![free, frozen]);
    world.insert_resource(Vec::<bool>::new());
    let mut schedule = Schedule::new();
    schedule.add(check);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Vec<bool>>().unwrap(), &[true, false]);
}

#[test]
fn per_chunk_terms_give_a_system_its_values() {
    fn tally(mut q: Query<&Health, ChunkMut<Bounds>>) {
        q.for_each_chunk(|mut chunk| {
            let total: u32 = chunk.iter_mut().map(|health| health.0).sum();
            chunk.per_chunk_mut::<Bounds>().unwrap().0 = total;
        });
    }
    fn read(mut q: Query<&Health, ChunkRef<Bounds>>, mut out: ResMut<u32>) {
        q.for_each_chunk(|chunk| *out = chunk.per_chunk::<Bounds>().unwrap().0);
    }
    let mut world = World::new();
    world.insert_resource(0u32);
    world.spawn((Health(2), PerChunk::<Bounds>::new()));
    world.spawn((Health(3), PerChunk::<Bounds>::new()));
    let mut schedule = Schedule::new();
    schedule.add(tally);
    schedule.add(read.after("tally"));
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<u32>(), Some(&5));
}

// --- Resources

#[test]
fn resources_can_be_set_read_and_taken() {
    let mut world = World::new();
    assert_eq!(world.resource::<u32>(), None);
    assert_eq!(world.insert_resource(1u32), None);
    assert_eq!(world.insert_resource(2u32), Some(1));
    *world.resource_mut::<u32>().unwrap() += 1;
    assert_eq!(world.resource::<u32>(), Some(&3));
    assert_eq!(world.remove_resource::<u32>(), Some(3));
    assert_eq!(world.resource::<u32>(), None);
}

// --- What a build refuses

fn errors(world: &mut World, schedule: &mut Schedule) -> Vec<ScheduleError> {
    schedule.build(world).expect_err("the schedule is refused")
}

#[test]
fn two_conflicting_queries_in_one_system_are_refused_by_name() {
    fn bad(_: Query<&mut Health>, _: Query<&Health>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(bad);
    let found = errors(&mut world, &mut schedule);
    assert_eq!(found.len(), 1, "{found:?}");
    let message = found[0].to_string();
    assert!(message.contains("bad"), "{message}");
    assert!(message.contains("Health"), "{message}");
}

#[test]
fn a_query_that_aliases_itself_is_refused_by_name_without_panicking() {
    fn bad(_: Query<(&mut Health, &Health)>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(bad);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::Conflict { .. }),
        "{found:?}"
    );
    let message = found[0].to_string();
    assert!(
        message.contains("bad") && message.contains("Health"),
        "{message}"
    );
}

#[test]
fn per_chunk_terms_conflict_like_any_other_access() {
    fn bad(_: Query<&Health, ChunkMut<Bounds>>, _: Query<&Position, ChunkRef<Bounds>>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(bad);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::Conflict { .. }),
        "{found:?}"
    );
    assert!(found[0].to_string().contains("Bounds"), "{}", found[0]);
}

#[test]
fn filters_that_only_differ_row_by_row_dont_keep_queries_apart() {
    #[derive(Clone, Copy)]
    struct Toggled;
    impl Component for Toggled {
        const ENABLEABLE: bool = true;
    }
    // A chunk view reaches every row of a column, so an enable bit can't keep these two apart.
    fn bad(_: Query<&mut Health, With<Toggled>>, _: Query<&mut Health, Without<Toggled>>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(bad);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::Conflict { .. }),
        "{found:?}"
    );
}

#[test]
fn queries_kept_apart_by_their_filters_are_allowed() {
    fn apart(mut a: Query<&mut Health, With<Frozen>>, mut b: Query<&mut Health, Without<Frozen>>) {
        a.for_each(|health| health.0 += 1);
        b.for_each(|health| health.0 += 2);
    }
    let mut world = World::new();
    let frozen = world.spawn((Health(0), Frozen));
    let free = world.spawn(Health(0));
    let mut schedule = Schedule::new();
    schedule.add(apart);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.get::<Health>(frozen), Some(&Health(1)));
    assert_eq!(world.get::<Health>(free), Some(&Health(2)));
}

#[test]
fn a_resource_written_and_read_in_one_system_is_refused() {
    fn bad(_: ResMut<u32>, _: Res<u32>) {}
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(bad);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::Conflict { .. }),
        "{found:?}"
    );
    assert!(found[0].to_string().contains("u32"), "{}", found[0]);
}

#[test]
fn a_missing_resource_is_refused_by_name() {
    fn needs(_: Res<Time>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(needs);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::MissingResource { .. }),
        "{found:?}"
    );
    let message = found[0].to_string();
    assert!(
        message.contains("needs") && message.contains("Time"),
        "{message}"
    );
}

#[test]
fn an_order_naming_nothing_is_refused_with_what_exists() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("log_z"));
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::UnknownLabel { .. }),
        "{found:?}"
    );
    let message = found[0].to_string();
    assert!(
        message.contains("log_z") && message.contains("log_a"),
        "{message}"
    );
}

#[test]
fn two_systems_with_one_name_are_refused() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_a);
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::DuplicateName { .. }),
        "{found:?}"
    );
}

#[test]
fn an_order_cycle_is_refused_naming_the_systems() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("log_b"));
    schedule.add(log_b.after("log_a"));
    let found = errors(&mut world, &mut schedule);
    assert!(matches!(found[0], ScheduleError::Cycle { .. }), "{found:?}");
    let message = found[0].to_string();
    assert!(
        message.contains("log_a") && message.contains("log_b"),
        "{message}"
    );
}

#[test]
fn a_build_reports_every_problem_at_once() {
    fn bad(_: Query<&mut Health>, _: Query<&mut Health>) {}
    fn needs(_: Res<Time>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(bad);
    schedule.add(needs.after("nothing"));
    let found = errors(&mut world, &mut schedule);
    assert!(found.len() >= 3, "{found:?}");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "build")]
fn adding_a_system_means_building_again() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(|| {});
    schedule.build(&mut world).unwrap();
    schedule.add((|| {}).named("another"));
    schedule.run(&mut world);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "another world")]
fn a_schedule_runs_only_on_the_world_it_was_built_for() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(|| {});
    schedule.build(&mut world).unwrap();
    schedule.run(&mut World::new());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "remove")]
fn removing_a_resource_a_system_needs_says_so() {
    fn needs(_: Res<u32>) {}
    let mut world = World::new();
    world.insert_resource(0u32);
    let mut schedule = Schedule::new();
    schedule.add(needs);
    schedule.build(&mut world).unwrap();
    world.remove_resource::<u32>();
    schedule.run(&mut world);
}

#[test]
fn a_schedule_can_build_twice() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.build(&mut world).unwrap();
    schedule.add(log_b.before("log_a"));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Log>().unwrap().0, ["b", "a"]);
}

#[test]
fn an_exclusive_system_takes_an_order_and_can_be_named() {
    fn first(world: &mut World) {
        world.resource_mut::<Log>().unwrap().0.push("first");
    }
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("first"));
    schedule.add_exclusive("first", first).after("log_b");
    schedule.add(log_b);
    run_once(&mut world, &mut schedule);
    assert_eq!(world.resource::<Log>().unwrap().0, ["b", "first", "a"]);
}

#[test]
fn a_set_and_a_system_cant_share_a_name() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.in_set("log_a"));
    let found = errors(&mut world, &mut schedule);
    assert!(
        matches!(found[0], ScheduleError::DuplicateName { .. }),
        "{found:?}"
    );
}

#[test]
fn a_cycle_names_only_the_systems_in_it() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.after("log_b"));
    schedule.add(log_b.after("log_a"));
    schedule.add(log_c.after("log_a"));
    let found = errors(&mut world, &mut schedule);
    assert!(!found[0].to_string().contains("log_c"), "{}", found[0]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "build")]
fn running_an_unbuilt_schedule_panics() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(|| {});
    schedule.run(&mut world);
}

#[test]
fn a_built_schedule_describes_itself() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.after("log_a"));
    schedule.build(&mut world).unwrap();
    let plan = schedule.describe(&world);
    assert!(plan.contains("log_a"), "{plan}");
    assert!(plan.contains("log_b"), "{plan}");
    assert!(plan.contains("writes Log"), "{plan}");
}
