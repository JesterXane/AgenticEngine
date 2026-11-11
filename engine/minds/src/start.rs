//! The start document: what a game's world begins with.
//!
//! Decided Nov 10 and 11 (`DECISIONS.md`, "Living Minds known entities, step 7" and "Living Minds
//! decisions, step 10"). So far it holds:
//! - **the named entities per kind,** which is what numbering them needs;
//! - **homes:** where a named entity is usually found, which is what an NPC's hope of finding it
//!   somewhere rests on.
//!
//! Initial relationships, starting known sets and placement are added when the showcase village
//! needs them.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;

use crate::data::{DataError, Report, WorldSchema, join};
use crate::geography::{Geography, RegionId};

/// The start document.
///
/// ```json
/// {
///   "entities": { "npc": ["ada", "bob"], "stall": ["bakery"] },
///   "homes": { "bakery": "market", "ada": "mill" }
/// }
/// ```
///
/// - Each key under `entities` is a kind from the world document, and its list names that kind's
///   entities. An entity's place in its list fixes its number for the whole game, so a new name
///   goes at the end. No two entities share a name, across kinds, and none shares a region's.
/// - `homes` is optional. Each key is a named entity and its value the region it is usually found
///   in. An entity may have no home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartState {
    /// Each kind with named entities, and their names in the document's order.
    entities: Vec<(String, Vec<String>)>,
    /// Where each named entity that has a home is usually found.
    homes: Vec<(String, RegionId)>,
}

impl StartState {
    /// Reads the `start` document against the world's kinds and the geography's regions, or
    /// returns every problem in it.
    pub fn parse(
        text: &str,
        world: &WorldSchema,
        geography: &Geography,
    ) -> Result<StartState, Vec<DataError>> {
        let mut report = Report::new("start");
        let mut entities = Vec::new();
        let mut homes = Vec::new();
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["entities", "homes"]);
            if let Some(value) = report.required("", &members, "entities")
                && let Some(kinds) = report.object("entities", value)
            {
                entities = read_entities(&mut report, kinds, world, geography);
            }
            if let Some((_, value)) = members.iter().find(|(key, _)| key == "homes")
                && let Some(written) = report.object("homes", value)
            {
                homes = read_homes(&mut report, written, &entities, geography);
            }
        }
        report.finish(StartState { entities, homes })
    }

    /// A kind's named entities, in the document's order. A kind with none, or no such kind, gives
    /// an empty list.
    pub fn entities(&self, kind: &str) -> &[String] {
        self.entities
            .iter()
            .find(|(name, _)| name == kind)
            .map_or(&[], |(_, names)| names.as_slice())
    }

    /// The region a named entity is usually found in, if the document gives it one.
    pub fn home(&self, name: &str) -> Option<RegionId> {
        self.homes
            .iter()
            .find(|(entity, _)| entity == name)
            .map(|&(_, region)| region)
    }
}

/// The `entities` section: each kind's list of names.
fn read_entities(
    report: &mut Report,
    kinds: &[(String, Json)],
    world: &WorldSchema,
    geography: &Geography,
) -> Vec<(String, Vec<String>)> {
    let mut entities = Vec::new();
    let mut taken = Vec::new();
    for (index, (kind, list)) in kinds.iter().enumerate() {
        let path = join("entities", kind);
        if kinds[..index].iter().any(|(earlier, _)| earlier == kind) {
            report.error(path, "is written twice");
            continue;
        }
        let Some(schema) = world.kind(kind) else {
            report.error(path, "isn't a kind in the world document");
            continue;
        };
        let Some(items) = list.as_array() else {
            report.error(
                path,
                format!("has to be an array of names, and is {}", list.kind()),
            );
            continue;
        };
        if items.len() as u64 > u64::from(schema.max) {
            report.error(
                path.clone(),
                format!(
                    "lists {}, and the world document allows at most {} of this kind",
                    items.len(),
                    schema.max
                ),
            );
        }
        let mut names = Vec::new();
        for (place, item) in items.iter().enumerate() {
            let name_path = format!("{path}[{place}]");
            if let Some(name) = item.as_str()
                && geography.region(name).is_some()
            {
                report.error(name_path, format!("\"{name}\" is already a region's name"));
                continue;
            }
            if let Some(name) = report.name(name_path, item, &mut taken) {
                names.push(name);
            }
        }
        entities.push((kind.clone(), names));
    }
    entities
}

/// The `homes` section: a region for each named entity that has one.
fn read_homes(
    report: &mut Report,
    written: &[(String, Json)],
    entities: &[(String, Vec<String>)],
    geography: &Geography,
) -> Vec<(String, RegionId)> {
    let mut homes = Vec::new();
    for (index, (entity, value)) in written.iter().enumerate() {
        let path = join("homes", entity);
        if written[..index]
            .iter()
            .any(|(earlier, _)| earlier == entity)
        {
            report.error(path, "is written twice");
            continue;
        }
        let named = entities
            .iter()
            .any(|(_, names)| names.iter().any(|name| name == entity));
        if !named {
            report.error(path, "isn't a named entity in this document");
            continue;
        }
        match value.as_str().and_then(|name| geography.region(name)) {
            Some(region) => homes.push((entity.clone(), region)),
            None => report.error(
                path,
                format!(
                    "{} isn't a region in the geography document",
                    value.to_text()
                ),
            ),
        }
    }
    homes
}
