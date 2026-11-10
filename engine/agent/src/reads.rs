//! The read operations (`DECISIONS.md`, "ECS Phase 4 plan" step 2): `schema.list`, `schema.get`,
//! `world.query` and `entity.get`, each a thin call into the world's agent-facing views.

use crate::{AgentError, Op, Service};
use engine_ecs::json::Json;

fn bad(message: impl Into<String>) -> AgentError {
    AgentError::BadParams {
        message: message.into(),
    }
}

/// A required string param.
fn text<'a>(params: &'a Json, key: &str) -> Result<&'a str, AgentError> {
    params
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| bad(format!("`{key}` is a required string")))
}

/// The host's phases, or why they're missing.
fn phases<'a>(
    context: &'a crate::OpContext<'_>,
) -> Result<&'a engine_ecs::schedule::Phases, AgentError> {
    context.phases.ok_or_else(|| AgentError::Failed {
        message: "the host serves requests without its phases, so systems can't be read".to_owned(),
    })
}

/// Adds the read operations to a service.
pub fn register_reads(service: &mut Service) {
    service.register(
        "systems.graph",
        Op::new(|context, _| Ok(phases(context)?.graph_json(context.world))),
    );
    service.register(
        "profile.capture",
        Op::new(|context, _| Ok(phases(context)?.profile(context.world).to_json())),
    );
    service.register(
        "schema.list",
        Op::new(|context, _| Ok(context.world.schema_list_json())),
    );
    service.register(
        "schema.get",
        Op::new(|context, params| {
            let name = text(params, "name")?;
            context
                .world
                .schema_json(name)
                .ok_or_else(|| AgentError::Failed {
                    message: format!("no component, resource or relation is named `{name}`"),
                })
        }),
    );
    service.register(
        "entity.get",
        Op::new(|context, params| {
            let name = text(params, "entity")?;
            let entity = context
                .world
                .parse_entity(name)
                .ok_or_else(|| AgentError::Failed {
                    message: format!("no live entity `{name}`"),
                })?;
            context
                .world
                .entity_get_json(entity)
                .ok_or_else(|| AgentError::Failed {
                    message: format!("no live entity `{name}`"),
                })
        }),
    );
    service.register(
        "world.query",
        Op::new(|context, params| {
            let query = text(params, "query")?;
            let fields = crate::watch::field_list(params)?;
            let limits = context.limits;
            let page = match params.get("page") {
                None | Some(Json::Null) => limits.page_default,
                Some(n) => {
                    let n = n
                        .as_u64()
                        .ok_or_else(|| bad("`page` is a whole number of rows"))?;
                    usize::try_from(n).unwrap_or(usize::MAX)
                }
            }
            .min(limits.page_max);
            let offset = match params.get("cursor") {
                None | Some(Json::Null) => 0,
                Some(c) => c
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| bad("`cursor` is the `next` a page gave"))?,
            };
            context
                .world
                .query_json(query, &fields, offset, page)
                .map_err(|e| AgentError::Failed {
                    message: e.to_string(),
                })
        }),
    );
}
