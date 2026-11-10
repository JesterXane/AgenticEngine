//! Transactions through the service (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4
//! steps 5 and 6"): preview, commit, the journal and undo, newest first.

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, AgentError, Service, register_tx};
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
fn preview_commit_journal_and_undo_newest_first() {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    let e = world.spawn((Pos { x: 1.0 },));
    let mut service = Service::new(AgentConfig::default());
    register_tx(&mut service);
    let set = |x: u32| {
        format!(
            r#"{{"edits": [{{"op": "set_field", "entity": "{e}", "path": "Pos.x", "value": {x}}}], "who": "tester"}}"#
        )
    };

    let preview = ask(&mut service, &mut world, "tx.preview", &set(5)).unwrap();
    assert!(
        preview.contains(r#""fields":[{"path":"x","from":1,"to":5}]"#),
        "{preview}"
    );
    assert_eq!(world.get::<Pos>(e), Some(&Pos { x: 1.0 }));

    assert_eq!(
        ask(&mut service, &mut world, "tx.commit", &set(5)).unwrap(),
        r#"{"tx":0,"spawned":[],"despawned":[]}"#
    );
    assert_eq!(
        ask(&mut service, &mut world, "tx.commit", &set(6)).unwrap(),
        r#"{"tx":1,"spawned":[],"despawned":[]}"#
    );
    assert_eq!(world.get::<Pos>(e), Some(&Pos { x: 6.0 }));

    let journal = ask(&mut service, &mut world, "tx.journal", "").unwrap();
    assert!(
        journal.starts_with(r#"{"journal":[{"tx":1,"who":"tester","undone":false,"#),
        "{journal}"
    );
    let one = ask(&mut service, &mut world, "tx.journal", r#"{"tx": 0}"#).unwrap();
    assert!(one.contains(r#""diff":{"from":0,"to":1"#), "{one}");

    assert_eq!(
        ask(&mut service, &mut world, "tx.undo", "").unwrap(),
        r#"{"undone":1,"despawned":[],"reverted":1,"restored":[]}"#
    );
    assert_eq!(world.get::<Pos>(e), Some(&Pos { x: 5.0 }));
    assert_eq!(
        ask(&mut service, &mut world, "tx.undo", "").unwrap(),
        r#"{"undone":0,"despawned":[],"reverted":1,"restored":[]}"#
    );
    assert_eq!(world.get::<Pos>(e), Some(&Pos { x: 1.0 }));
    assert!(matches!(
        ask(&mut service, &mut world, "tx.undo", ""),
        Err(AgentError::Failed { .. })
    ));
}

#[test]
fn a_conflicting_undo_is_refused_and_stays_in_the_journal() {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    let e = world.spawn((Pos { x: 1.0 },));
    let mut service = Service::new(AgentConfig::default());
    register_tx(&mut service);
    let edits = format!(
        r#"{{"edits": [{{"op": "set_field", "entity": "{e}", "path": "Pos.x", "value": 2}}]}}"#
    );
    ask(&mut service, &mut world, "tx.commit", &edits).unwrap();
    world.get_mut::<Pos>(e).unwrap().x = 3.0;
    match ask(&mut service, &mut world, "tx.undo", "") {
        Err(AgentError::Failed { message }) => {
            assert!(message.contains("changed since"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    let journal = ask(&mut service, &mut world, "tx.journal", "").unwrap();
    assert!(journal.contains(r#""undone":false"#), "{journal}");
    assert!(matches!(
        ask(&mut service, &mut world, "tx.commit", r#"{"edits": 5}"#),
        Err(AgentError::BadParams { .. })
    ));
}
