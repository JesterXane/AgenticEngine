//! Strict ambiguity detection and named phases (`docs/design/ecs.md`, "Scheduling and parallelism";
//! `DECISIONS.md`, "ECS ambiguity detection" and "ECS phases").

use engine_ecs::commands::Commands;
use engine_ecs::component::{Component, Storage};
use engine_ecs::query::{Query, QueryState, With, Without};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut, Schedule, ScheduleError};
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Toggled;
impl Component for Toggled {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Log(Vec<&'static str>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Score(u32);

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

fn ambiguities(found: &[ScheduleError]) -> Vec<(String, String, Vec<String>)> {
    found
        .iter()
        .filter_map(|error| match error {
            ScheduleError::Ambiguity {
                first,
                second,
                data,
            } => Some((first.clone(), second.clone(), data.clone())),
            _ => None,
        })
        .collect()
}

// --- Ambiguity

#[test]
fn two_unordered_writers_are_refused_naming_both_and_the_data() {
    fn write_a(_: Query<&mut Position>) {}
    fn write_b(_: Query<&mut Position>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(write_a);
    schedule.add(write_b);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(
        ambiguities(&found),
        [("write_a".into(), "write_b".into(), vec!["Position".into()])]
    );
    let message = found[0].to_string();
    for word in [
        "write_a",
        "write_b",
        "Position",
        ".after",
        ".ambiguous_with",
    ] {
        assert!(message.contains(word), "{word}: {message}");
    }
}

#[test]
fn a_writer_and_a_reader_are_refused_either_way_round() {
    fn write(_: Query<&mut Position>) {}
    fn read(_: Query<&Position>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(read);
    schedule.add(write);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(ambiguities(&found).len(), 1);
}

#[test]
fn two_readers_are_fine() {
    fn read_a(_: Query<&Position>, _: Res<Score>) {}
    fn read_b(_: Query<&Position>, _: Res<Score>) {}
    let mut world = World::new();
    world.insert_resource(Score::default());
    let mut schedule = Schedule::new();
    schedule.add(read_a);
    schedule.add(read_b);
    schedule.build(&mut world).unwrap();
}

#[test]
fn different_data_is_fine() {
    fn write_a(_: Query<&mut Position>) {}
    fn write_b(_: Query<&mut Velocity>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(write_a);
    schedule.add(write_b);
    schedule.build(&mut world).unwrap();
}

#[test]
fn resources_count() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(
        ambiguities(&found),
        [("log_a".into(), "log_b".into(), vec!["Log".into()])]
    );
}

#[test]
fn a_filter_keeping_archetypes_apart_settles_it() {
    fn frozen(_: Query<&mut Position, With<Frozen>>) {}
    fn free(_: Query<&mut Position, Without<Frozen>>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(frozen);
    schedule.add(free);
    schedule.build(&mut world).unwrap();
}

#[test]
fn a_filter_telling_only_rows_apart_doesnt_settle_it() {
    fn on(_: Query<&mut Position, With<Toggled>>) {}
    fn off(_: Query<&mut Position, Without<Toggled>>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(on);
    schedule.add(off);
    assert_eq!(
        ambiguities(&schedule.build(&mut world).unwrap_err()).len(),
        1
    );
}

#[test]
fn sparse_components_count() {
    fn hurt(_: Query<&mut Burning>) {}
    fn heal(_: Query<&mut Burning>) {}
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(hurt);
    schedule.add(heal);
    assert_eq!(
        ambiguities(&schedule.build(&mut world).unwrap_err()).len(),
        1
    );
}

#[test]
fn an_order_settles_it_even_through_a_third_system() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.after("log_a"));
    schedule.add(log_c.after("log_b"));
    schedule.build(&mut world).unwrap();
}

#[test]
fn a_set_settles_it_for_every_member() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.in_set("first"));
    schedule.add(log_b.after("first"));
    schedule.build(&mut world).unwrap();
}

#[test]
fn every_unordered_pair_is_reported() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b);
    schedule.add(log_c);
    assert_eq!(
        ambiguities(&schedule.build(&mut world).unwrap_err()).len(),
        3
    );
}

#[test]
fn several_shared_things_are_all_named() {
    fn one(_: Query<(&mut Position, &mut Velocity)>, _: ResMut<Score>) {}
    fn two(_: Query<(&Position, &Velocity)>, _: Res<Score>) {}
    let mut world = World::new();
    world.insert_resource(Score::default());
    let mut schedule = Schedule::new();
    schedule.add(one);
    schedule.add(two);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(ambiguities(&found)[0].2, ["Position", "Velocity", "Score"]);
}

#[test]
fn a_conditions_read_counts() {
    fn write(mut score: ResMut<Score>) {
        score.0 += 1;
    }
    fn gated() {}
    let mut world = World::new();
    world.insert_resource(Score::default());
    let mut schedule = Schedule::new();
    schedule.add(write);
    schedule.add(gated.run_if(|score: Res<Score>| score.0 > 0));
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(
        ambiguities(&found),
        [("write".into(), "gated".into(), vec!["Score".into()])]
    );
}

