//! The live agent API (`docs/design/ecs.md`, "Agent API: live inspect and edit"; `DECISIONS.md`, "ECS
//! Phase 4 plan" and "ECS agent service, Phase 4 steps 1 and 2").
//!
//! A transport, on its own thread, sends requests through a [`Handle`]. They wait in the service's
//! inbox until the host calls [`Service::serve`] once a frame, after that frame's fixed steps and
//! before drawing. Requests are then served in the order they came, each with the world to itself,
//! until the frame's budget is used: each one starts only while budget is left, and at least one is
//! served every frame, so a long request can't starve the rest. Requests and responses over their
//! size limits are refused, never served or sent.

mod access;
#[cfg(not(target_arch = "wasm32"))]
mod mcp;
mod reads;
mod snapshots;
mod time;
mod tools;
mod tx;
mod watch;

pub use access::{Approval, Scope, SessionId};
#[cfg(not(target_arch = "wasm32"))]
pub use mcp::{CURRENT, DEFAULT_PORT, LEGACY, McpConfig, McpServer};
pub use reads::register_reads;
pub use snapshots::register_snapshots;
pub use time::{TimeControl, register_time};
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
    /// An approval unanswered for this long is refused as timed out, in nanoseconds.
    pub approval_timeout_ns: u64,
}

