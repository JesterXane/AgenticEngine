//! The affordances document: what each kind of entity offers an NPC to do.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds host contract, step 9"): in Phase 0 an affordance
//! names the kind of entity that offers it, an action, how long it takes, and what it does to the
//! doer's drives and moods. Preconditions, kind properties and effects on the target's state are
//! added when the planner needs them.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;

use crate::data::{
    DataError, FeelingsSchema, KindId, MAX_DRIVES, MAX_MOODS, Report, WorldSchema, join, number,
    read_changes,
};
use crate::feelings::{Drives, Moods};

/// An affordance's id: its place in the affordances document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AffordanceId(pub u16);

/// Something an NPC can do with an entity of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Affordance {
    /// What is done, such as `eat`.
    pub action: String,
    /// The kind of entity that offers it.
    pub offered_by: KindId,
    /// How long it takes, in game seconds.
    pub seconds: f64,
    /// The change to each of the doer's drives when it is done, in the feelings document's order.
    pub drives: [f32; MAX_DRIVES],
    /// The change to each of the doer's moods when it is done.
    pub moods: [f32; MAX_MOODS],
}

impl Affordance {
    /// Applies the effects of having done it to the doer. A drive or mood component the doer
    /// doesn't have is passed as `None` and skipped. Bring the doer's feelings up to the present
    /// first, so a change isn't faded for time before it happened.
    pub fn apply(&self, drives: Option<&mut Drives>, moods: Option<&mut Moods>) {
        if let Some(drives) = drives {
            for (index, &change) in self.drives.iter().enumerate() {
                if change != 0.0 {
                    drives.add(index, change);
                }
            }
        }
        if let Some(moods) = moods {
            for (index, &change) in self.moods.iter().enumerate() {
                if change != 0.0 {
                    moods.add(index, change);
                }
            }
        }
    }
}

/// The affordances document. A resource.
///
/// ```json
/// { "affordances": [
///     { "action": "eat", "offered_by": "stall", "seconds": 300,
///       "drives": { "fed": 0.6 }, "moods": { "cheerful": 0.1 } }
/// ] }
/// ```
///
/// `drives` and `moods` are optional, and each change is from −1 to 1. One kind can't offer the
/// same action twice; two kinds may each offer an action of the same name.
#[derive(Clone, Debug, PartialEq)]
pub struct Affordances {
    list: Vec<Affordance>,
}

impl Affordances {
    /// Reads the `affordances` document against the world's kinds and the game's drives and
    /// moods, or returns every problem in it.
    pub fn parse(
        text: &str,
        world: &WorldSchema,
        feelings: &FeelingsSchema,
    ) -> Result<Affordances, Vec<DataError>> {
        let mut report = Report::new("affordances");
        let mut list = Vec::new();
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["affordances"]);
            if let Some(items) = report.array("", &members, "affordances") {
                if items.len() > usize::from(u16::MAX) {
                    report.error(
                        "affordances",
                        format!(
                            "has {} entries, and an affordance's id counts to {}",
                            items.len(),
                            u16::MAX
                        ),
                    );
                }
                // Each (kind, action) already offered, with the entry that did it.
                let mut offered: Vec<(KindId, String, usize)> = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let path = format!("affordances[{index}]");
                    let Some(affordance) =
                        read_affordance(&mut report, &path, item, world, feelings)
                    else {
                        continue;
                    };
                    let clash = offered.iter().find(|(kind, action, _)| {
                        *kind == affordance.offered_by && *action == affordance.action
                    });
                    if let Some((_, _, earlier)) = clash {
                        report.error(
                            path,
                            format!(
                                "offers \"{}\" from the same kind, which affordances[{earlier}] already does",
                                affordance.action
                            ),
                        );
                        continue;
                    }
                    offered.push((affordance.offered_by, affordance.action.clone(), index));
                    list.push(affordance);
                }
            }
        }
        report.finish(Affordances { list })
    }

    /// Every affordance, in the document's order.
    pub fn all(&self) -> &[Affordance] {
        &self.list
    }

    /// An affordance by id.
    pub fn get(&self, id: AffordanceId) -> Option<&Affordance> {
        self.list.get(usize::from(id.0))
    }

    fn with_ids(&self) -> impl Iterator<Item = (AffordanceId, &Affordance)> {
        self.list
            .iter()
            .enumerate()
            .map(|(index, affordance)| (AffordanceId(index as u16), affordance))
    }

    /// What entities of a kind offer, in the document's order.
    pub fn offered_by(&self, kind: KindId) -> impl Iterator<Item = (AffordanceId, &Affordance)> {
        self.with_ids()
            .filter(move |(_, affordance)| affordance.offered_by == kind)
    }

    /// The affordance a kind offers under an action's name.
    pub fn find(&self, kind: KindId, action: &str) -> Option<AffordanceId> {
        self.offered_by(kind)
            .find(|(_, affordance)| affordance.action == action)
            .map(|(id, _)| id)
    }

    /// The affordances that satisfy a drive: those that raise it. `drive` is its place in the
    /// feelings document.
    pub fn satisfying(&self, drive: usize) -> impl Iterator<Item = (AffordanceId, &Affordance)> {
        self.with_ids().filter(move |(_, affordance)| {
            affordance
                .drives
                .get(drive)
                .is_some_and(|&change| change > 0.0)
        })
    }
}

fn read_affordance(
    report: &mut Report,
    path: &str,
    item: &Json,
    world: &WorldSchema,
    feelings: &FeelingsSchema,
) -> Option<Affordance> {
    let entry = report.object(path, item)?;
    report.keys(
        path,
        entry,
        &["action", "offered_by", "seconds", "drives", "moods"],
    );
    let action = report.required(path, entry, "action").and_then(|value| {
        let action = value.as_str();
        match action {
            None => report.error(
                join(path, "action"),
                format!("has to be a string, and is {}", value.kind()),
            ),
            Some("") => report.error(join(path, "action"), "is empty"),
            Some(_) => {}
        }
        action.filter(|action| !action.is_empty())
    });
    let offered_by = report
        .required(path, entry, "offered_by")
        .and_then(|value| {
            let kind = value.as_str().and_then(|name| world.kind_id(name));
            if kind.is_none() {
                report.error(
                    join(path, "offered_by"),
                    format!("{} isn't a kind in the world document", value.to_text()),
                );
            }
            kind
        });
    let seconds = report.required(path, entry, "seconds").and_then(|value| {
        let seconds = number(value).filter(|&seconds| seconds >= 0.0);
        if seconds.is_none() {
            report.error(
                join(path, "seconds"),
                format!("has to be a number, 0 or more, and is {}", value.to_text()),
            );
        }
        seconds
    });
    let drives = read_changes(
        report,
        path,
        entry,
        "drives",
        "drive",
        &feelings.drive_names(),
    );
    let moods = read_changes(report, path, entry, "moods", "mood", &feelings.mood_names());
    Some(Affordance {
        action: action?.to_string(),
        offered_by: offered_by?,
        seconds: seconds?,
        drives: drives?,
        moods: moods?,
    })
}
