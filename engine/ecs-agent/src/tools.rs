//! Each operation as an MCP tool: a description and a JSON Schema for its arguments (`DECISIONS.md`,
//! "ECS MCP transport, Phase 4 step 9"). An operation registered without an entry here is listed with
//! a generic description and any object as its arguments.

/// No arguments: an object with no properties, as the spec asks for a tool without parameters
/// (https://modelcontextprotocol.io/specification/2026-07-28/server/tools.md).
const NONE: &str = r#"{"type":"object","additionalProperties":false}"#;

/// Each known operation: its name, description and argument schema.
const TABLE: &[(&str, &str, &str)] = &[
    (
        "schema.list",
        "Every component, resource and relation the game registered, with whether it's reflected.",
        NONE,
    ),
    (
        "schema.get",
        "One component's, reflected resource's or reflected relation's JSON Schema, by name.",
        r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#,
    ),
    (
        "entity.get",
        "One entity's components and relationships, by handle (12v0) or stable id.",
        r#"{"type":"object","properties":{"entity":{"type":"string"}},"required":["entity"]}"#,
    ),
    (
        "world.query",
        "A page of a query's rows. The query is the ECS text DSL, such as \"Pos, Vel, !Asleep\". Fields pick paths such as \"Pos.x\". Follow `next` as the cursor for the next page.",
        r#"{"type":"object","properties":{"query":{"type":"string"},"fields":{"type":"array","items":{"type":"string"}},"page":{"type":"integer","minimum":1},"cursor":{"type":"string"}},"required":["query"]}"#,
    ),
    (
        "world.watch",
        "Watches a query: returns a watch id and the first rows; poll it for what changed, entered and left.",
        r#"{"type":"object","properties":{"query":{"type":"string"},"fields":{"type":"array","items":{"type":"string"}}},"required":["query"]}"#,
    ),
    (
        "world.watch.poll",
        "What changed, entered and left a watch's query since its last poll.",
        r#"{"type":"object","properties":{"watch":{"type":"integer"}},"required":["watch"]}"#,
    ),
    (
        "world.watch.stop",
        "Ends a watch.",
        r#"{"type":"object","properties":{"watch":{"type":"integer"}},"required":["watch"]}"#,
    ),
    (
        "systems.graph",
        "Each phase's systems in order, with what they read and write, sync points and timings.",
        NONE,
    ),
    (
        "profile.capture",
        "Frame timings per system, chunk occupancy, churn and storage recommendations.",
        NONE,
    ),
    (
        "snapshot.take",
        "Captures the world; returns the snapshot's index.",
        NONE,
    ),
    (
        "snapshot.diff",
        "The JSON diff between two snapshots, by index.",
        r#"{"type":"object","properties":{"from":{"type":"integer"},"to":{"type":"integer"}},"required":["from","to"]}"#,
    ),
    (
        "snapshot.clear",
        "Drops every snapshot this agent holds.",
        NONE,
    ),
    (
        "tx.preview",
        "Dry-runs a list of edits in a copy of the world and returns the diff; the game is untouched. Edits: set, insert, set_field, remove, spawn, spawn_template, despawn, relate, unrelate, set_resource.",
        r#"{"type":"object","properties":{"edits":{"type":"array","items":{"type":"object"}}},"required":["edits"]}"#,
    ),
    (
        "tx.commit",
        "Applies a list of edits at the next sync point, once the person approves; journaled and undoable.",
        r#"{"type":"object","properties":{"edits":{"type":"array","items":{"type":"object"}}},"required":["edits"]}"#,
    ),
    (
        "tx.undo",
        "Reverts the newest commit not yet undone, unless what it touched has changed since.",
        NONE,
    ),
    (
        "tx.journal",
        "The journal of commits, newest first; with a tx id, that commit with its diff.",
        r#"{"type":"object","properties":{"tx":{"type":"integer"}}}"#,
    ),
    (
        "time.pause",
        "Pauses play; {\"paused\": false} resumes it.",
        r#"{"type":"object","properties":{"paused":{"type":"boolean"}}}"#,
    ),
    (
        "time.step",
        "While paused, advances this many fixed steps (1 by default).",
        r#"{"type":"object","properties":{"count":{"type":"integer","minimum":1}}}"#,
    ),
];

/// An operation's description and argument schema.
pub(crate) fn describe(name: &str) -> (&'static str, &'static str) {
    TABLE
        .iter()
        .find(|(n, _, _)| *n == name)
        .map_or(("An operation of the running game.", r#"{"type":"object"}"#), |(_, d, s)| {
            (*d, *s)
        })
}
