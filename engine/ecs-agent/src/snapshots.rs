//! `snapshot.take`, `snapshot.diff` and `snapshot.clear` (`DECISIONS.md`, "ECS agent snapshots and
//! transactions, Phase 4 steps 5 and 6"): an agent holds up to `max_snapshots` of the world, each a
//! delta on the one before, and diffs any two as JSON.

use crate::{AgentError, Op, Service};
use engine_ecs::json::Json;
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};

fn index(params: &Json, key: &str) -> Result<usize, AgentError> {
    params
        .get(key)
        .and_then(Json::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| AgentError::BadParams {
            message: format!("`{key}` is a snapshot index `snapshot.take` gave"),
        })
}

/// Adds the snapshot operations to a service.
pub fn register_snapshots(service: &mut Service) {
    service.register(
        "snapshot.take",
        Op::new(|context, _| {
            let held = context.state.snapshots.len();
            if held >= context.config.max_snapshots {
                return Err(AgentError::Failed {
                    message: format!(
                        "{held} snapshots are held, the most; `snapshot.clear` drops them"
                    ),
                });
            }
            context.state.snapshots.take(context.world);
            Ok(format!(
                "{{\"snapshot\":{held},\"step\":{}}}",
                context.world.step()
            ))
        }),
    );
    service.register(
        "snapshot.diff",
        Op::new(|context, params| {
            let (from, to) = (index(params, "from")?, index(params, "to")?);
            context
                .state
                .snapshots
                .diff(from, to, context.world)
                .map_err(|e| AgentError::Failed {
                    message: e.to_string(),
                })
        }),
    );
    service.register(
        "snapshot.clear",
        Op::new(|context, _| {
            let dropped = context.state.snapshots.len();
            context.state.snapshots = Snapshots::new(SnapshotConfig::default());
            Ok(format!("{{\"dropped\":{dropped}}}"))
        }),
    );
}
