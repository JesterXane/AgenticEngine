//! The agent's snapshots (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and
//! 6"): take, diff any two, a cap, and clearing.

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, AgentError, Service, register_snapshots};
use engine_platform::timing::Clock;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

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
fn two_snapshots_diff_and_the_cap_holds_until_cleared() {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    let e = world.spawn((Pos { x: 1.0 },));
    let mut service = Service::new(AgentConfig {
        max_snapshots: 2,
        ..AgentConfig::default()
    });
    register_snapshots(&mut service);
    assert_eq!(
        ask(&mut service, &mut world, "snapshot.take", "").unwrap(),
        r#"{"snapshot":0,"step":0}"#
    );
    world.get_mut::<Pos>(e).unwrap().x = 4.0;
    assert_eq!(
        ask(&mut service, &mut world, "snapshot.take", "").unwrap(),
        r#"{"snapshot":1,"step":0}"#
    );
    let diff = ask(
        &mut service,
        &mut world,
        "snapshot.diff",
        r#"{"from": 0, "to": 1}"#,
    )
    .unwrap();
    assert!(
        diff.contains(r#""fields":[{"path":"x","from":1,"to":4}]"#),
        "{diff}"
    );
    assert!(matches!(
        ask(&mut service, &mut world, "snapshot.take", ""),
        Err(AgentError::Failed { .. })
    ));
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            "snapshot.diff",
            r#"{"from": 0, "to": 7}"#
        ),
        Err(AgentError::Failed { .. })
    ));
    assert_eq!(
        ask(&mut service, &mut world, "snapshot.clear", "").unwrap(),
        r#"{"dropped":2}"#
    );
    assert_eq!(
        ask(&mut service, &mut world, "snapshot.take", "").unwrap(),
        r#"{"snapshot":0,"step":0}"#
    );
}