#[test]
fn commands_alone_are_no_conflict_and_apply_in_order() {
    fn spawn_one(mut commands: Commands) {
        commands.spawn(Position(1.0));
    }
    fn spawn_two(mut commands: Commands) {
        commands.spawn(Position(2.0));
    }
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(spawn_one);
    schedule.add(spawn_two);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let mut seen = Vec::new();
    QueryState::<&Position>::new(&mut world).for_each(&mut world, |p| seen.push(p.0));
    assert_eq!(seen, [1.0, 2.0]);
}

// --- Opting out, per pair

#[test]
fn a_pair_can_opt_out_from_either_side_and_keeps_the_order_added() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("log_b"));
    schedule.add(log_b);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Log>().unwrap().0, ["a", "b"]);

    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add(log_b.ambiguous_with("log_a"));
    schedule.build(&mut world).unwrap();
}

#[test]
fn opting_out_covers_only_that_pair() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("log_b"));
    schedule.add(log_b);
    schedule.add(log_c);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(
        ambiguities(&found),
        [
            ("log_a".into(), "log_c".into(), vec!["Log".into()]),
            ("log_b".into(), "log_c".into(), vec!["Log".into()]),
        ]
    );
}

#[test]
fn opting_out_against_a_set_covers_each_pair_with_its_members() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("others"));
    schedule.add(log_b.in_set("others").before("log_c"));
    schedule.add(log_c.in_set("others"));
    schedule.build(&mut world).unwrap();
}

#[test]
fn opting_out_against_nothing_is_refused() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("log_z"));
    let found = schedule.build(&mut world).unwrap_err();
    assert!(
        matches!(found[0], ScheduleError::UnknownLabel { .. }),
        "{found:?}"
    );
}

#[test]
fn a_built_schedule_says_which_pairs_opted_out() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.ambiguous_with("log_b"));
    schedule.add(log_b);
    schedule.build(&mut world).unwrap();
    let plan = schedule.describe(&world);
    assert!(
        plan.contains("either order: log_a, log_b over Log"),
        "{plan}"
    );
}

// --- Exclusive systems

#[test]
fn an_unordered_exclusive_system_is_refused_like_any_conflict() {
    fn first(world: &mut World) {
        world.resource_mut::<Log>().unwrap().0.push("x");
    }
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule.add_exclusive("snapshot", first);
    let found = schedule.build(&mut world).unwrap_err();
    assert_eq!(
        ambiguities(&found),
        [(
            "log_a".into(),
            "snapshot".into(),
            vec!["the whole world".into()]
        )]
    );
}

#[test]
fn an_exclusive_system_can_opt_out_or_be_ordered() {
    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a);
    schedule
        .add_exclusive("snapshot", |_| {})
        .ambiguous_with("log_a");
    schedule.build(&mut world).unwrap();

    let mut world = log_world();
    let mut schedule = Schedule::new();
    schedule.add(log_a.in_set("sim"));
    schedule.add_exclusive("snapshot", |_| {}).after("sim");
    schedule.build(&mut world).unwrap();
}

#[test]
fn two_unordered_exclusive_systems_are_refused() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add_exclusive("one", |_| {});
    schedule.add_exclusive("two", |_| {});
    assert_eq!(
        ambiguities(&schedule.build(&mut world).unwrap_err()).len(),
        1
    );
}

#[test]
fn a_system_touching_nothing_has_no_quarrel_with_an_exclusive_one() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add((|| {}).named("idle"));
    schedule.add_exclusive("snapshot", |_| {});
    schedule.build(&mut world).unwrap();
}

#[test]
fn a_system_recording_commands_has_a_quarrel_with_an_exclusive_one() {
    fn spawner(mut commands: Commands) {
        commands.spawn(Position(1.0));
    }
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(spawner);
    schedule.add_exclusive("snapshot", |_| {});
    assert_eq!(
        ambiguities(&schedule.build(&mut world).unwrap_err()).len(),
        1
    );
}

// --- Phases

fn record(name: &'static str) -> impl FnMut(ResMut<Log>) {
    move |mut log: ResMut<Log>| log.0.push(name)
}

fn every_phase() -> Phases {
    let mut phases = Phases::new();
    for (phase, name) in [
        (Phase::FrameEnd, "frame end"),
        (Phase::Presentation, "presentation"),
        (Phase::PostPhysics, "post-physics"),
        (Phase::Physics, "physics"),
        (Phase::PrePhysics, "pre-physics"),
        (Phase::Input, "input"),
    ] {
        phases.add(phase, record(name).named("record"));
    }
    phases
}

