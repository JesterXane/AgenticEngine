//! Track D+Q step 6b, the running game's agent tools (`DECISIONS.md`, 2026-11-30, "Track D+Q step 6,
//! the agent tools and the rough report"): standard operations a game fills in (its rooms, a
//! teleport, its powers, what to check) and the debug view's switch, served by engine-ecs-agent.

#![cfg(feature = "agent")]

use std::cell::Cell;
use std::rc::Rc;

use engine_ecs::world::World;
use engine_ecs_agent::{AgentConfig, Service};
use engine_glue::agent::{CheckInput, DebugView, GameTools, register_game_tools};
use engine_platform::timing::Clock;

#[derive(Clone, Default)]
struct FakeClock(Rc<Cell<u64>>);

impl Clock for FakeClock {
    fn now_ns(&self) -> u64 {
        self.0.get()
    }
}

/// Where the stand-in game's player is, and its one power.
#[derive(Clone, Debug, PartialEq)]
struct Player {
    at: (f64, f64),
    glide: bool,
}

const ROOM: &str = r#"[room]
name = "test/room"
chapter = "test"
size = [2000, 1200]

[[solid]]
box = [0, 1000, 2000, 200]

[[solid]]
box = [-40, -800, 40, 2000]

[[solid]]
box = [2000, -800, 40, 2000]

[[area]]
name = "left"
box = [0, 700, 900, 300]

[[area]]
name = "right"
box = [1000, 700, 900, 300]

[[way]]
from = "left"
to = "right"
needs = []
"#;

fn tools() -> GameTools {
    GameTools {
        rooms: Box::new(|_| {
            (
                vec!["test/room".into(), "test/other".into()],
                Some("test/room".into()),
            )
        }),
        teleport: Box::new(|world, at| {
            let p = world.resource_mut::<Player>().ok_or("no player")?;
            p.at = at;
            Ok(())
        }),
        powers: Box::new(|world| {
            let p = world.resource::<Player>().expect("a player");
            vec![("glide".into(), p.glide)]
        }),
        set_powers: Box::new(|world, changes| {
            let p = world.resource_mut::<Player>().ok_or("no player")?;
            for (name, on) in changes {
                match name.as_str() {
                    "glide" => p.glide = *on,
                    other => return Err(format!("no power named {other}")),
                }
            }
            Ok(())
        }),
        check: Box::new(|_| {
            let room = engine_rooms::Room::read(ROOM)?;
            let solids = engine_rooms::solids(&room, (0, 0));
            Ok(CheckInput {
                bounds: (0.0, -800.0, 2000.0, 2000.0),
                room,
                pieces: Box::new(solids),
                tuning: engine_platformer::read_tuning(include_str!(
                    "../../platformer/tests/data/movement.toml"
                ))?,
                body: (56.0, 120.0),
            })
        }),
    }
}

fn setup() -> (Service, World, FakeClock) {
    let mut service = Service::new(AgentConfig::default());
    register_game_tools(&mut service, tools());
    let mut world = World::new();
    world.insert_resource(Player {
        at: (0.0, 0.0),
        glide: false,
    });
    world.insert_resource(DebugView(false));
    (service, world, FakeClock::default())
}

#[test]
fn reads_answer_at_once() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let rooms = handle.send("rooms.list", "{}");
    let powers = handle.send("powers.get", "{}");
    let check = handle.send("reach.check", "{}");
    service.serve(&mut world, &clock);
    assert_eq!(
        rooms.try_take().unwrap().unwrap(),
        r#"{"rooms":["test/room","test/other"],"current":"test/room"}"#
    );
    assert_eq!(powers.try_take().unwrap().unwrap(), r#"{"glide":false}"#);
    let report = check.try_take().unwrap().unwrap();
    assert!(
        report.contains("test/room: 1 ways, 0 with problems") && report.contains("proved"),
        "{report}"
    );
}

#[test]
fn writes_change_the_game_once_approved() {
    let (mut service, mut world, clock) = setup();
    let handle = service.handle();
    let session = handle.open_session(&service.token(), "claude").unwrap();
    let teleport = handle.send_as(session, "player.teleport", r#"{"x": 300, "y": 900.5}"#);
    service.serve(&mut world, &clock);
    handle.approve(service.approvals()[0].id, true);
    service.serve(&mut world, &clock);
    assert_eq!(teleport.try_take().unwrap().unwrap(), r#"{"ok":true}"#);
    assert_eq!(world.resource::<Player>().unwrap().at, (300.0, 900.5));
    // Allowed for the session now.
    let glide = handle.send_as(session, "powers.set", r#"{"powers": {"glide": true}}"#);
    let debug = handle.send_as(session, "debug.view", r#"{"on": true}"#);
    service.serve(&mut world, &clock);
    assert!(glide.try_take().unwrap().is_ok());
    assert!(debug.try_take().unwrap().is_ok());
    assert!(world.resource::<Player>().unwrap().glide);
    assert_eq!(world.resource::<DebugView>(), Some(&DebugView(true)));
    // Bad arguments and the game's own refusals are errors, naming why.
    let bad = handle.send_as(session, "player.teleport", r#"{"x": "far"}"#);
    let unknown = handle.send_as(session, "powers.set", r#"{"powers": {"fly": true}}"#);
    service.serve(&mut world, &clock);
    assert!(format!("{:?}", bad.try_take().unwrap().unwrap_err()).contains("`x`"));
    assert!(format!("{:?}", unknown.try_take().unwrap().unwrap_err()).contains("fly"));
}
