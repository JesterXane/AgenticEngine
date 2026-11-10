//! Sessions, scopes and approvals (`docs/design/ecs.md`, "Agent API", safety model; `DECISIONS.md`,
//! "ECS agent access, Phase 4 step 7").
//!
//! A session opens with the run's token. Read operations are served at once. A write needs the
//! person's approval, per transaction or as a standing allow for the session; a control operation asks
//! once, then holds for the session. While it waits, the request sits in the approvals list, which the
//! game window draws as a prompt and the transport can put to the agent's chat; whichever answers first
//! decides. An approval unanswered for the configured time is refused as timed out.

use crate::AgentError;
use std::collections::BTreeMap;

/// What an operation needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    /// Granted with the token.
    Read,
    /// Needs approval, per transaction or as a standing allow.
    Write,
    /// Asks once, then holds for the session.
    Control,
}

/// A session's handle, from [`crate::Handle::open_session`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub u64);

/// One open session.
#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub(crate) who: String,
    pub(crate) writes_allowed: bool,
    pub(crate) control_allowed: bool,
}

/// A request waiting for the person's answer, as a prompt shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub id: u64,
    pub session: SessionId,
    /// Who the session says it is.
    pub who: String,
    pub op: String,
    pub scope: Scope,
    /// One line for the prompt: what it would change.
    pub summary: String,
    /// The dry run's diff, for a write that has one.
    pub diff: Option<String>,
    /// When it was asked, by the service's clock.
    pub asked_ns: u64,
}

/// Sessions and approvals, shared with the transport's thread.
#[derive(Debug, Default)]
pub(crate) struct Access {
    pub(crate) token: String,
    pub(crate) sessions: BTreeMap<SessionId, Session>,
    pub(crate) next_session: u64,
    /// Waiting approvals, oldest first, each with its request.
    pub(crate) approvals: Vec<(Approval, crate::Pending)>,
    pub(crate) next_approval: u64,
}

impl Access {
    pub(crate) fn open(&mut self, token: &str, who: &str) -> Result<SessionId, AgentError> {
        if token != self.token {
            return Err(AgentError::Failed {
                message: "the token is wrong".to_owned(),
            });
        }
        let id = SessionId(self.next_session);
        self.next_session += 1;
        self.sessions.insert(
            id,
            Session {
                who: who.to_owned(),
                writes_allowed: false,
                control_allowed: false,
            },
        );
        Ok(id)
    }
}

/// The web build's token: it serves no MCP server, so it needs no secrecy, and the clock and process id
/// the native token mixes in aren't there on `wasm32-unknown-unknown`.
#[cfg(target_arch = "wasm32")]
pub(crate) fn random_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("{:032x}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// A random token for this run: two SipHash outputs under the process's random keys, with the time,
/// as 32 hex digits.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    (0..2u64)
        .map(|i| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_u64(i);
            hasher.write_u128(nanos);
            hasher.write_u32(std::process::id());
            format!("{:016x}", hasher.finish())
        })
        .collect()
}

/// One line saying what a write would change, from its dry run's diff: how many components change and
/// how many entities are spawned and despawned.
pub(crate) fn summarize(op: &str, who: &str, diff: &str) -> String {
    let section = |key: &str, end: &str| {
        diff.split_once(&format!("\"{key}\":["))
            .and_then(|(_, rest)| rest.split_once(end))
            .map_or("", |(inside, _)| inside)
    };
    let changed = section("changed", ",\"relations\"")
        .matches("\"component\":")
        .count();
    let spawned = section("spawned", "],\"despawned\"")
        .matches("{\"entity\":")
        .count();
    let despawned = section("despawned", "],\"changed\"").matches('"').count() / 2;
    format!(
        "{who} asks to {op}: {changed} component changes, {spawned} spawned, {despawned} despawned"
    )
}
