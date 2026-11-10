//! The live agent API (`docs/design/ecs.md`, "Agent API: live inspect and edit"; `DECISIONS.md`, "ECS
//! Phase 4 plan" and "ECS agent service, Phase 4 steps 1 and 2").
//!
//! A transport, on its own thread, sends requests through a [`Handle`]. They wait in the service's
//! inbox until the host calls [`Service::serve`] once a frame, after that frame's fixed steps and
//! before drawing. Requests are then served in the order they came, each with the world to itself,
//! until the frame's budget is used: each one starts only while budget is left, and at least one is
//! served every frame, so a long request can't starve the rest. Requests and responses over their
//! size limits are refused, never served or sent.

mod reads;
mod snapshots;
mod tx;
mod watch;

pub use reads::register_reads;
pub use snapshots::register_snapshots;
pub use tx::{JOURNAL_KEPT, register_tx};
pub use watch::register_watch;

use engine_ecs::json::{self, Json, JsonError};
use engine_ecs::world::World;
use engine_platform::timing::Clock;
use std::collections::{BTreeMap, VecDeque};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

/// How big requests and responses may be, and how queries page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// A request's params, as text, at most.
    pub request_bytes: usize,
    /// A response, as text, at most.
    pub response_bytes: usize,
    /// Rows in a page of `world.query` when the request doesn't say.
    pub page_default: usize,
    /// Rows in a page at most.
    pub page_max: usize,
}

impl Default for Limits {
    /// 1 MiB in, 4 MiB out, 100 rows a page and at most 1,000.
    fn default() -> Limits {
        Limits {
            request_bytes: 1 << 20,
            response_bytes: 4 << 20,
            page_default: 100,
            page_max: 1_000,
        }
    }
}

/// The service's budget and limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentConfig {
    /// How much of a frame requests may take, in nanoseconds.
    pub budget_ns: u64,
    pub limits: Limits,
    /// A watch not polled for this long is dropped, in nanoseconds.
    pub watch_idle_ns: u64,
    /// How many watches may be open at once.
    pub max_watches: usize,
    /// How many snapshots an agent may hold.
    pub max_snapshots: usize,
}

impl Default for AgentConfig {
    /// 2 ms a frame, [`Limits::default`], watches dropped after 60 s unpolled, 16 at once, and 64
    /// snapshots.
    fn default() -> AgentConfig {
        AgentConfig {
            budget_ns: 2_000_000,
            limits: Limits::default(),
            watch_idle_ns: 60_000_000_000,
            max_watches: 16,
            max_snapshots: 64,
        }
    }
}

/// Why a request wasn't answered with a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentError {
    /// Its params were over the limit.
    RequestTooLarge { limit: usize, size: usize },
    /// Its result was over the limit: ask for a smaller page or fewer fields.
    ResponseTooLarge { limit: usize, size: usize },
    /// No operation has this name; `known` lists those that do.
    UnknownOp { op: String, known: Vec<String> },
    /// The params weren't JSON, or didn't fit the operation.
    BadParams { message: String },
    /// The operation ran and refused, saying why.
    Failed { message: String },
    /// The service was dropped before answering.
    Gone,
}

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::RequestTooLarge { limit, size } => {
                write!(f, "the request is {size} bytes, over the {limit}-byte limit")
            }
            AgentError::ResponseTooLarge { limit, size } => write!(
                f,
                "the response would be {size} bytes, over the {limit}-byte limit; ask for a smaller page or fewer fields"
            ),
            AgentError::UnknownOp { op, known } => {
                write!(f, "no operation `{op}`; there are {}", known.join(", "))
            }
            AgentError::BadParams { message } => write!(f, "bad params: {message}"),
            AgentError::Failed { message } => write!(f, "{message}"),
            AgentError::Gone => write!(f, "the game stopped serving requests"),
        }
    }
}

impl std::error::Error for AgentError {}

impl From<JsonError> for AgentError {
    fn from(error: JsonError) -> AgentError {
        AgentError::BadParams {
            message: error.to_string(),
        }
    }
}

/// What the service keeps between requests: open watches, the agent's snapshots, and more as later
/// steps add them.
#[derive(Debug)]
pub struct AgentState {
    pub(crate) watches: watch::Watches,
    pub(crate) snapshots: engine_ecs::snapshot::Snapshots,
    pub(crate) journal: tx::Journal,
}

impl Default for AgentState {
    fn default() -> AgentState {
        AgentState {
            watches: watch::Watches::default(),
            journal: tx::Journal::default(),
            snapshots: engine_ecs::snapshot::Snapshots::new(
                engine_ecs::snapshot::SnapshotConfig::default(),
            ),
        }
    }
}

/// What an operation sees: the world, to itself, the service's config and state, and when this frame's
/// serving began, by the service's clock.
pub struct OpContext<'a> {
    pub world: &'a mut World,
    /// The host's phases, when it serves with them ([`Service::serve_phases`]).
    pub phases: Option<&'a engine_ecs::schedule::Phases>,
    pub limits: Limits,
    pub config: AgentConfig,
    pub state: &'a mut AgentState,
    pub now_ns: u64,
}

/// One operation: its params as parsed JSON in, its result as JSON text out.
pub struct Op(Box<dyn FnMut(&mut OpContext<'_>, &Json) -> Result<String, AgentError>>);

impl Op {
    pub fn new(
        run: impl FnMut(&mut OpContext<'_>, &Json) -> Result<String, AgentError> + 'static,
    ) -> Op {
        Op(Box::new(run))
    }
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Op")
    }
}

/// A request waiting in the inbox, with where its answer goes.
struct Pending {
    op: String,
    params: String,
    reply: Sender<Result<String, AgentError>>,
}

type Inbox = Arc<Mutex<VecDeque<Pending>>>;

/// Sends requests to a service from any thread.
#[derive(Clone)]
pub struct Handle {
    inbox: Inbox,
}

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Handle")
    }
}

