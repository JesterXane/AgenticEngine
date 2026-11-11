//! The agent service: requests wait in an inbox and are served once a frame, after its steps, until
//! the frame's budget is used, first come first served; oversized requests and responses are refused
//! (`DECISIONS.md`, "ECS Phase 4 plan" step 1 and "ECS agent service, Phase 4 steps 1 and 2").

use engine_ecs::json::Json;
use engine_ecs::world::World;
use engine_ecs_agent::{AgentConfig, AgentError, Limits, Op, Service};
use engine_platform::timing::Clock;
use std::cell::Cell;
use std::rc::Rc;

/// A clock that moves only when an op says so, so budgets are tested exactly.
#[derive(Clone, Default)]
struct FakeClock(Rc<Cell<u64>>);

impl Clock for FakeClock {
    fn now_ns(&self) -> u64 {
        self.0.get()
    }
}

/// An op that echoes its params and takes `ns` params' nanoseconds of the fake clock.
fn slow(clock: FakeClock) -> Op {
    Op::new(move |_, params: &Json| {
        let ns = params.get("ns").and_then(Json::as_u64).unwrap_or(0);
        clock.0.set(clock.0.get() + ns);
        Ok(params.to_text())
    })
}

fn service(clock: &FakeClock) -> Service {
    let mut service = Service::new(AgentConfig::default());
    service.register("test.slow", slow(clock.clone()));
    service
}

#[test]
fn the_defaults_are_the_owners() {
    let config = AgentConfig::default();
    assert_eq!(config.budget_ns, 2_000_000);
    assert_eq!(
        config.limits,
        Limits {
            request_bytes: 1 << 20,
            response_bytes: 4 << 20,
            page_default: 100,
            page_max: 1_000,
        }
    );
}

