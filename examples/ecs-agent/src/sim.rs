//! Agent at the wheel (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10 and 11"):
//! Phase 3's market runs live while an agent, through the agent service, finds entities by query,
//! previews an edit, commits it once the person approves, undoes it, watches the walkers' purses, and
//! pauses and steps play. Each request goes in as a session's would, and is served after the frame's
//! steps; the frame's serving is logged.
//!
//! For the stills a scripted agent sends the requests and a scripted person answers the approvals, on
//! a fixed timeline of ticks, so every run is the same. In the window a real agent can connect over MCP
//! as well (`host.rs`).

use ecs_rewind::Market;
use engine_ecs::json::{Json, parse};
use engine_ecs_agent::{
    AgentConfig, Approval, Scope, ServeReport, Service, SessionId, Ticket, register_reads,
    register_snapshots, register_time, register_tx, register_watch,
};
use engine_platform::timing::Clock;

/// The fixed step's rate, the market's.
pub const STEP_HZ: u32 = ecs_rewind::sim::STEP_HZ;

/// The edit the agent previews, commits and undoes: three villagers stride five times as fast, and 50
/// guards come from their template, each then given its own id and a place on a ring around the
/// middle. Stride's reflected value is only its speed, which no system writes, so the undo finds
/// nothing changed since and goes through.
pub fn edits() -> String {
    let mut list: Vec<String> = (0..3)
        .map(|i| {
            format!(
                r#"{{"op": "set_field", "entity": "{i}v0", "path": "Stride.speed", "value": 6}}"#
            )
        })
        .collect();
    list.push(r#"{"op": "spawn_template", "template": "Guard", "count": 50}"#.to_owned());
    for g in 0..50u32 {
        let turn = f64::from(g) / 50.0 * std::f64::consts::TAU;
        let (x, y) = (
            (engine_core::math::cos(turn) * 300.0).round(),
            (engine_core::math::sin(turn) * 220.0).round(),
        );
        list.push(format!(
            r#"{{"op": "set", "entity": "${g}", "component": "WalkerId", "value": {}}}"#,
            NEW_GUARD_ID + g
        ));
        list.push(format!(
            r#"{{"op": "set", "entity": "${g}", "component": "Pos", "value": {{"x": {x}, "y": {y}}}}}"#
        ));
    }
    format!("[{}]", list.join(", "))
}

/// The first id the new guards take, past every walker the market made.
pub const NEW_GUARD_ID: u32 = 5_000;

/// What happens at each tick: a request the scripted agent sends, or the scripted person's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Ask(&'static str, &'static str),
    Approve,
}