impl Handle {
    /// Queues a request; its answer comes at the next frame that serves it.
    pub fn send(&self, op: &str, params: &str) -> Ticket {
        let (reply, answer) = channel();
        self.inbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_back(Pending {
                op: op.to_owned(),
                params: params.to_owned(),
                reply,
            });
        Ticket { answer }
    }
}

/// Where a request's answer arrives.
#[derive(Debug)]
pub struct Ticket {
    answer: Receiver<Result<String, AgentError>>,
}

impl Ticket {
    /// The answer, if it has come.
    pub fn try_take(&self) -> Option<Result<String, AgentError>> {
        self.answer.try_recv().ok()
    }

    /// Waits for the answer, or [`AgentError::Gone`] if the service went away first.
    pub fn wait(&self) -> Result<String, AgentError> {
        self.answer.recv().unwrap_or(Err(AgentError::Gone))
    }
}

/// One frame's serving, for the budget logs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServeReport {
    /// Requests answered this frame.
    pub served: usize,
    /// Requests left waiting for the next.
    pub waiting: usize,
    /// Time taken, in nanoseconds.
    pub used_ns: u64,
    /// How far past the budget it went, if it did.
    pub over_budget_ns: u64,
}

/// How many frames' reports the service keeps.
pub const FRAMES_KEPT: usize = 600;

/// The agent service: its operations, its inbox and its frames' reports.
pub struct Service {
    config: AgentConfig,
    state: AgentState,
    ops: BTreeMap<String, Op>,
    inbox: Inbox,
    frames: VecDeque<ServeReport>,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("config", &self.config)
            .field("ops", &self.ops.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Service {
    pub fn new(config: AgentConfig) -> Service {
        Service {
            config,
            state: AgentState::default(),
            ops: BTreeMap::new(),
            inbox: Arc::default(),
            frames: VecDeque::new(),
        }
    }

    pub fn config(&self) -> AgentConfig {
        self.config
    }

    /// Adds an operation under a name, replacing any with that name.
    pub fn register(&mut self, name: &str, op: Op) {
        self.ops.insert(name.to_owned(), op);
    }

    /// The operations' names, in order.
    pub fn ops(&self) -> Vec<String> {
        self.ops.keys().cloned().collect()
    }

    /// A way to send requests, for a transport's thread.
    pub fn handle(&self) -> Handle {
        Handle {
            inbox: Arc::clone(&self.inbox),
        }
    }

    /// The last frames' reports, oldest first.
    pub fn frames(&self) -> &VecDeque<ServeReport> {
        &self.frames
    }

    /// Serves waiting requests in order until the frame's budget is used. Called once a frame, after
    /// its fixed steps and before drawing.
    pub fn serve(&mut self, world: &mut World, clock: &dyn Clock) -> ServeReport {
        self.serve_inner(world, None, clock)
    }

    /// As [`Service::serve`], with the host's phases, which `systems.graph` and `profile.capture` read.
    pub fn serve_phases(
        &mut self,
        world: &mut World,
        phases: &engine_ecs::schedule::Phases,
        clock: &dyn Clock,
    ) -> ServeReport {
        self.serve_inner(world, Some(phases), clock)
    }

    fn serve_inner(
        &mut self,
        world: &mut World,
        phases: Option<&engine_ecs::schedule::Phases>,
        clock: &dyn Clock,
    ) -> ServeReport {
        let began = clock.now_ns();
        self.state.watches.expire(began, self.config.watch_idle_ns);
        let mut report = ServeReport::default();
        loop {
            let used = clock.now_ns().saturating_sub(began);
            if report.served > 0 && used >= self.config.budget_ns {
                break;
            }
            let next = self
                .inbox
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pop_front();
            let Some(pending) = next else {
                break;
            };
            let answer = self.answer(world, phases, &pending.op, &pending.params, began);
            // An agent that stopped waiting isn't an error here.
            let _ = pending.reply.send(answer);
            report.served += 1;
        }
        report.used_ns = clock.now_ns().saturating_sub(began);
        report.over_budget_ns = report.used_ns.saturating_sub(self.config.budget_ns);
        report.waiting = self
            .inbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        self.frames.push_back(report);
        if self.frames.len() > FRAMES_KEPT {
            self.frames.pop_front();
        }
        report
    }

    /// One request's answer, within the limits.
    fn answer(
        &mut self,
        world: &mut World,
        phases: Option<&engine_ecs::schedule::Phases>,
        op: &str,
        params: &str,
        now_ns: u64,
    ) -> Result<String, AgentError> {
        let limits = self.config.limits;
        if params.len() > limits.request_bytes {
            return Err(AgentError::RequestTooLarge {
                limit: limits.request_bytes,
                size: params.len(),
            });
        }
        let known = self.ops();
        let Some(run) = self.ops.get_mut(op) else {
            return Err(AgentError::UnknownOp {
                op: op.to_owned(),
                known,
            });
        };
        let params = if params.trim().is_empty() {
            Json::Object(Vec::new())
        } else {
            json::parse(params)?
        };
        let mut context = OpContext {
            world,
            phases,
            limits,
            config: self.config,
            state: &mut self.state,
            now_ns,
        };
        let result = (run.0)(&mut context, &params)?;
        if result.len() > limits.response_bytes {
            return Err(AgentError::ResponseTooLarge {
                limit: limits.response_bytes,
                size: result.len(),
            });
        }
        Ok(result)
    }
}
