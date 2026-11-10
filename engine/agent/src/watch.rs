//! `world.watch` (`DECISIONS.md`, "ECS world.watch, Phase 4 step 3"): a watch remembers a query, its
//! fields, who matched at its last poll with each one's row then, and the change tick then. A poll
//! reports rows whose watched values changed since, entities that newly match, and entities that left.
//! Change ticks narrow the candidates: the query with a `changed` term for each watched component.
//! Those ticks are per chunk unless a component tracks rows, so a candidate is reported only if its row
//! differs from the one kept. Watches unpolled for the configured time are dropped, and only so many may
//! be open.

use crate::{AgentError, Op, OpContext, Service};
use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::json::{Json, quote};
use std::collections::{BTreeMap, BTreeSet};

/// One open watch.
#[derive(Debug)]
struct Watch {
    query: String,
    fields: Vec<String>,
    /// The components the fields name, whose `changed` terms narrow a poll; none watches every row.
    components: Vec<String>,
    /// Who matched at the last poll, by handle bits, with each one's row then.
    last: BTreeMap<u64, String>,
    /// The world's change tick at the last poll.
    since: u64,
    /// When it was last polled, by the service's clock.
    polled_ns: u64,
}

/// The open watches, by id.
#[derive(Debug, Default)]
pub(crate) struct Watches {
    open: BTreeMap<u64, Watch>,
    next: u64,
}

impl Watches {
    /// Drops every watch not polled within `idle_ns` of `now_ns`.
    pub(crate) fn expire(&mut self, now_ns: u64, idle_ns: u64) {
        self.open
            .retain(|_, w| now_ns.saturating_sub(w.polled_ns) <= idle_ns);
    }
}

fn failed(message: impl Into<String>) -> AgentError {
    AgentError::Failed {
        message: message.into(),
    }
}

fn bad(message: impl Into<String>) -> AgentError {
    AgentError::BadParams {
        message: message.into(),
    }
}

/// The query's matches now, or why it can't run.
fn matches(context: &OpContext<'_>, query: &str) -> Result<Vec<Entity>, AgentError> {
    let parsed = DslQuery::parse(context.world, query).map_err(|e| failed(e.to_string()))?;
    parsed
        .try_entities(context.world)
        .map_err(|e| failed(e.to_string()))
}

fn watch_id(params: &Json) -> Result<u64, AgentError> {
    params
        .get("watch")
        .and_then(Json::as_u64)
        .ok_or_else(|| bad("`watch` is the id `world.watch` gave"))
}

fn rows(
    context: &OpContext<'_>,
    entities: &[Entity],
    fields: &[String],
) -> Result<String, AgentError> {
    context
        .world
        .rows_json(entities, fields)
        .map_err(|e| failed(e.to_string()))
}

/// One entity's row, as a list item.
fn row(context: &OpContext<'_>, entity: Entity, fields: &[String]) -> Result<String, AgentError> {
    let list = rows(context, &[entity], fields)?;
    Ok(list[1..list.len() - 1].to_owned())
}

/// The members whose watched components changed after `since`, by change ticks: every member when no
/// component is named.
fn candidates(
    context: &OpContext<'_>,
    query: &str,
    components: &[String],
    since: u64,
) -> Result<Option<BTreeSet<u64>>, AgentError> {
    if components.is_empty() {
        return Ok(None);
    }
    let mut found = BTreeSet::new();
    for component in components {
        let text = format!("{query}, changed {component}");
        let parsed = DslQuery::parse(context.world, &text).map_err(|e| failed(e.to_string()))?;
        let since_tick = parsed
            .try_entities_since(context.world, since)
            .map_err(|e| failed(e.to_string()))?;
        found.extend(since_tick.iter().map(|e| e.to_bits()));
    }
    Ok(Some(found))
}

/// A list of field paths, or none if it's left out.
pub(crate) fn field_list(params: &Json) -> Result<Vec<String>, AgentError> {
    match params.get("fields") {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(list) => list
            .as_array()
            .ok_or_else(|| bad("`fields` is a list of paths"))?
            .iter()
            .map(|f| {
                f.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad("`fields` is a list of paths"))
            })
            .collect(),
    }
}

