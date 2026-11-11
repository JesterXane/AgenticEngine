//! The start document: what a game's world begins with.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds known entities, step 7"): so far it holds only
//! the list of named entities per kind, which is what numbering them needs. Initial
//! relationships, starting known sets and placement are added when the showcase village needs
//! them.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;

use crate::data::{DataError, Report, WorldSchema, join};
use crate::geography::Geography;

/// The start document.
///
/// ```json
/// { "entities": { "npc": ["ada", "bob"], "item": ["old_sword"] } }
/// ```
///
/// Each key under `entities` is a kind from the world document, and its list names that kind's
/// entities. An entity's place in its list fixes its number for the whole game, so a new name
/// goes at the end. No two entities share a name, across kinds, and none shares a region's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartState {
    /// Each kind with named entities, and their names in the document's order.
    entities: Vec<(String, Vec<String>)>,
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
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["entities"]);
            if let Some(value) = report.required("", &members, "entities")
                && let Some(kinds) = report.object("entities", value)
            {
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
                            report
                                .error(name_path, format!("\"{name}\" is already a region's name"));
                            continue;
                        }
                        if let Some(name) = report.name(name_path, item, &mut taken) {
                            names.push(name);
                        }
                    }
                    entities.push((kind.clone(), names));
                }
            }
        }
        report.finish(StartState { entities })
    }

    /// A kind's named entities, in the document's order. A kind with none, or no such kind, gives
    /// an empty list.
    pub fn entities(&self, kind: &str) -> &[String] {
        self.entities
            .iter()
            .find(|(name, _)| name == kind)
            .map_or(&[], |(_, names)| names.as_slice())
    }
}
