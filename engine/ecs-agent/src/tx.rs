//! Transactions (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and 6"):
//! `tx.preview` dry-runs a list of edits in a scratch copy and returns the diff; `tx.commit` applies
//! them to the live world at this sync point and journals them, with who sent them, the edits and the
//! diff; `tx.undo` reverts the newest commit not yet undone, refusing if what it touched has changed
//! since; `tx.journal` lists the journal, newest first.

use crate::{AgentError, Job, Op, Scope, Service};
use engine_ecs::edit::{EditError, EditRecord};
use engine_ecs::json::{Json, quote};
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
use engine_ecs::world::World;
use std::collections::VecDeque;

/// How many commits the journal keeps, and so how far back undo reaches.
pub const JOURNAL_KEPT: usize = 100;

/// One committed transaction.
#[derive(Debug)]
pub(crate) struct Entry {
    id: u64,
    who: String,
    edits: String,
    diff: String,
    record: EditRecord,
    undone: bool,
}

/// The journal of commits, oldest first.
#[derive(Debug, Default)]
pub(crate) struct Journal {
    entries: VecDeque<Entry>,
    next: u64,
}

fn edit_failed(error: &EditError) -> AgentError {
    AgentError::Failed {
        message: error.to_string(),
    }
}

/// The edits param: a list.
fn edits(params: &Json) -> Result<&Json, AgentError> {
    params
        .get("edits")
        .filter(|e| e.as_array().is_some())
        .ok_or_else(|| AgentError::BadParams {
            message: "`edits` is a list of edits".to_owned(),
        })
}

fn live(world: &World, name: &str) -> Option<engine_ecs::entity::Entity> {
    world.parse_entity(name)
}

fn names(entities: &[engine_ecs::entity::Entity]) -> String {
    format!(
        "[{}]",
        entities
            .iter()
            .map(|e| quote(&e.to_string()))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// Applies a transaction to the live world and journals it; returns its id and what it spawned and
/// despawned. Used by `tx.commit`, and by step 7's approvals once a commit is approved.
pub(crate) fn commit(
    world: &mut World,
    journal: &mut Journal,
    who: &str,
    edits: &Json,
) -> Result<String, AgentError> {
    let mut steps = Snapshots::new(SnapshotConfig::default());
    steps.take(world);
    let record = world
        .apply_edits(edits, &live)
        .map_err(|e| edit_failed(&e))?;
    steps.take(world);
    let diff = steps.diff(0, 1, world).map_err(|e| AgentError::Failed {
        message: e.to_string(),
    })?;
    let id = journal.next;
    journal.next += 1;
    let answer = format!(
        "{{\"tx\":{id},\"spawned\":{},\"despawned\":{}}}",
        names(record.spawned()),
        names(&record.despawned())
    );
    journal.entries.push_back(Entry {
        id,
        who: who.to_owned(),
        edits: edits.to_text(),
        diff,
        record,
        undone: false,
    });
    if journal.entries.len() > JOURNAL_KEPT {
        journal.entries.pop_front();
    }
    Ok(answer)
}

/// A dry run built over frames (`DECISIONS.md`, "ECS Phases 3 to 7 gate answers"): `tx.preview`'s
/// answer, and the summary a session's commit is asked about.
pub(crate) struct Preview(pub(crate) engine_ecs::edit::PreviewJob);

impl Job for Preview {
    fn advance(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<String, AgentError>> {
        self.0
            .advance(keep_going)
            .map(|done| done.map_err(|e| edit_failed(&e)))
    }
}

/// Adds `tx.preview`, `tx.commit`, `tx.undo` and `tx.journal` to a service.
pub fn register_tx(service: &mut Service) {
    service.register(
        "tx.preview",
        Op::later(|context, params| {
            let job = context
                .world
                .start_preview(edits(params)?)
                .map_err(|e| edit_failed(&e))?;
            Ok(Box::new(Preview(job)) as Box<dyn Job>)
        }),
    );
    service.register(
        "tx.commit",
        Op::new(|context, params| {
            let edits = edits(params)?;
            // A session's name, or for the host's own commits, the name it gives.
            let who = match (
                context.who.as_str(),
                params.get("who").and_then(Json::as_str),
            ) {
                ("host", Some(named)) => named.to_owned(),
                (who, _) => who.to_owned(),
            };
            commit(context.world, &mut context.state.journal, &who, edits)
        })
        .scope(Scope::Write),
    );
    service.register(
        "tx.undo",
        Op::new(|context, _| {
            let Some(entry) = context
                .state
                .journal
                .entries
                .iter_mut()
                .rev()
                .find(|e| !e.undone)
            else {
                return Err(AgentError::Failed {
                    message: "there's no commit left to undo".to_owned(),
                });
            };
            let back = context
                .world
                .undo_edits(&entry.record)
                .map_err(|e| edit_failed(&e))?;
            entry.undone = true;
            let removed = names(entry.record.spawned());
            let reverted = entry.record.touched();
            let restored: Vec<String> = back
                .iter()
                .map(|(old, new)| {
                    format!("[{},{}]", quote(&old.to_string()), quote(&new.to_string()))
                })
                .collect();
            Ok(format!(
                "{{\"undone\":{},\"despawned\":{removed},\"reverted\":{reverted},\"restored\":[{}]}}",
                entry.id,
                restored.join(",")
            ))
        })
        .scope(Scope::Write),
    );
    service.register(
        "tx.journal",
        Op::new(|context, params| {
            // One entry with its diff, or every entry without.
            if let Some(id) = params.get("tx").and_then(Json::as_u64) {
                let entry = context
                    .state
                    .journal
                    .entries
                    .iter()
                    .find(|e| e.id == id)
                    .ok_or_else(|| AgentError::Failed {
                        message: format!("transaction {id} isn't in the journal"),
                    })?;
                return Ok(format!(
                    "{{\"tx\":{},\"who\":{},\"undone\":{},\"edits\":{},\"diff\":{}}}",
                    entry.id,
                    quote(&entry.who),
                    entry.undone,
                    entry.edits,
                    entry.diff
                ));
            }
            let entries: Vec<String> = context
                .state
                .journal
                .entries
                .iter()
                .rev()
                .map(|e| {
                    format!(
                        "{{\"tx\":{},\"who\":{},\"undone\":{},\"edits\":{}}}",
                        e.id,
                        quote(&e.who),
                        e.undone,
                        e.edits
                    )
                })
                .collect();
            Ok(format!("{{\"journal\":[{}]}}", entries.join(",")))
        }),
    );
}