#[test]
fn requests_wait_for_the_frame_and_are_answered_in_order() {
    let clock = FakeClock::default();
    let mut service = service(&clock);
    let handle = service.handle();
    let first = handle.send("test.slow", r#"{"n": 1}"#);
    let second = handle.send("test.slow", r#"{"n": 2}"#);
    assert_eq!(
        first.try_take(),
        None,
        "nothing is served until the frame's sync point"
    );
    let mut world = World::new();
    let report = service.serve(&mut world, &clock);
    assert_eq!((report.served, report.waiting), (2, 0));
    assert_eq!(first.try_take(), Some(Ok(r#"{"n":1}"#.to_owned())));
    assert_eq!(second.try_take(), Some(Ok(r#"{"n":2}"#.to_owned())));
}

#[test]
fn a_frame_serves_until_its_budget_is_used_and_the_rest_wait() {
    let clock = FakeClock::default();
    let mut service = service(&clock);
    let handle = service.handle();
    // Each takes 0.8 ms of a 2 ms budget: three start, since each starts with budget left.
    let tickets: Vec<_> = (0..5)
        .map(|i| handle.send("test.slow", &format!(r#"{{"ns": 800000, "i": {i}}}"#)))
        .collect();
    let mut world = World::new();
    let report = service.serve(&mut world, &clock);
    assert_eq!(
        (report.served, report.waiting, report.used_ns),
        (3, 2, 2_400_000)
    );
    assert!(tickets[2].try_take().is_some());
    assert!(tickets[3].try_take().is_none());
    let report = service.serve(&mut world, &clock);
    assert_eq!((report.served, report.waiting), (2, 0));
    assert!(tickets[4].try_take().is_some());
    // The log keeps each frame's report, for the budget logs.
    assert_eq!(
        service
            .frames()
            .iter()
            .map(|r| r.served)
            .collect::<Vec<_>>(),
        [3, 2]
    );
}

#[test]
fn one_request_is_served_each_frame_however_long_it_takes() {
    let clock = FakeClock::default();
    let mut service = service(&clock);
    let handle = service.handle();
    let long = handle.send("test.slow", r#"{"ns": 9000000}"#);
    let next = handle.send("test.slow", r#"{"ns": 1}"#);
    let mut world = World::new();
    let report = service.serve(&mut world, &clock);
    assert_eq!((report.served, report.waiting), (1, 1));
    assert!(long.try_take().is_some());
    assert!(next.try_take().is_none());
    assert_eq!(report.over_budget_ns, 7_000_000);
}

#[test]
fn oversized_requests_and_responses_are_refused() {
    let clock = FakeClock::default();
    let mut service = Service::new(AgentConfig {
        limits: Limits {
            request_bytes: 64,
            response_bytes: 32,
            ..Limits::default()
        },
        ..AgentConfig::default()
    });
    service.register("test.slow", slow(clock.clone()));
    let handle = service.handle();
    let big = handle.send("test.slow", &format!(r#"{{"pad": "{}"}}"#, "x".repeat(100)));
    let echo = handle.send("test.slow", &format!(r#"{{"pad": "{}"}}"#, "x".repeat(40)));
    let mut world = World::new();
    service.serve(&mut world, &clock);
    assert!(matches!(
        big.try_take(),
        Some(Err(AgentError::RequestTooLarge { limit: 64, .. }))
    ));
    assert!(matches!(
        echo.try_take(),
        Some(Err(AgentError::ResponseTooLarge { limit: 32, .. }))
    ));
}

#[test]
fn unknown_ops_and_bad_json_are_errors_not_panics() {
    let clock = FakeClock::default();
    let mut service = service(&clock);
    let handle = service.handle();
    let unknown = handle.send("world.explode", "{}");
    let bad = handle.send("test.slow", "{nope");
    let mut world = World::new();
    service.serve(&mut world, &clock);
    match unknown.try_take() {
        Some(Err(AgentError::UnknownOp { op, known })) => {
            assert_eq!(op, "world.explode");
            assert!(known.contains(&"test.slow".to_owned()));
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        bad.try_take(),
        Some(Err(AgentError::BadParams { .. }))
    ));
}

#[test]
fn a_handle_sends_from_another_thread() {
    let clock = FakeClock::default();
    let mut service = service(&clock);
    let handle = service.handle();
    let ticket = std::thread::spawn(move || handle.send("test.slow", r#"{"from": "thread"}"#))
        .join()
        .unwrap();
    let mut world = World::new();
    service.serve(&mut world, &clock);
    assert_eq!(ticket.wait(), Ok(r#"{"from":"thread"}"#.to_owned()));
}

/// A job of `pieces` pieces, each taking `ns` of the fake clock; done, it answers "done".
struct Pieces {
    clock: FakeClock,
    left: u32,
    ns: u64,
}

impl engine_ecs_agent::Job for Pieces {
    fn advance(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<String, AgentError>> {
        loop {
            self.clock.0.set(self.clock.0.get() + self.ns);
            self.left -= 1;
            if self.left == 0 {
                return Some(Ok("done".to_owned()));
            }
            if !keep_going() {
                return None;
            }
        }
    }
}

/// `test.slow`, and `test.job`: a later op whose job takes `pieces` pieces of 0.9 ms each.
fn service_with_jobs(clock: &FakeClock) -> Service {
    let mut service = service(clock);
    let job_clock = clock.clone();
    service.register(
        "test.job",
        Op::later(move |_, params: &Json| {
            let pieces = params.get("pieces").and_then(Json::as_u64).unwrap_or(1);
            Ok(Box::new(Pieces {
                clock: job_clock.clone(),
                left: u32::try_from(pieces).unwrap(),
                ns: 900_000,
            }) as Box<dyn engine_ecs_agent::Job>)
        }),
    );
    service
}

#[test]
fn a_later_op_answers_when_its_job_is_done_and_others_are_served_meanwhile() {
    let clock = FakeClock::default();
    let mut service = service_with_jobs(&clock);
    let handle = service.handle();
    let job = handle.send("test.job", r#"{"pieces": 5}"#);
    let mut world = World::new();
    service.serve(&mut world, &clock);
    assert_eq!(
        job.try_take(),
        None,
        "five pieces of 0.9 ms don't fit a 2 ms frame"
    );
    // A request sent while the job runs is answered in the next frame, not after the job.
    let read = handle.send("test.slow", r#"{"n": 7}"#);
    service.serve(&mut world, &clock);
    assert_eq!(read.try_take(), Some(Ok(r#"{"n":7}"#.to_owned())));
    let mut frames = 2;
    let answer = loop {
        if let Some(answer) = job.try_take() {
            break answer;
        }
        service.serve(&mut world, &clock);
        frames += 1;
        assert!(frames < 10, "the job never finished");
    };
    assert_eq!(answer, Ok("done".to_owned()));
    // No frame ran past its budget by more than the one piece that crossed it.
    for frame in service.frames() {
        assert!(frame.used_ns <= 2_000_000 + 900_000, "{frame:?}");
    }
}

#[test]
fn a_job_moves_a_piece_a_frame_even_when_requests_use_the_budget() {
    let clock = FakeClock::default();
    let mut service = service_with_jobs(&clock);
    let handle = service.handle();
    let job = handle.send("test.job", r#"{"pieces": 3}"#);
    let mut world = World::new();
    for _ in 0..3 {
        // A request that uses the whole budget, every frame.
        handle.send("test.slow", r#"{"ns": 2500000}"#);
        service.serve(&mut world, &clock);
    }
    assert_eq!(job.try_take(), Some(Ok("done".to_owned())));
}
