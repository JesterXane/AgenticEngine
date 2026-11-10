//! The read operations through the service (`DECISIONS.md`, "ECS Phase 4 plan" step 2 and "ECS agent
//! service, Phase 4 steps 1 and 2"): pages clamped to the limits, cursors followed, errors named.

use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use engine_ecs_agent::{AgentConfig, AgentError, Limits, Service, register_reads};
use engine_platform::timing::Clock;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
    y: f32,
}

/// A clock that never moves, so every request is served in one frame.
struct Still;
impl Clock for Still {
    fn now_ns(&self) -> u64 {
        0
    }
}

fn world(count: usize) -> World {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    for i in 0..count {
        world.spawn((Pos {
            x: i as f32,
            y: 0.0,
        },));
    }
    world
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

fn service(limits: Limits) -> Service {
    let mut service = Service::new(AgentConfig {
        limits,
        ..AgentConfig::default()
    });
    register_reads(&mut service);
    service
}

#[test]
fn every_read_op_is_registered() {
    let service = service(Limits::default());
    assert_eq!(
        service.ops(),
        [
            "entity.get",
            "profile.capture",
            "schema.get",
            "schema.list",
            "systems.graph",
            "world.query"
        ]
    );
}

#[test]
fn a_query_pages_by_the_limits_and_follows_its_cursor() {
    let mut world = world(250);
    let mut service = service(Limits {
        page_max: 120,
        ..Limits::default()
    });
    let first = ask(
        &mut service,
        &mut world,
        "world.query",
        r#"{"query": "Pos"}"#,
    )
    .unwrap();
    assert!(
        first.starts_with(r#"{"total":250,"next":"100","#),
        "{}",
        &first[..60]
    );
    // A page larger than the most is clamped to it.
    let big = ask(
        &mut service,
        &mut world,
        "world.query",
        r#"{"query": "Pos", "page": 5000}"#,
    )
    .unwrap();
    assert!(
        big.starts_with(r#"{"total":250,"next":"120","#),
        "{}",
        &big[..60]
    );
    let last = ask(
        &mut service,
        &mut world,
        "world.query",
        r#"{"query": "Pos", "cursor": "200", "fields": ["Pos.x"]}"#,
    )
    .unwrap();
    assert!(
        last.starts_with(
            r#"{"total":250,"next":null,"rows":[{"entity":"200v0","components":{"Pos":{"x":200}}}"#
        ),
        "{}",
        &last[..120]
    );
}

#[test]
fn reads_name_what_they_couldnt_find() {
    let mut world = world(1);
    let mut service = service(Limits::default());
    let list = ask(&mut service, &mut world, "schema.list", "").unwrap();
    assert!(list.contains(r#"{"name":"Pos","reflected":true"#), "{list}");
    assert!(ask(&mut service, &mut world, "schema.get", r#"{"name": "Pos"}"#).is_ok());
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            "schema.get",
            r#"{"name": "Nope"}"#
        ),
        Err(AgentError::Failed { .. })
    ));
    assert!(matches!(
        ask(&mut service, &mut world, "schema.get", "{}"),
        Err(AgentError::BadParams { .. })
    ));
    let entity = ask(
        &mut service,
        &mut world,
        "entity.get",
        r#"{"entity": "0v0"}"#,
    )
    .unwrap();
    assert!(entity.contains(r#""Pos":{"x":0,"y":0}"#), "{entity}");
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            "entity.get",
            r#"{"entity": "9v0"}"#
        ),
        Err(AgentError::Failed { .. })
    ));
    assert!(matches!(
        ask(
            &mut service,
            &mut world,
            "world.query",
            r#"{"query": "Pos", "fields": ["Pos.z"]}"#
        ),
        Err(AgentError::Failed { .. })
    ));
}

#[test]
fn systems_and_the_profile_need_the_hosts_phases() {
    use engine_ecs::schedule::{Phase, Phases, ResMut};

    #[derive(Default)]
    struct Count(u32);
    fn count(mut c: ResMut<Count>) {
        c.0 += 1;
    }

    let mut world = world(2);
    world.insert_resource(Count::default());
    let mut phases = Phases::new();
    phases.add(Phase::Physics, count);
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    let mut service = service(Limits::default());
    // Without the phases, the ops say why.
    assert!(matches!(
        ask(&mut service, &mut world, "systems.graph", ""),
        Err(AgentError::Failed { .. })
    ));
    let graph = service.handle().send("systems.graph", "");
    let profile = service.handle().send("profile.capture", "");
    service.serve_phases(&mut world, &phases, &Still);
    let graph = graph.try_take().unwrap().unwrap();
    assert!(
        graph.contains(r#""phase":"physics","built":true,"steps":[{"system":""#),
        "{graph}"
    );
    assert!(graph.contains(r#""writes":["Count"]"#), "{graph}");
    let profile = profile.try_take().unwrap().unwrap();
    assert!(profile.contains(r#""occupancy":{"chunks":1,"#), "{profile}");
}
