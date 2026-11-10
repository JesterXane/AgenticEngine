//! `world.watch` (`DECISIONS.md`, "ECS world.watch, Phase 4 step 3"): polls report changed, entered and
//! left since the last poll; idle watches are dropped; only so many are open at once.

use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, AgentError, Service, register_watch};
use engine_platform::timing::Clock;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Hot;

/// A clock the test moves by hand.
#[derive(Clone, Default)]
struct Hand(Rc<Cell<u64>>);
impl Clock for Hand {
    fn now_ns(&self) -> u64 {
        self.0.get()
    }
}

fn ask(
    service: &mut Service,
    world: &mut World,
    clock: &Hand,
    op: &str,
    params: &str,
) -> Result<String, AgentError> {
    let ticket = service.handle().send(op, params);
    service.serve(world, clock);
    ticket.try_take().expect("served this frame")
}

fn setup() -> (Service, World, Hand, Vec<Entity>) {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.register::<Hot>().unwrap();
    let people: Vec<Entity> = (0..3)
        .map(|i| world.spawn((Pos { x: i as f32 }, Hot)))
        .collect();
    let mut service = Service::new(AgentConfig::default());
    register_watch(&mut service);
    (service, world, Hand::default(), people)
}

#[test]
fn a_poll_reports_what_changed_entered_and_left_since_the_last() {
    let (mut service, mut world, clock, people) = setup();
    let opened = ask(
        &mut service,
        &mut world,
        &clock,
        "world.watch",
        r#"{"query": "Pos, Hot", "fields": ["Pos.x"]}"#,
    )
    .unwrap();
    assert!(
        opened.starts_with(
            r#"{"watch":0,"total":3,"rows":[{"entity":"0v0","components":{"Pos":{"x":0}}}"#
        ),
        "{opened}"
    );
    let poll = r#"{"watch": 0}"#;
    // Nothing happened yet.
    assert_eq!(
        ask(&mut service, &mut world, &clock, "world.watch.poll", poll).unwrap(),
        r#"{"watch":0,"changed":[],"entered":[],"left":[]}"#
    );
    world.get_mut::<Pos>(people[1]).unwrap().x = 10.0;
    world.remove::<Hot>(people[2]);
    let newcomer = world.spawn((Pos { x: 5.0 }, Hot));
    let report = ask(&mut service, &mut world, &clock, "world.watch.poll", poll).unwrap();
    assert_eq!(
        report,
        format!(
            r#"{{"watch":0,"changed":[{{"entity":"{}","components":{{"Pos":{{"x":10}}}}}}],"entered":[{{"entity":"{newcomer}","components":{{"Pos":{{"x":5}}}}}}],"left":["{}"]}}"#,
            people[1], people[2]
        )
    );
    // Each poll starts from the last.
    assert_eq!(
        ask(&mut service, &mut world, &clock, "world.watch.poll", poll).unwrap(),
        r#"{"watch":0,"changed":[],"entered":[],"left":[]}"#
    );
    world.despawn(people[0]);
    let report = ask(&mut service, &mut world, &clock, "world.watch.poll", poll).unwrap();
    assert!(
        report.ends_with(&format!(r#""left":["{}"]}}"#, people[0])),
        "{report}"
    );
}

#[test]
fn an_idle_watch_is_dropped_and_a_stopped_one_is_gone() {
    let (mut service, mut world, clock, _) = setup();
    for _ in 0..2 {
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch",
            r#"{"query": "Pos"}"#,
        )
        .unwrap();
    }
    // Watch 1 is polled at 30 s; watch 0 isn't, so at 61 s it's gone.
    clock.0.set(30_000_000_000);
    ask(
        &mut service,
        &mut world,
        &clock,
        "world.watch.poll",
        r#"{"watch": 1}"#,
    )
    .unwrap();
    clock.0.set(61_000_000_000);
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch.poll",
            r#"{"watch": 0}"#
        ),
        Err(AgentError::Failed { .. })
    ));
    assert!(
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch.poll",
            r#"{"watch": 1}"#
        )
        .is_ok()
    );
    assert_eq!(
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch.stop",
            r#"{"watch": 1}"#
        )
        .unwrap(),
        r#"{"stopped":1}"#
    );
    assert!(
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch.poll",
            r#"{"watch": 1}"#
        )
        .is_err()
    );
}

#[test]
fn only_so_many_watches_are_open_at_once() {
    let (mut service, mut world, clock, _) = setup();
    for _ in 0..16 {
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch",
            r#"{"query": "Pos"}"#,
        )
        .unwrap();
    }
    match ask(
        &mut service,
        &mut world,
        &clock,
        "world.watch",
        r#"{"query": "Pos"}"#,
    ) {
        Err(AgentError::Failed { message }) => {
            assert!(message.starts_with("16 watches are open"), "{message}");
            assert!(message.contains("0, 1, 2"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            &clock,
            "world.watch",
            r#"{"query": "Pos, ("}"#
        ),
        Err(AgentError::Failed { .. })
    ));
}