/// Adds `world.watch`, `world.watch.poll` and `world.watch.stop` to a service.
pub fn register_watch(service: &mut Service) {
    service.register(
        "world.watch",
        Op::new(|context, params| {
            let query = params
                .get("query")
                .and_then(Json::as_str)
                .ok_or_else(|| bad("`query` is a required string"))?
                .to_owned();
            let fields = field_list(params)?;
            let mut components: Vec<String> = Vec::new();
            for field in &fields {
                let name = field
                    .split(['.', '['])
                    .next()
                    .unwrap_or(field)
                    .to_owned();
                if !components.contains(&name) {
                    components.push(name);
                }
            }
            if context.state.watches.open.len() >= context.config.max_watches {
                let open: Vec<String> = context
                    .state
                    .watches
                    .open
                    .keys()
                    .map(u64::to_string)
                    .collect();
                return Err(failed(format!(
                    "{} watches are open, the most at once: {}; stop one first",
                    open.len(),
                    open.join(", ")
                )));
            }
            let now = matches(context, &query)?;
            let first: Vec<Entity> = now
                .iter()
                .copied()
                .take(context.limits.page_default)
                .collect();
            let first_rows = rows(context, &first, &fields)?;
            let mut last = BTreeMap::new();
            for e in &now {
                last.insert(e.to_bits(), row(context, *e, &fields)?);
            }
            let since = context.world.change_tick();
            let polled_ns = context.now_ns;
            let watches = &mut context.state.watches;
            let id = watches.next;
            watches.next += 1;
            watches.open.insert(
                id,
                Watch {
                    query,
                    fields,
                    components,
                    last,
                    since,
                    polled_ns,
                },
            );
            Ok(format!(
                "{{\"watch\":{id},\"total\":{},\"rows\":{first_rows}}}",
                now.len()
            ))
        }),
    );
    service.register(
        "world.watch.poll",
        Op::new(|context, params| {
            let id = watch_id(params)?;
            let Some(watch) = context.state.watches.open.get(&id) else {
                return Err(failed(format!("no open watch {id}")));
            };
            let (query, fields, components, since) = (
                watch.query.clone(),
                watch.fields.clone(),
                watch.components.clone(),
                watch.since,
            );
            let previous = watch.last.clone();
            let now = matches(context, &query)?;
            let narrowed = candidates(context, &query, &components, since)?;
            let mut last = BTreeMap::new();
            let (mut changed, mut entered) = (Vec::new(), Vec::new());
            for e in &now {
                let bits = e.to_bits();
                match previous.get(&bits) {
                    None => {
                        let fresh = row(context, *e, &fields)?;
                        entered.push(fresh.clone());
                        last.insert(bits, fresh);
                    }
                    Some(kept) if narrowed.as_ref().is_none_or(|n| n.contains(&bits)) => {
                        let fresh = row(context, *e, &fields)?;
                        if fresh != *kept {
                            changed.push(fresh.clone());
                        }
                        last.insert(bits, fresh);
                    }
                    Some(kept) => {
                        last.insert(bits, kept.clone());
                    }
                }
            }
            let left: Vec<String> = previous
                .keys()
                .filter(|bits| !last.contains_key(bits))
                .map(|bits| quote(&Entity::from_bits(*bits).to_string()))
                .collect();
            let report = format!(
                "{{\"watch\":{id},\"changed\":[{}],\"entered\":[{}],\"left\":[{}]}}",
                changed.join(","),
                entered.join(","),
                left.join(",")
            );
            let tick = context.world.change_tick();
            let now_ns = context.now_ns;
            let watch = context
                .state
                .watches
                .open
                .get_mut(&id)
                .expect("found above");
            watch.last = last;
            watch.since = tick;
            watch.polled_ns = now_ns;
            Ok(report)
        }),
    );
    service.register(
        "world.watch.stop",
        Op::new(|context, params| {
            let id = watch_id(params)?;
            match context.state.watches.open.remove(&id) {
                Some(_) => Ok(format!("{{\"stopped\":{id}}}")),
                None => Err(failed(format!("no open watch {id}"))),
            }
        }),
    );
}
