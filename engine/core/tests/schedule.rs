//! The scheduler: systems in a fixed order, with declared reads, writes, sends and receives
//! checked when the schedule is built.

use engine_core::schedule::{Schedule, ScheduleError, System};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Default)]
struct State {
    trace: Vec<&'static str>,
    x: i64,
}

fn first(s: &mut State, _: &i64) {
    s.trace.push("first");
}

fn second(s: &mut State, _: &i64) {
    s.trace.push("second");
}

fn add_input(s: &mut State, input: &i64) {
    s.x += *input;
}

fn double(s: &mut State, _: &i64) {
    s.x *= 2;
}

fn noop(_: &mut State, _: &i64) {}

#[test]
fn systems_run_in_the_given_order_with_the_steps_input() {
    let schedule = Schedule::build(vec![
        System::new("first", first),
        System::new("add", add_input).writes(&["x"]),
        System::new("double", double).reads(&["x"]).writes(&["x"]),
        System::new("second", second),
    ])
    .unwrap();
    let mut state = State::default();
    schedule.run(&mut state, &3);
    assert_eq!(state.trace, ["first", "second"]);
    assert_eq!(state.x, 6, "add then double");
    schedule.run(&mut state, &1);
    assert_eq!(state.x, 14);
    assert_eq!(
        schedule.names().collect::<Vec<_>>(),
        ["first", "add", "double", "second"]
    );
}

#[test]
fn receiving_after_a_sender_has_run_is_fine() {
    assert!(
        Schedule::build(vec![
            System::new("hit", noop).sends(&["hits"]),
            System::new("score", noop).receives(&["hits"]),
        ])
        .is_ok()
    );
}

#[test]
fn receiving_before_any_sender_has_run_is_rejected() {
    let errors = Schedule::build(vec![
        System::new("score", noop).receives(&["hits"]),
        System::new("hit", noop).sends(&["hits"]),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::ReceivedBeforeSent {
            system: "score".into(),
            queue: "hits".into(),
            first_sender: "hit".into(),
        }]
    );
}

#[test]
fn a_system_sending_to_itself_does_not_count_as_an_earlier_sender() {
    let errors = Schedule::build(vec![
        System::new("echo", noop).sends(&["q"]).receives(&["q"]),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::ReceivedBeforeSent {
            system: "echo".into(),
            queue: "q".into(),
            first_sender: "echo".into(),
        }]
    );
}

#[test]
fn receiving_a_queue_nobody_sends_is_rejected() {
    let errors = Schedule::build(vec![System::new("score", noop).receives(&["hits"])]).unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::NeverSent {
            system: "score".into(),
            queue: "hits".into(),
        }]
    );
}

#[test]
fn a_queue_nobody_receives_is_rejected() {
    let errors = Schedule::build(vec![
        System::new("hit", noop).sends(&["hits"]),
        System::new("boom", noop).sends(&["hits"]),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::NeverReceived {
            queue: "hits".into(),
            senders: vec!["hit".into(), "boom".into()],
        }]
    );
}

#[test]
fn a_resource_nobody_writes_is_rejected() {
    let errors = Schedule::build(vec![
        System::new("move", noop)
            .reads(&["world", "settings"])
            .writes(&["world"]),
        System::new("draw", noop).reads(&["settings"]),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::NeverWritten {
            resource: "settings".into(),
            readers: vec!["move".into(), "draw".into()],
        }]
    );
}

#[test]
fn reading_a_resource_written_later_in_the_step_is_fine() {
    // Last step's value: allowed, unlike event queues.
    assert!(
        Schedule::build(vec![
            System::new("draw", noop).reads(&["x"]),
            System::new("move", noop).writes(&["x"]),
        ])
        .is_ok()
    );
}

#[test]
fn duplicate_names_are_rejected() {
    let errors = Schedule::build(vec![
        System::new("move", noop),
        System::new("draw", noop),
        System::new("move", noop),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::DuplicateName {
            name: "move".into(),
            positions: (0, 2),
        }]
    );
}

#[test]
fn every_problem_is_reported_at_once_in_order() {
    let errors = Schedule::build(vec![
        System::new("a", noop)
            .receives(&["late"])
            .reads(&["nobody"]),
        System::new("a", noop).sends(&["late", "lost"]),
    ])
    .unwrap_err();
    assert_eq!(
        errors,
        [
            ScheduleError::DuplicateName {
                name: "a".into(),
                positions: (0, 1),
            },
            ScheduleError::ReceivedBeforeSent {
                system: "a".into(),
                queue: "late".into(),
                first_sender: "a".into(),
            },
            ScheduleError::NeverReceived {
                queue: "lost".into(),
                senders: vec!["a".into()],
            },
            ScheduleError::NeverWritten {
                resource: "nobody".into(),
                readers: vec!["a".into()],
            },
        ]
    );
    let message = errors[1].to_string();
    assert!(
        message.contains("\"a\"") && message.contains("\"late\""),
        "{message}"
    );
}

#[test]
fn the_plan_lists_each_system_and_its_declarations() {
    let schedule = Schedule::build(vec![
        System::new("input", noop).writes(&["player"]),
        System::new("move", noop)
            .reads(&["player", "world"])
            .writes(&["world"])
            .sends(&["hits"]),
        System::new("score", noop)
            .receives(&["hits"])
            .writes(&["score"]),
        System::new("tick", noop),
    ])
    .unwrap();
    assert_eq!(
        schedule.plan(),
        "1. input: writes player\n\
         2. move: reads player, world; writes world; sends hits\n\
         3. score: writes score; receives hits\n\
         4. tick\n"
    );
}