#[test]
fn a_step_runs_input_through_post_physics_in_that_order() {
    let mut world = log_world();
    let mut phases = every_phase();
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<Log>().unwrap().0,
        ["input", "pre-physics", "physics", "post-physics"]
    );
}

#[test]
fn a_frame_runs_presentation_then_frame_end() {
    let mut world = log_world();
    let mut phases = every_phase();
    phases.build(&mut world).unwrap();
    phases.run_frame(&mut world);
    assert_eq!(
        world.resource::<Log>().unwrap().0,
        ["presentation", "frame end"]
    );
}

#[test]
fn steps_and_frames_run_independently() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, record("step").named("record"));
    phases.add(Phase::Presentation, record("frame").named("record"));
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    phases.run_step(&mut world);
    phases.run_frame(&mut world);
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<Log>().unwrap().0,
        ["step", "step", "frame", "step"]
    );
}

#[test]
fn phases_order_systems_so_one_phase_has_no_quarrel_with_another() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, log_a);
    phases.add(Phase::Physics, log_b);
    phases.build(&mut world).unwrap();
}

#[test]
fn one_function_can_run_in_two_phases() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, log_a);
    phases.add(Phase::PostPhysics, log_a);
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(world.resource::<Log>().unwrap().0, ["a", "a"]);
}

#[test]
fn commands_apply_by_the_end_of_their_phase() {
    fn spawner(mut commands: Commands) {
        commands.spawn(Position(1.0));
    }
    fn counter(mut q: Query<&Position>, mut score: ResMut<Score>) {
        q.for_each(|_| score.0 += 1);
    }
    let mut world = World::new();
    world.insert_resource(Score::default());
    let mut phases = Phases::new();
    phases.add(Phase::Input, spawner);
    phases.add(Phase::Physics, counter);
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(world.resource::<Score>(), Some(&Score(1)));
}

#[test]
fn an_order_cant_reach_into_another_phase() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, log_a);
    phases.add(Phase::Physics, log_b.after("log_a"));
    let found = phases.build(&mut world).unwrap_err();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].phase, Phase::Physics);
    assert!(matches!(found[0].error, ScheduleError::UnknownLabel { .. }));
}

#[test]
fn a_build_reports_every_phases_problems_naming_the_phase() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::Input, log_a);
    phases.add(Phase::Input, log_b);
    phases.add(Phase::FrameEnd, log_a);
    phases.add(Phase::FrameEnd, log_b);
    let found = phases.build(&mut world).unwrap_err();
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(
        (found[0].phase, found[1].phase),
        (Phase::Input, Phase::FrameEnd)
    );
    let message = found[1].to_string();
    assert!(
        message.contains("frame end") && message.contains("log_a"),
        "{message}"
    );
}

#[test]
fn exclusive_systems_go_in_phases_too() {
    let mut world = log_world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, log_a.in_set("sim"));
    phases
        .add_exclusive(Phase::Physics, "snapshot", |world: &mut World| {
            world.resource_mut::<Log>().unwrap().0.push("snapshot");
        })
        .after("sim");
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(world.resource::<Log>().unwrap().0, ["a", "snapshot"]);
}

#[test]
fn phases_describe_themselves_in_order() {
    let mut world = log_world();
    let mut phases = every_phase();
    phases.build(&mut world).unwrap();
    let text = phases.describe(&world);
    let input = text.find("input").unwrap();
    let physics = text.find("post-physics").unwrap();
    let end = text.find("frame end").unwrap();
    assert!(input < physics && physics < end, "{text}");
    assert_eq!(phases.schedule(Phase::Physics).order(), ["record"]);
}

#[test]
fn the_phase_lists_cover_all_six_once() {
    assert_eq!(Phase::STEP.len() + Phase::FRAME.len(), 6);
    assert_eq!(Phase::STEP[0], Phase::Input);
    assert_eq!(Phase::FRAME[1], Phase::FrameEnd);
    assert_eq!(Phase::PrePhysics.to_string(), "pre-physics");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "build")]
fn running_unbuilt_phases_panics() {
    let mut world = World::new();
    Phases::new().run_step(&mut world);
}

#[test]
fn a_removed_system_stops_running_and_the_rest_rebuild() {
    #[derive(Default)]
    struct Runs(Vec<&'static str>);
    fn first(mut runs: ResMut<Runs>) {
        runs.0.push("first");
    }
    fn second(mut runs: ResMut<Runs>) {
        runs.0.push("second");
    }

    let mut world = engine_ecs::world::World::new();
    world.insert_resource(Runs::default());
    let mut phases = Phases::new();
    phases.add(Phase::Physics, first.named("first"));
    phases.add(Phase::PostPhysics, second.named("second"));
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(phases.remove(&mut world, "first"), 1);
    assert_eq!(phases.remove(&mut world, "nobody"), 0);
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<Runs>().unwrap().0,
        ["first", "second", "second"]
    );
}
