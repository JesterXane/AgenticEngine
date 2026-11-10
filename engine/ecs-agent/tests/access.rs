//! Sessions, scopes and approvals (`DECISIONS.md`, "ECS agent access, Phase 4 step 7"): the token opens
//! a session; reads are served at once; writes wait for an approval or a standing allow; control asks
//! once; unanswered approvals time out; closing a session refuses its waiting requests.

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, AgentError, Op, Scope, Service, register_reads, register_tx};
use engine_platform::timing::Clock;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

#[derive(Clone, Default)]
struct Hand(Rc<Cell<u64>>);
impl Clock for Hand {
    fn now_ns(&self) -> u64 {
        self.0.get()
    }
}

fn setup() -> (Service, World, Hand) {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.spawn((Pos { x: 1.0 },));
    let mut service = Service::new(AgentConfig::default());
    register_reads(&mut service);
    register_tx(&mut service);
    service.register(
        "time.pause",
        Op::new(|_, _| Ok("{\"paused\":true}".to_owned())).scope(Scope::Control),
    );
    (service, world, Hand::default())
}

const COMMIT: &str =
    r#"{"edits": [{"op": "set_field", "entity": "0v0", "path": "Pos.x", "value": 5}]}"#;

#[test]
fn only_this_runs_token_opens_a_session() {
    let (service, _, _) = setup();
    let token = service.token();
    assert_eq!(token.len(), 32);
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(Service::new(AgentConfig::default()).token(), token);
    let handle = service.handle();
    assert!(handle.open_session(&token, "claude").is_ok());
    assert!(matches!(
        handle.open_session("wrong", "claude"),
        Err(AgentError::Failed { .. })
    ));
    let path = service
        .write_token_file(Some("http://127.0.0.1:7447/mcp"))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!(r#"{{"url":"http://127.0.0.1:7447/mcp","token":"{token}"}}"#)
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn a_write_waits_for_approval_and_a_read_does_not() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let session = handle.open_session(&service.token(), "claude").unwrap();
    let read = handle.send_as(session, "schema.list", "");
    let write = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    assert!(read.try_take().unwrap().is_ok());
    assert!(write.try_take().is_none(), "the write waits");
    assert_eq!(
        world.get::<Pos>(world.parse_entity("0v0").unwrap()),
        Some(&Pos { x: 1.0 })
    );
    let approvals = service.approvals();
    assert_eq!(approvals.len(), 1);
    assert_eq!(approvals[0].scope, Scope::Write);
    assert_eq!(
        approvals[0].summary,
        "claude asks to tx.commit: 1 component changes, 0 spawned, 0 despawned"
    );
    assert!(
        approvals[0]
            .diff
            .as_deref()
            .unwrap()
            .contains(r#""from":1,"to":5"#)
    );
    // Still waiting across frames, until the person approves.
    service.serve(&mut world, &clock);
    assert!(write.try_take().is_none());
    assert!(handle.approve(approvals[0].id, false));
    service.serve(&mut world, &clock);
    assert!(write.try_take().unwrap().is_ok());
    assert_eq!(
        world.get::<Pos>(world.parse_entity("0v0").unwrap()),
        Some(&Pos { x: 5.0 })
    );
    // Approved once, not for the session: the next write asks again.
    let again = handle.send_as(session, "tx.undo", "");
    service.serve(&mut world, &clock);
    assert!(again.try_take().is_none());
    assert_eq!(service.approvals().len(), 1);
}

#[test]
fn a_standing_allow_lets_writes_through_until_revoked() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let session = handle.open_session(&service.token(), "claude").unwrap();
    let first = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    handle.approve(service.approvals()[0].id, true);
    service.serve(&mut world, &clock);
    assert!(first.try_take().unwrap().is_ok());
    let second = handle.send_as(session, "tx.undo", "");
    service.serve(&mut world, &clock);
    assert!(
        second.try_take().unwrap().is_ok(),
        "allowed for the session"
    );
    handle.revoke(session);
    let third = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    assert!(third.try_take().is_none(), "revoked, so it asks again");
}

#[test]
fn control_asks_once_then_holds() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let session = handle.open_session(&service.token(), "claude").unwrap();
    let first = handle.send_as(session, "time.pause", "");
    service.serve(&mut world, &clock);
    assert_eq!(service.approvals()[0].scope, Scope::Control);
    handle.approve(service.approvals()[0].id, false);
    service.serve(&mut world, &clock);
    assert!(first.try_take().unwrap().is_ok());
    let second = handle.send_as(session, "time.pause", "");
    service.serve(&mut world, &clock);
    assert!(second.try_take().unwrap().is_ok());
}

#[test]
fn denied_timed_out_and_closed_requests_are_refused() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let session = handle.open_session(&service.token(), "claude").unwrap();
    let denied = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    handle.deny(service.approvals()[0].id);
    match denied.try_take() {
        Some(Err(AgentError::Failed { message })) => {
            assert!(message.contains("denied"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    let late = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    clock.0.set(121_000_000_000);
    service.serve(&mut world, &clock);
    match late.try_take() {
        Some(Err(AgentError::Failed { message })) => {
            assert!(message.contains("120 s"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    let orphan = handle.send_as(session, "tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    handle.close_session(session);
    assert!(matches!(
        orphan.try_take(),
        Some(Err(AgentError::Failed { .. }))
    ));
    let after = handle.send_as(session, "schema.list", "");
    service.serve(&mut world, &clock);
    assert!(matches!(
        after.try_take(),
        Some(Err(AgentError::Failed { .. }))
    ));
    // The host's own requests never wait.
    let host = handle.send("tx.commit", COMMIT);
    service.serve(&mut world, &clock);
    assert!(host.try_take().unwrap().is_ok());
}
