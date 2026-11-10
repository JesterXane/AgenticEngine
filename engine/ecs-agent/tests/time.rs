//! `time.pause` and `time.step` (`DECISIONS.md`, "ECS Phase 4 plan" step 8): the service holds the pause
//! and the owed steps, and the host takes them.

use engine_ecs::world::World;
use engine_ecs_agent::{AgentConfig, AgentError, Service, TimeControl, register_time};
use engine_platform::timing::Clock;

struct Still;
impl Clock for Still {
    fn now_ns(&self) -> u64 {
        0
    }
}

fn ask(
    service: &mut Service,
    world: &mut World,
    op: &str,
    params: &str,
) -> Result<String, AgentError> {
    let ticket = service.handle().send(op, params);
    service.serve(world, &Still);
    ticket.try_take().expect("served this frame")
}

#[test]
fn a_pause_holds_play_and_steps_are_handed_out_one_by_one() {
    let mut world = World::new();
    let mut service = Service::new(AgentConfig::default());
    register_time(&mut service);
    assert!(!service.is_paused());
    assert!(matches!(
        ask(&mut service, &mut world, "time.step", ""),
        Err(AgentError::Failed { .. })
    ));
    assert_eq!(
        ask(&mut service, &mut world, "time.pause", "").unwrap(),
        r#"{"paused":true,"steps_owed":0}"#
    );
    assert!(service.is_paused());
    assert!(!service.take_step());
    assert_eq!(
        ask(&mut service, &mut world, "time.step", r#"{"count": 2}"#).unwrap(),
        r#"{"paused":true,"steps_owed":2}"#
    );
    assert!(service.take_step());
    assert!(service.take_step());
    assert!(!service.take_step());
    ask(&mut service, &mut world, "time.step", "").unwrap();
    assert_eq!(
        ask(
            &mut service,
            &mut world,
            "time.pause",
            r#"{"paused": false}"#
        )
        .unwrap(),
        r#"{"paused":false,"steps_owed":0}"#
    );
    assert_eq!(service.time(), TimeControl::default());
    assert!(matches!(
        ask(&mut service, &mut world, "time.step", r#"{"count": 0}"#),
        Err(AgentError::BadParams { .. })
    ));
}