impl Default for AgentConfig {
    /// 2 ms a frame, [`Limits::default`], watches dropped after 60 s unpolled, 16 at once, 64
    /// snapshots, and approvals timed out after 120 s.
    fn default() -> AgentConfig {
        AgentConfig {
            budget_ns: 2_000_000,
            limits: Limits::default(),
            watch_idle_ns: 60_000_000_000,
            max_watches: 16,
            max_snapshots: 64,
            approval_timeout_ns: 120_000_000_000,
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
                write!(
                    f,
                    "the request is {size} bytes, over the {limit}-byte limit"
                )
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
    pub(crate) time: time::TimeControl,
}

impl Default for AgentState {
    fn default() -> AgentState {
        AgentState {
            watches: watch::Watches::default(),
            journal: tx::Journal::default(),
            time: time::TimeControl::default(),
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
    /// Who sent the request: its session's name, or "host" for the game's own.
    pub who: String,
}

/// Work an operation hands back to finish in later frames (`DECISIONS.md`, "ECS Phases 3 to 7 gate
/// answers"): the service advances it with what's left of each frame's budget, a piece at least, while
/// other requests go on being served, and sends its answer once it's done.
pub trait Job {
    /// More of the work, while `keep_going` says to; the answer once it's done, then `None`.
    fn advance(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<String, AgentError>>;
}

/// An operation that answers now.
type Answer = Box<dyn FnMut(&mut OpContext<'_>, &Json) -> Result<String, AgentError>>;
/// An operation that starts a job to answer later.
type Start = Box<dyn FnMut(&mut OpContext<'_>, &Json) -> Result<Box<dyn Job>, AgentError>>;

/// The body of an operation: an answer now, or a job that answers later.
enum Run {
    Now(Answer),
    Later(Start),
}

/// What running an operation gave: its answer, or a job to finish it.
enum Outcome {
    Now(Result<String, AgentError>),
    Later(Box<dyn Job>),
}

/// One operation: its params as parsed JSON in, its result as JSON text out, and the scope it needs.
pub struct Op {
    run: Run,
    scope: Scope,
}

impl Op {
    /// A read operation.
    pub fn new(
        run: impl FnMut(&mut OpContext<'_>, &Json) -> Result<String, AgentError> + 'static,
    ) -> Op {
        Op {
            run: Run::Now(Box::new(run)),
            scope: Scope::Read,
        }
    }

    /// A read operation whose answer comes from a [`Job`] the service finishes in later frames.
    pub fn later(
        start: impl FnMut(&mut OpContext<'_>, &Json) -> Result<Box<dyn Job>, AgentError> + 'static,
    ) -> Op {
        Op {
            run: Run::Later(Box::new(start)),
            scope: Scope::Read,
        }
    }

    /// The same operation, needing another scope.
    pub fn scope(mut self, scope: Scope) -> Op {
        self.scope = scope;
        self
    }
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Op")
    }
}

/// A request waiting in the inbox, with where its answer goes.
#[derive(Debug)]
pub(crate) struct Pending {
    op: String,
    params: String,
    /// The session that sent it; none for the host's own, which needs no approval.
    session: Option<SessionId>,
    /// Approved by the person, so served without asking again.
    approved: bool,
    reply: Sender<Result<String, AgentError>>,
}

/// The inbox and the access state, shared with the transport's thread.
#[derive(Debug, Default)]
struct Shared {
    inbox: VecDeque<Pending>,
    access: access::Access,
}

type Inbox = Arc<Mutex<Shared>>;

fn lock(inbox: &Inbox) -> std::sync::MutexGuard<'_, Shared> {
    inbox
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sends requests to a service from any thread, opens sessions, and answers approvals.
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
    /// Queues the host's own request, which needs no approval; its answer comes at the next frame that
    /// serves it. Transports send as a session, with [`Handle::send_as`].
    pub fn send(&self, op: &str, params: &str) -> Ticket {
        self.queue(op, params, None)
    }

    /// Queues a session's request: reads are served at once, writes and control wait for approval.
    pub fn send_as(&self, session: SessionId, op: &str, params: &str) -> Ticket {
        self.queue(op, params, Some(session))
    }

    fn queue(&self, op: &str, params: &str, session: Option<SessionId>) -> Ticket {
        let (reply, answer) = channel();
        lock(&self.inbox).inbox.push_back(Pending {
            op: op.to_owned(),
            params: params.to_owned(),
            session,
            approved: false,
            reply,
        });
        Ticket { answer }
    }

    /// Opens a session, if the token is this run's.
    pub fn open_session(&self, token: &str, who: &str) -> Result<SessionId, AgentError> {
        lock(&self.inbox).access.open(token, who)
    }

    /// Ends a session: its standing allow goes with it, and its waiting approvals are refused.
    pub fn close_session(&self, session: SessionId) {
        let mut shared = lock(&self.inbox);
        shared.access.sessions.remove(&session);
        let (closed, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut shared.access.approvals)
            .into_iter()
            .partition(|(a, _)| a.session == session);
        shared.access.approvals = kept;
        for (_, pending) in closed {
            let _ = pending.reply.send(Err(AgentError::Failed {
                message: "the session closed".to_owned(),
            }));
        }
    }

    /// Ends a session's standing allow for writes.
    pub fn revoke(&self, session: SessionId) {
        if let Some(s) = lock(&self.inbox).access.sessions.get_mut(&session) {
            s.writes_allowed = false;
        }
    }

    /// The requests waiting for the person's answer, oldest first.
    pub fn approvals(&self) -> Vec<Approval> {
        lock(&self.inbox)
            .access
            .approvals
            .iter()
            .map(|(a, _)| a.clone())
            .collect()
    }

    /// Approves a waiting request; with `allow_session`, a write's session needs no approval for the
    /// rest of it. A control approval holds for the session either way. The request is served at the
    /// next frame. False if no request waits under that id.
    pub fn approve(&self, id: u64, allow_session: bool) -> bool {
        let mut shared = lock(&self.inbox);
        let Some(at) = shared.access.approvals.iter().position(|(a, _)| a.id == id) else {
            return false;
        };
        let (approval, mut pending) = shared.access.approvals.remove(at);
        if let Some(session) = shared.access.sessions.get_mut(&approval.session) {
            match approval.scope {
                Scope::Control => session.control_allowed = true,
                Scope::Write if allow_session => session.writes_allowed = true,
                _ => {}
            }
        }
        pending.approved = true;
        shared.inbox.push_front(pending);
        true
    }

    /// Denies a waiting request, which is answered as refused. False if none waits under that id.
    pub fn deny(&self, id: u64) -> bool {
        let mut shared = lock(&self.inbox);
        let Some(at) = shared.access.approvals.iter().position(|(a, _)| a.id == id) else {
            return false;
        };
        let (approval, pending) = shared.access.approvals.remove(at);
        let _ = pending.reply.send(Err(AgentError::Failed {
            message: format!("the person denied `{}`", approval.op),
        }));
        true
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

/// The agent service: its operations, its inbox, its running jobs and its frames' reports.
pub struct Service {
    config: AgentConfig,
    state: AgentState,
    ops: BTreeMap<String, Op>,
    inbox: Inbox,
    jobs: VecDeque<Running>,
    frames: VecDeque<ServeReport>,
}

/// A job in progress, and what its answer is for.
struct Running {
    job: Box<dyn Job>,
    then: Then,
}

enum Then {
    /// The answer to the request that started it.
    Reply(Sender<Result<String, AgentError>>),
    /// A session's commit waiting to be asked about: the dry run's diff becomes the approval's
    /// summary.
    Approval {
        pending: Pending,
        who: String,
        asked_ns: u64,
    },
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
        let inbox: Inbox = Arc::default();
        lock(&inbox).access.token = access::random_token();
        Service {
            config,
            state: AgentState::default(),
            ops: BTreeMap::new(),
            inbox,
            jobs: VecDeque::new(),
            frames: VecDeque::new(),
        }
    }

    /// This run's token, which a session opens with.
    pub fn token(&self) -> String {
        lock(&self.inbox).access.token.clone()
    }

    /// Writes `{"url", "token"}` to a file in the user's temp folder, readable only by them where the
    /// OS allows, for an agent's MCP config to point at; returns its path. The URL is the MCP server's,
    /// or null if none runs.
    pub fn write_token_file(&self, url: Option<&str>) -> std::io::Result<std::path::PathBuf> {
        let path =
            std::env::temp_dir().join(format!("agenticengine-agent-{}.json", std::process::id()));
        let url = url.map_or_else(|| "null".to_owned(), json::quote);
        std::fs::write(
            &path,
            format!("{{\"url\":{url},\"token\":{}}}", json::quote(&self.token())),
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(path)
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

    /// The budget log: the kept frames' reports as CSV, oldest first, with a header row:
    /// `frame,served,waiting,used_ns,over_budget_ns`, frames counted from the oldest kept.
    pub fn budget_log_csv(&self) -> String {
        let mut out = String::from(
            "frame,served,waiting,used_ns,over_budget_ns
",
        );
        for (i, r) in self.frames.iter().enumerate() {
            out.push_str(&format!(
                "{i},{},{},{},{}
",
                r.served, r.waiting, r.used_ns, r.over_budget_ns
            ));
        }
        out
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
        self.time_out_approvals(began);
        let mut report = ServeReport::default();
        loop {
            let used = clock.now_ns().saturating_sub(began);
            if report.served > 0 && used >= self.config.budget_ns {
                break;
            }
            let next = lock(&self.inbox).inbox.pop_front();
            let Some(pending) = next else {
                break;
            };
            let who = match pending.session {
                None => "host".to_owned(),
                Some(id) => match lock(&self.inbox).access.sessions.get(&id) {
                    Some(session) => session.who.clone(),
                    None => {
                        let _ = pending.reply.send(Err(AgentError::Failed {
                            message: "the session closed".to_owned(),
                        }));
                        continue;
                    }
                },
            };
            if self.needs_approval(&pending) {
                self.ask(world, pending, &who, began);
                continue;
            }
            // An agent that stopped waiting isn't an error here.
            match self.answer(world, phases, &pending.op, &pending.params, began, who) {
                Ok(Outcome::Now(answer)) => {
                    let _ = pending.reply.send(answer);
                }
                Ok(Outcome::Later(job)) => self.jobs.push_back(Running {
                    job,
                    then: Then::Reply(pending.reply),
                }),
                Err(error) => {
                    let _ = pending.reply.send(Err(error));
                }
            }
            report.served += 1;
        }
        self.run_jobs(clock, began);
        report.used_ns = clock.now_ns().saturating_sub(began);
        report.over_budget_ns = report.used_ns.saturating_sub(self.config.budget_ns);
        report.waiting = lock(&self.inbox).inbox.len();
        self.frames.push_back(report);
        if self.frames.len() > FRAMES_KEPT {
            self.frames.pop_front();
        }
        report
    }

    /// Advances running jobs, oldest first, with what's left of the frame's budget: the first a piece
    /// at least, however much the requests used, so a busy inbox can't starve a job.
    fn run_jobs(&mut self, clock: &dyn Clock, began: u64) {
        let budget = self.config.budget_ns;
        let mut first = true;
        while let Some(mut running) = self.jobs.pop_front() {
            if !first && clock.now_ns().saturating_sub(began) >= budget {
                self.jobs.push_front(running);
                return;
            }
            first = false;
            let mut keep_going = || clock.now_ns().saturating_sub(began) < budget;
            match running.job.advance(&mut keep_going) {
                // It stopped for the budget.
                None => {
                    self.jobs.push_front(running);
                    return;
                }
                Some(result) => self.finish_job(running.then, result),
            }
        }
    }

    /// Sends a finished job's answer, size-checked as any answer is, or files the approval it was for.
    fn finish_job(&mut self, then: Then, result: Result<String, AgentError>) {
        match then {
            Then::Reply(reply) => {
                let limit = self.config.limits.response_bytes;
                let result = result.and_then(|answer| {
                    if answer.len() > limit {
                        Err(AgentError::ResponseTooLarge {
                            limit,
                            size: answer.len(),
                        })
                    } else {
                        Ok(answer)
                    }
                });
                let _ = reply.send(result);
            }
            Then::Approval {
                pending,
                who,
                asked_ns,
            } => self.file_approval(pending, &who, result.ok(), asked_ns),
        }
    }

    /// Refuses approvals unanswered for the configured time.
    fn time_out_approvals(&mut self, now_ns: u64) {
        let timeout = self.config.approval_timeout_ns;
        let mut shared = lock(&self.inbox);
        let (late, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut shared.access.approvals)
            .into_iter()
            .partition(|(a, _)| now_ns.saturating_sub(a.asked_ns) > timeout);
        shared.access.approvals = kept;
        for (approval, pending) in late {
            let _ = pending.reply.send(Err(AgentError::Failed {
                message: format!(
                    "no answer to the approval for `{}` in {} s",
                    approval.op,
                    timeout / 1_000_000_000
                ),
            }));
        }
    }

    /// Whether a session's request waits for the person: a write without a standing allow, or control
    /// not yet granted. The host's own requests and approved ones never wait.
    fn needs_approval(&self, pending: &Pending) -> bool {
        let Some(session) = pending.session else {
            return false;
        };
        if pending.approved {
            return false;
        }
        let Some(op) = self.ops.get(&pending.op) else {
            return false;
        };
        let shared = lock(&self.inbox);
        let Some(s) = shared.access.sessions.get(&session) else {
            return false;
        };
        match op.scope {
            Scope::Read => false,
            Scope::Write => !s.writes_allowed,
            Scope::Control => !s.control_allowed,
        }
    }

    /// Asks the person about a request. A commit is asked once a dry run of it, built over frames as a
    /// job, gives its summary; anything else is asked now.
    fn ask(&mut self, world: &mut World, pending: Pending, who: &str, now_ns: u64) {
        if pending.op == "tx.commit" {
            let job = json::parse(&pending.params)
                .ok()
                .and_then(|p| p.get("edits").cloned())
                .and_then(|edits| world.start_preview(&edits).ok());
            if let Some(job) = job {
                self.jobs.push_back(Running {
                    job: Box::new(tx::Preview(job)),
                    then: Then::Approval {
                        pending,
                        who: who.to_owned(),
                        asked_ns: now_ns,
                    },
                });
                return;
            }
        }
        self.file_approval(pending, who, None, now_ns);
    }

    /// Files a request for the person's answer, with a summary from its dry run's diff if it has one.
    fn file_approval(&mut self, pending: Pending, who: &str, diff: Option<String>, now_ns: u64) {
        let scope = self.ops.get(&pending.op).map_or(Scope::Read, |op| op.scope);
        let summary = match &diff {
            Some(diff) => access::summarize(&pending.op, who, diff),
            None => format!("{who} asks to {}", pending.op),
        };
        let mut shared = lock(&self.inbox);
        let id = shared.access.next_approval;
        shared.access.next_approval += 1;
        let session = pending.session.expect("only sessions ask");
        shared.access.approvals.push((
            Approval {
                id,
                session,
                who: who.to_owned(),
                op: pending.op.clone(),
                scope,
                summary,
                diff,
                asked_ns: now_ns,
            },
            pending,
        ));
    }

    /// Whether an agent has paused play. A host that honours it runs no fixed steps while paused,
    /// except those [`Service::take_step`] hands out.
    pub fn is_paused(&self) -> bool {
        self.state.time.paused
    }

    /// Takes one step an agent owed with `time.step`, if any: true means the host runs one fixed step.
    pub fn take_step(&mut self) -> bool {
        let time = &mut self.state.time;
        if time.steps_owed == 0 {
            return false;
        }
        time.steps_owed -= 1;
        true
    }

    /// The pause state, for the host's agent panel.
    pub fn time(&self) -> TimeControl {
        self.state.time
    }

    /// The requests waiting for the person's answer, for the game window's prompt.
    pub fn approvals(&self) -> Vec<Approval> {
        self.handle().approvals()
    }

    /// One request's answer, within the limits.
    fn answer(
        &mut self,
        world: &mut World,
        phases: Option<&engine_ecs::schedule::Phases>,
        op: &str,
        params: &str,
        now_ns: u64,
        who: String,
    ) -> Result<Outcome, AgentError> {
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
            who,
        };
        let result = match &mut run.run {
            Run::Now(run) => run(&mut context, &params)?,
            Run::Later(start) => return Ok(Outcome::Later(start(&mut context, &params)?)),
        };
        if result.len() > limits.response_bytes {
            return Err(AgentError::ResponseTooLarge {
                limit: limits.response_bytes,
                size: result.len(),
            });
        }
        Ok(Outcome::Now(Ok(result)))
    }
}
