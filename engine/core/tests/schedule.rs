//! The scheduler: systems in a fixed order, with declared reads, writes, sends and receives
//! checked when the schedule is built, and registered event queues cleared after each step.

use engine_core::events::{Events, Outbox};
use engine_core::schedule::{Schedule, ScheduleBuilder, ScheduleError, System};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Default)]
struct State {
    trace: Vec<&'static str>,
    x: i64,
    hits: Events<u32>,
    q: Events<u32>,
    late: Events<u32>,
    lost: Events<u32>,
    sounds: Outbox<u32>,
    seen: Vec<u32>,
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

fn hit(s: &mut State, input: &i64) {
    s.hits.send(*input as u32);
    s.sounds.send(*input as u32);
}

fn score(s: &mut State, _: &i64) {
    let seen: Vec<u32> = s.hits.iter().copied().collect();
    s.seen.extend(seen);
}

/// A builder with every queue the tests use registered.
fn registered() -> ScheduleBuilder<State, i64> {
    Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .queue("q", |s: &mut State| &mut s.q)
        .queue("late", |s: &mut State| &mut s.late)
        .queue("lost", |s: &mut State| &mut s.lost)
        .outbox("sounds")
}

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
fn queues_are_cleared_when_the_step_ends_but_outboxes_are_not() {
    let schedule = registered()
        .system(System::new("hit", hit).sends(&["hits", "sounds"]))
        .system(
            System::new("score", score)
                .receives(&["hits"])
                .writes(&["seen"]),
        )
        .systems(vec![
            System::new("q", noop).sends(&["q", "late", "lost"]),
            System::new("r", noop).receives(&["q", "late", "lost"]),
        ])
        .build()
        .unwrap();
    let mut state = State::default();
    schedule.run(&mut state, &5);
    assert_eq!(state.seen, [5], "a later system saw the event");
    assert!(state.hits.is_empty(), "cleared at the end of the step");
    schedule.run(&mut state, &6);
    assert_eq!(state.seen, [5, 6], "no event carried over");
    assert_eq!(
        state.sounds.drain(),
        [5, 6],
        "the outbox waits for the host"
    );
}

#[test]
fn receiving_after_a_sender_has_run_is_fine() {
    assert!(
        registered()
            .systems(vec![
                System::new("hit", noop).sends(&["hits"]),
                System::new("score", noop).receives(&["hits"]),
                System::new("all", noop)
                    .sends(&["q", "late", "lost"])
                    .receives(&[]),
                System::new("rest", noop).receives(&["q", "late", "lost"]),
            ])
            .build()
            .is_ok()
    );
}

#[test]
fn receiving_before_any_sender_has_run_is_rejected() {
    let errors = Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .systems(vec![
            System::new("score", noop).receives(&["hits"]),
            System::new("hit", noop).sends(&["hits"]),
        ])
        .build()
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
    let errors = Schedule::builder()
        .queue("q", |s: &mut State| &mut s.q)
        .system(System::new("echo", noop).sends(&["q"]).receives(&["q"]))
        .build()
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
    let errors = Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .system(System::new("score", noop).receives(&["hits"]))
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::NeverSent {
            system: "score".into(),
            queue: "hits".into(),
        }]
    );
}

#[test]
fn a_queue_nobody_receives_is_rejected_unless_it_is_an_outbox() {
    let errors = Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .outbox("sounds")
        .systems(vec![
            System::new("hit", noop).sends(&["hits", "sounds"]),
            System::new("boom", noop).sends(&["hits"]),
        ])
        .build()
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
fn unregistered_queue_names_are_rejected() {
    let errors = Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .systems(vec![
            System::new("hit", noop).sends(&["hits", "hitz"]),
            System::new("score", noop).receives(&["hits", "scores"]),
        ])
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [
            ScheduleError::UnregisteredQueue {
                system: "hit".into(),
                queue: "hitz".into(),
            },
            ScheduleError::UnregisteredQueue {
                system: "score".into(),
                queue: "scores".into(),
            },
        ]
    );
}

#[test]
fn systems_may_not_receive_from_an_outbox() {
    let errors = Schedule::builder()
        .outbox("sounds")
        .systems(vec![
            System::new("hit", noop).sends(&["sounds"]),
            System::new("mix", noop).receives(&["sounds"]),
        ])
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::ReceivesOutbox {
            system: "mix".into(),
            queue: "sounds".into(),
        }]
    );
}

#[test]
fn registering_a_queue_name_twice_is_rejected() {
    let errors = Schedule::<State, i64>::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .outbox("hits")
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::DuplicateQueue {
            queue: "hits".into()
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
fn given_resources_may_be_read_but_not_written() {
    let builder = || {
        Schedule::<State, i64>::builder()
            .given(&["settings"])
            .system(System::new("move", noop).reads(&["settings"]))
    };
    assert!(builder().build().is_ok());
    let errors = builder()
        .system(System::new("tweak", noop).writes(&["settings"]))
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [ScheduleError::WritesGiven {
            system: "tweak".into(),
            resource: "settings".into(),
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
    let errors = Schedule::builder()
        .queue("late", |s: &mut State| &mut s.late)
        .queue("lost", |s: &mut State| &mut s.lost)
        .outbox("late")
        .outbox("sounds")
        .given(&["settings"])
        .systems(vec![
            System::new("a", noop)
                .receives(&["late", "sounds"])
                .reads(&["nobody"])
                .writes(&["settings"]),
            System::new("a", noop).sends(&["late", "lost", "typo"]),
        ])
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [
            ScheduleError::DuplicateName {
                name: "a".into(),
                positions: (0, 1),
            },
            ScheduleError::DuplicateQueue {
                queue: "late".into()
            },
            ScheduleError::UnregisteredQueue {
                system: "a".into(),
                queue: "typo".into(),
            },
            ScheduleError::ReceivedBeforeSent {
                system: "a".into(),
                queue: "late".into(),
                first_sender: "a".into(),
            },
            ScheduleError::ReceivesOutbox {
                system: "a".into(),
                queue: "sounds".into(),
            },
            ScheduleError::NeverReceived {
                queue: "lost".into(),
                senders: vec!["a".into()],
            },
            ScheduleError::NeverWritten {
                resource: "nobody".into(),
                readers: vec!["a".into()],
            },
            ScheduleError::WritesGiven {
                system: "a".into(),
                resource: "settings".into(),
            },
        ]
    );
    for error in &errors {
        assert!(error.to_string().contains("\""), "{error}");
    }
}

#[test]
fn the_plan_lists_registrations_then_each_system() {
    let schedule = Schedule::builder()
        .queue("hits", |s: &mut State| &mut s.hits)
        .outbox("sounds")
        .given(&["settings"])
        .systems(vec![
            System::new("input", noop).writes(&["player"]),
            System::new("move", noop)
                .reads(&["player", "world", "settings"])
                .writes(&["world"])
                .sends(&["hits", "sounds"]),
            System::new("score", noop)
                .receives(&["hits"])
                .writes(&["score"]),
            System::new("tick", noop),
        ])
        .build()
        .unwrap();
    assert_eq!(
        schedule.plan(),
        "queues: hits\n\
         outboxes: sounds\n\
         given: settings\n\
         1. input: writes player\n\
         2. move: reads player, world, settings; writes world; sends hits, sounds\n\
         3. score: writes score; receives hits\n\
         4. tick\n"
    );
    let bare = Schedule::build(vec![System::new("tick", noop)]).unwrap();
    assert_eq!(bare.plan(), "1. tick\n");
}
