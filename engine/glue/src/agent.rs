//! The running game's agent tools (track D+Q step 6b; `DECISIONS.md`, 2026-11-30, "Track D+Q step 6,
//! the agent tools and the rough report"), behind the `agent` feature: standard operations on
//! engine-ecs-agent's service, filled in by the game with what only it knows.
//!
//! | Operation | Scope | Arguments | Answer |
//! | --- | --- | --- | --- |
//! | `rooms.list` | read | none | `{"rooms": [...], "current": name or null}` |
//! | `player.teleport` | write | `{"x": n, "y": n}` | `{"ok": true}` |
//! | `powers.get` | read | none | `{"<power>": true or false, ...}` |
//! | `powers.set` | write | `{"powers": {"<power>": true or false, ...}}` | `{"ok": true}` |
//! | `debug.view` | write | `{"on": true or false}` | `{"ok": true}` |
//! | `reach.check` | read | none | `{"report": text}`, engine-reach's printed report |
//!
//! `debug.view` sets the [`DebugView`] resource, which the game reads each frame to show the debug
//! overlay. The rest call the game's [`GameTools`]; a refusal from them is the operation's error,
//! saying why. The names, the arguments and the answers are mine.

use engine_core::json::{Json, quote};
use engine_ecs::world::World;
use engine_ecs_agent::{AgentError, Op, Scope, Service};
use engine_platformer::Tuning;
use engine_reach::Pieces;
use engine_rooms::Room;

/// Whether the debug overlay is shown: `debug.view` sets it, the game reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugView(pub bool);

/// What `reach.check` checks: the current room, its pieces as the game's moves leave them, the
/// tuning, the body's size and the bounds the body may be in.
pub struct CheckInput {
    pub room: Room,
    pub pieces: Box<dyn Pieces>,
    pub tuning: Tuning,
    pub body: (f64, f64),
    pub bounds: (f64, f64, f64, f64),
}

/// Every room's name, and the current one's.
pub type Rooms = Box<dyn Fn(&World) -> (Vec<String>, Option<String>)>;
/// Moves the player's feet to a point.
pub type Teleport = Box<dyn FnMut(&mut World, (f64, f64)) -> Result<(), String>>;
/// Every power and whether it is held.
pub type Powers = Box<dyn Fn(&World) -> Vec<(String, bool)>>;
/// Gives or takes powers by name.
pub type SetPowers = Box<dyn FnMut(&mut World, &[(String, bool)]) -> Result<(), String>>;
/// What `reach.check` checks now.
pub type Check = Box<dyn Fn(&World) -> Result<CheckInput, String>>;

/// The game's side of the tools.
pub struct GameTools {
    /// Every room's name, and the current one's.
    pub rooms: Rooms,
    /// Moves the player's feet to a point.
    pub teleport: Teleport,
    /// Every power and whether it is held.
    pub powers: Powers,
    /// Gives or takes powers by name.
    pub set_powers: SetPowers,
    /// What `reach.check` checks now.
    pub check: Check,
}

fn bad(message: impl Into<String>) -> AgentError {
    AgentError::BadParams {
        message: message.into(),
    }
}

fn failed(message: impl Into<String>) -> AgentError {
    AgentError::Failed {
        message: message.into(),
    }
}

fn number(params: &Json, key: &str) -> Result<f64, AgentError> {
    match params.get(key) {
        Some(Json::Number(n)) => n
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| bad(format!("`{key}` must be a number"))),
        _ => Err(bad(format!("`{key}` must be a number"))),
    }
}

fn flags(params: &Json, key: &str) -> Result<Vec<(String, bool)>, AgentError> {
    let members = params.get(key).and_then(Json::as_object).ok_or_else(|| {
        bad(format!(
            "`{key}` must be an object of names to true or false"
        ))
    })?;
    members
        .iter()
        .map(|(k, v)| {
            v.as_bool()
                .map(|b| (k.clone(), b))
                .ok_or_else(|| bad(format!("`{key}.{k}` must be true or false")))
        })
        .collect()
}

const OK: &str = r#"{"ok":true}"#;

/// Registers the six operations on `service`, over the game's `tools`.
pub fn register_game_tools(service: &mut Service, tools: GameTools) {
    let GameTools {
        rooms,
        mut teleport,
        powers,
        mut set_powers,
        check,
    } = tools;
    service.register(
        "rooms.list",
        Op::new(move |context, _| {
            let (all, current) = rooms(context.world);
            let names: Vec<String> = all.iter().map(|r| quote(r)).collect();
            Ok(format!(
                r#"{{"rooms":[{}],"current":{}}}"#,
                names.join(","),
                current.map_or_else(|| "null".into(), |c| quote(&c))
            ))
        }),
    );
    service.register(
        "player.teleport",
        Op::new(move |context, params| {
            let at = (number(params, "x")?, number(params, "y")?);
            teleport(context.world, at).map_err(failed)?;
            Ok(OK.into())
        })
        .scope(Scope::Write),
    );
    service.register(
        "powers.get",
        Op::new(move |context, _| {
            let all: Vec<String> = powers(context.world)
                .iter()
                .map(|(name, on)| format!("{}:{on}", quote(name)))
                .collect();
            Ok(format!("{{{}}}", all.join(",")))
        }),
    );
    service.register(
        "powers.set",
        Op::new(move |context, params| {
            let changes = flags(params, "powers")?;
            set_powers(context.world, &changes).map_err(failed)?;
            Ok(OK.into())
        })
        .scope(Scope::Write),
    );
    service.register(
        "debug.view",
        Op::new(|context, params| {
            let on = params
                .get("on")
                .and_then(Json::as_bool)
                .ok_or_else(|| bad("`on` must be true or false"))?;
            context.world.insert_resource(DebugView(on));
            Ok(OK.into())
        })
        .scope(Scope::Write),
    );
    service.register(
        "reach.check",
        Op::new(move |context, _| {
            let input = check(context.world).map_err(failed)?;
            let c = engine_reach::check(
                &input.room,
                input.pieces.as_ref(),
                &input.tuning,
                input.body,
                input.bounds,
                engine_reach::ROOM_BUDGET,
            );
            Ok(format!(
                r#"{{"report":{}}}"#,
                quote(&engine_reach::report(&input.room, &c))
            ))
        }),
    );
}