/// The timeline: (tick, what happens).
pub const SCRIPT: [(u64, Cue); 15] = [
    (30, Cue::Ask("schema.list", "{}")),
    (
        45,
        Cue::Ask(
            "world.query",
            r#"{"query": "Role, Purse", "fields": ["Role", "Purse.coins"], "page": 4}"#,
        ),
    ),
    (60, Cue::Ask("systems.graph", "{}")),
    (
        75,
        Cue::Ask(
            "world.watch",
            r#"{"query": "Purse", "fields": ["Purse.coins"]}"#,
        ),
    ),
    (150, Cue::Ask("tx.preview", "EDITS")),
    (200, Cue::Ask("tx.commit", "EDITS")),
    (260, Cue::Approve),
    (320, Cue::Ask("world.watch.poll", r#"{"watch": 0}"#)),
    (400, Cue::Ask("tx.undo", "{}")),
    (430, Cue::Approve),
    (440, Cue::Ask("tx.journal", "{}")),
    (500, Cue::Ask("time.pause", "{}")),
    (510, Cue::Approve),
    (540, Cue::Ask("time.step", r#"{"count": 3}"#)),
    (600, Cue::Ask("time.pause", r#"{"paused": false}"#)),
];

/// The six stills: a name, and the tick each is taken at.
pub const STAGES: [(&str, u64); 6] = [
    ("1-inspect", 100),
    ("2-preview", 180),
    ("3-approval", 240),
    ("4-committed", 300),
    ("5-undone", 460),
    ("6-paused-stepped", 580),
];
/// Where the timeline ends; after it the market plays on, and a real agent may drive.
pub const END_TICK: u64 = 660;

/// One line of the request log: when it was sent and answered, as the caption counts ticks (frames
/// done), the operation and a short result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    pub sent: u64,
    pub tick: u64,
    pub op: String,
    /// The answer's start, or the error's message, on one line.
    pub answer: String,
    pub ok: bool,
}

/// The market with an agent at the wheel.
pub struct AgentScene {
    market: Market,
    service: Service,
    session: SessionId,
    tick: u64,
    /// Requests sent and not yet answered, with the tick each went in and its op.
    waiting: Vec<(u64, String, Ticket)>,
    log: Vec<Logged>,
    /// The last full answers, by op, for the panel to show in full.
    last: Vec<(String, String)>,
    clock: engine_host::HostClock,
}

impl std::fmt::Debug for AgentScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentScene")
            .field("tick", &self.tick)
            .finish()
    }
}

impl Default for AgentScene {
    fn default() -> AgentScene {
        AgentScene::new()
    }
}

/// An answer on one line, at most this many characters.
const SHORT: usize = 96;

fn short(text: &str) -> String {
    let flat: String = text.chars().filter(|c| *c != '\n').collect();
    if flat.chars().count() <= SHORT {
        flat
    } else {
        format!("{}...", flat.chars().take(SHORT - 3).collect::<String>())
    }
}

impl AgentScene {
    pub fn new() -> AgentScene {
        let mut market = Market::new();
        market.take_control();
        // The keys drive the market from here, so its timeline won't reach the goods: spawn them now.
        market.spawn_goods();
        market.refresh_view();
        let mut service = Service::new(AgentConfig::default());
        register_reads(&mut service);
        register_watch(&mut service);
        register_snapshots(&mut service);
        register_tx(&mut service);
        register_time(&mut service);
        let session = service
            .handle()
            .open_session(&service.token(), "scripted agent")
            .expect("this run's token opens a session");
        AgentScene {
            market,
            service,
            session,
            tick: 0,
            waiting: Vec::new(),
            log: Vec::new(),
            last: Vec::new(),
            clock: engine_host::HostClock::new(),
        }
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn market(&self) -> &Market {
        &self.market
    }

    pub fn service(&self) -> &Service {
        &self.service
    }

    pub fn log(&self) -> &[Logged] {
        &self.log
    }

    /// The last full answer an op gave.
    pub fn last(&self, op: &str) -> Option<&str> {
        self.last
            .iter()
            .rev()
            .find(|(o, _)| o == op)
            .map(|(_, a)| a.as_str())
    }

    /// The approvals waiting for the person.
    pub fn approvals(&self) -> Vec<Approval> {
        self.service.approvals()
    }

    /// The last frames' serving, for the budget strip.
    pub fn frames(&self) -> Vec<ServeReport> {
        self.service.frames().iter().copied().collect()
    }

    /// Sends a request as the scripted agent's session.
    pub fn ask(&mut self, op: &str, params: &str) {
        let params = if params == "EDITS" {
            format!("{{\"edits\": {}}}", edits())
        } else {
            params.to_owned()
        };
        let ticket = self.service.handle().send_as(self.session, op, &params);
        // Sent during this frame, so by the caption's count, done by the next tick.
        self.waiting.push((self.tick + 1, op.to_owned(), ticket));
    }

    /// Answers the oldest waiting approval, as the person would with Y (or A to allow the session).
    pub fn answer(&mut self, approve: bool, allow_session: bool) -> bool {
        let Some(first) = self.service.approvals().into_iter().next() else {
            return false;
        };
        let handle = self.service.handle();
        if approve {
            handle.approve(first.id, allow_session)
        } else {
            handle.deny(first.id)
        }
    }

    /// One tick: the script's cue, a step of the market unless an agent paused it, the agent's
    /// requests served after the step, and the answers logged.
    pub fn advance(&mut self) {
        if self.tick < END_TICK {
            for (at, cue) in SCRIPT {
                if at == self.tick {
                    match cue {
                        Cue::Ask(op, params) => self.ask(op, params),
                        Cue::Approve => {
                            self.answer(true, false);
                        }
                    }
                }
            }
        }
        if !self.service.is_paused() || self.service.take_step() {
            self.market.advance();
        }
        let (world, phases) = self.market.world_and_phases();
        self.service.serve_phases(world, phases, &self.clock);
        self.market.refresh_view();
        // Answered during this frame: done by the next tick, as the caption counts.
        let tick = self.tick + 1;
        let mut still = Vec::new();
        for (sent, op, ticket) in self.waiting.drain(..) {
            match ticket.try_take() {
                Some(answer) => {
                    let (text, ok) = match answer {
                        Ok(text) => (text, true),
                        Err(error) => (error.to_string(), false),
                    };
                    self.log.push(Logged {
                        sent,
                        tick,
                        op: op.clone(),
                        answer: short(&text),
                        ok,
                    });
                    self.last.push((op, text));
                }
                None => still.push((sent, op, ticket)),
            }
        }
        self.waiting = still;
        self.tick += 1;
    }

    /// Requests sent and not yet answered: when each was sent, and its op.
    pub fn pending(&self) -> Vec<(u64, String)> {
        self.waiting
            .iter()
            .map(|(sent, op, _)| (*sent, op.clone()))
            .collect()
    }

    /// Whether a request is waiting for the person.
    pub fn is_asking(&self) -> bool {
        !self.service.approvals().is_empty()
    }

    /// The scene's hash: the market's, which reads walkers by id, with the journal's length and whether
    /// play is paused.
    pub fn hash(&self) -> u64 {
        use engine_core::state_hash::{StateHash, StateHasher};
        let mut hasher = StateHasher::new();
        self.market.hash().hash_state(&mut hasher);
        (self.log.len() as u64).hash_state(&mut hasher);
        u64::from(self.service.is_paused()).hash_state(&mut hasher);
        hasher.finish()
    }

    /// How many entries the last `tx.journal` answer listed, if it came.
    pub fn journal_len(&self) -> Option<usize> {
        let answer = parse(self.last("tx.journal")?).ok()?;
        Some(answer.get("journal")?.as_array()?.len())
    }

    /// The scope of the first waiting approval, for the prompt.
    pub fn asking_scope(&self) -> Option<Scope> {
        self.service.approvals().first().map(|a| a.scope)
    }

    /// The handle a host gives its MCP server.
    pub fn service_mut(&mut self) -> &mut Service {
        &mut self.service
    }

    /// Whether the agent's JSON answer for `op` has `key` set to `value`, for tests.
    pub fn answered(&self, op: &str, key: &str) -> Option<Json> {
        parse(self.last(op)?).ok()?.get(key).cloned()
    }

    /// The service clock's reading, for a host's frame timing.
    pub fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }
}
