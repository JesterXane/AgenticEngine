//! `time.pause` and `time.step` (`docs/design/ecs.md`, "Agent API"; `DECISIONS.md`, "ECS Phase 4
//! plan" step 8), both control-scoped. The service can't stop the host's loop itself, so it holds the
//! state the host reads each frame: whether play is paused, and how many single steps are owed.

use crate::{AgentError, Op, Scope, Service};
use engine_ecs::json::Json;

/// Whether play is paused, and the single steps an agent asked for while it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimeControl {
    pub paused: bool,
    pub steps_owed: u32,
}

fn state(time: TimeControl) -> String {
    format!(
        "{{\"paused\":{},\"steps_owed\":{}}}",
        time.paused, time.steps_owed
    )
}

/// Adds `time.pause` and `time.step` to a service.
pub fn register_time(service: &mut Service) {
    service.register(
        "time.pause",
        Op::new(|context, params| {
            // `{"paused": false}` resumes; anything else pauses.
            let paused = params.get("paused").and_then(Json::as_bool).unwrap_or(true);
            let time = &mut context.state.time;
            time.paused = paused;
            if !paused {
                time.steps_owed = 0;
            }
            Ok(state(*time))
        })
        .scope(Scope::Control),
    );
    service.register(
        "time.step",
        Op::new(|context, params| {
            let count = match params.get("count") {
                None => 1,
                Some(n) => n
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or_else(|| AgentError::BadParams {
                        message: "`count` is a whole number of steps, at least 1".to_owned(),
                    })?,
            };
            let time = &mut context.state.time;
            if !time.paused {
                return Err(AgentError::Failed {
                    message: "play isn't paused; `time.pause` first".to_owned(),
                });
            }
            time.steps_owed = time.steps_owed.saturating_add(count);
            Ok(state(*time))
        })
        .scope(Scope::Control),
    );
}
