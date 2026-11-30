//! The affordances document: what each kind of entity offers an NPC to do.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds host contract, step 9"): in Phase 0 an affordance
//! names the kind of entity that offers it, an action, how long it takes, and what it does to the
//! doer's drives and moods. Preconditions, kind properties and effects on the target's state are
//! added when the planner needs them.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;

use crate::choice::Knowledge;
use crate::data::{
    DataError, FeelingsSchema, KindId, MAX_DRIVES, MAX_MOODS, MAX_TRAITS, Report, WorldSchema,
    join, member, number, read_named,
};
use crate::events::{EventKindId, EventKinds};
use crate::feelings::{Drives, Moods, Traits};
use crate::habits::HabitSettings;
use crate::relationships::Regard;
use crate::senses::Shown;
use crate::sleep::SleepRules;

/// An affordance's id: its place in the affordances document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AffordanceId(pub u16);

/// An event kind an affordance names. [`Affordances::parse`] reads the name, and
/// [`Affordances::link`] finds the kind in the events document; until then `kind` is nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// The name the affordances document gives.
    pub name: String,
    /// The event kind of that name, once linked.
    pub kind: Option<EventKindId>,
}

/// How an act is seen by those who are there and not in it (decided Nov 14, `DECISIONS.md`,
/// "organic events, build 4"). The affordance's `seen` section:
///
/// ```json
/// "seen": { "as": "saw_quarrel", "regard": { "trust": -0.04, "affection": -0.04 },
///           "sides": 2,
///           "excused_by": { "needs": { "fed": 0.4, "rested": 0.4 },
///                           "moods": { "afraid": 0.4 }, "most": 0.8 } }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Sight {
    /// The event kind a witness takes its mood, its feeling about the place and its memory
    /// from. The memory names the doer.
    pub kind: Option<Named>,
    /// A second event kind, whose memory names the one it was done to: `as_to` in the
    /// document (decided Nov 14, `DECISIONS.md`, "organic events, build 5").
    pub kind_to: Option<Named>,
    /// The change to a witness's regard for the doer.
    pub regard: Regard,
    /// How much more a witness takes it for being fond of the one it was done to: the change
    /// in regard is multiplied by 1 + `sides` × the witness's affection for them.
    pub sides: f32,
    /// What excuses the doer: each of its needs, by how unmet it visibly is.
    pub excused_needs: [f32; MAX_DRIVES],
    /// And each of its moods, by how strongly it visibly feels it.
    pub excused_moods: [f32; MAX_MOODS],
    /// The most of the change in regard that can be excused, from 0, none, to 1, all of it.
    pub excused_most: f32,
}

impl Sight {
    /// The share of the change in regard that witnesses excuse a doer with these drives and
    /// moods: each listed need × how unmet it is, and each listed mood × its level, added up,
    /// and no more than `excused_most`.
    pub fn excused(&self, drives: Option<&Drives>, moods: Option<&Moods>) -> f32 {
        let needs: f32 = drives.map_or(0.0, |drives| {
            self.excused_needs
                .iter()
                .zip(drives.values())
                .map(|(weight, level)| weight * (1.0 - level))
                .sum()
        });
        let moods: f32 = moods.map_or(0.0, |moods| {
            self.excused_moods
                .iter()
                .zip(moods.values())
                .map(|(weight, level)| weight * level)
                .sum()
        });
        (needs + moods).clamp(0.0, self.excused_most.max(0.0))
    }
}

/// How doing what others are doing draws a villager (decided Nov 14, `DECISIONS.md`, "organic
/// events, build 7"): an affordance's `joining` section, and the decisions document's
/// `joining_leaving`.
///
/// ```json
/// "joining": { "pull": 1.0, "point": 0.5, "traits": { "bold": -0.4 } }
/// ```
///
/// A villager has its own point, the share of the others awake in its place who have to be
/// doing the thing before it is drawn at all: `point` moved by each of its traits. Past that
/// point the pull grows with how far past.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joining {
    /// The pull for each whole share past the villager's point.
    pub pull: f32,
    /// The point of a villager with none of the traits named, from 0 to 1.
    pub point: f32,
    /// What each trait adds to the point, by how much of the trait the villager has.
    pub traits: [f32; MAX_TRAITS],
}

impl Joining {
    /// A villager's own point: `point` plus each trait's weight × its level, kept from 0, where
    /// one other doing it is enough, to 1, where not even everyone is.
    pub fn point_of(&self, traits: Option<&Traits>) -> f32 {
        let moved: f32 = traits.map_or(0.0, |traits| {
            self.traits
                .iter()
                .zip(traits.values())
                .map(|(weight, level)| weight * level)
                .sum()
        });
        (self.point + moved).clamp(0.0, 1.0)
    }

    /// What is added to the score when this `share` of the others are doing it: `pull` × how
    /// far the share is past the villager's point, and nothing at or below it.
    pub fn pull_at(&self, share: f32, traits: Option<&Traits>) -> f32 {
        self.pull * (share - self.point_of(traits)).max(0.0)
    }
}

/// Reads a `joining` section, reporting every problem in it. Without `trait_names` the section
/// can name no traits.
pub(crate) fn read_joining(
    report: &mut Report,
    path: &str,
    value: &Json,
    trait_names: Option<&[&str]>,
) -> Option<Joining> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["pull", "point", "traits"]);
    let pull = report.required(path, written, "pull").and_then(|value| {
        let pull = number(value).filter(|pull| pull.is_finite());
        if pull.is_none() {
            report.error(
                join(path, "pull"),
                format!("has to be a number, and is {}", value.to_text()),
            );
        }
        pull.map(|pull| pull as f32)
    });
    let point = report.required(path, written, "point").and_then(|value| {
        let point = number(value).filter(|point| (0.0..=1.0).contains(point));
        if point.is_none() {
            report.error(
                join(path, "point"),
                format!("has to be a number from 0 to 1, and is {}", value.to_text()),
            );
        }
        point.map(|point| point as f32)
    });
    let traits = match (trait_names, member(written, "traits")) {
        (Some(names), _) => read_named(report, path, written, "traits", "trait", names, None),
        (None, None) => Some([0.0; MAX_TRAITS]),
        (None, Some(_)) => {
            report.error(
                join(path, "traits"),
                "names traits, which the feelings document holds: read this document with it",
            );
            None
        }
    };
    Some(Joining {
        pull: pull?,
        point: point?,
        traits: traits?,
    })
}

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
    /// The further change to each of the doer's drives when it is done standing indoors
    /// (`"drives_indoors"`; map build 8, decided Nov 16, "Hearths, and shutting from inside").
    pub drives_indoors: [f32; MAX_DRIVES],
    /// The change to each of the doer's moods when it is done.
    pub moods: [f32; MAX_MOODS],
    /// The change to each drive of the one it is done to (decided Nov 14, `DECISIONS.md`,
    /// "organic events, build 2").
    pub to_them_drives: [f32; MAX_DRIVES],
    /// The change to each mood of the one it is done to.
    pub to_them_moods: [f32; MAX_MOODS],
    /// The change to how the doer regards the one it is done to.
    pub regard_mine: Regard,
    /// The change to how the one it is done to regards the doer.
    pub regard_theirs: Regard,
    /// What the doer remembers it as: an event kind, whose salience is how strong the memory
    /// is and whose place feeling how it felt (decided Nov 14, `DECISIONS.md`, "organic events,
    /// build 3"). The memory names the one it was done to.
    pub remember_mine: Option<Named>,
    /// What the one it is done to remembers it as. The memory names the doer.
    pub remember_theirs: Option<Named>,
    /// The memories of each other, by event kind, that it clears from both of the two.
    pub eases: Vec<Named>,
    /// The memories of the one it is done to, by event kind, one of which the doer has to hold
    /// for the act to be possible at all: `requires.memories` in the document (decided Nov 14,
    /// `DECISIONS.md`, "organic events, build 10"). Empty for an act that requires nothing.
    pub requires: Vec<Named>,
    /// Whether the one it is done to stays to hear it: `holds` in the document (decided Nov 15,
    /// `DECISIONS.md`, "acts on someone leaving"). While it is being done to someone, they do
    /// not set off, and if they are already walking they stop until it is done
    /// ([`hold`](crate::decisions::hold)). Only an act that reaches the other can hold them.
    pub holds: bool,
    /// For an act on a door: `Some(true)` if done it opens the door, `Some(false)` if it closes
    /// it (`"door": "open"` or `"close"`; decided Nov 15, `DECISIONS.md`, "what opens and shuts a
    /// door"). It is on offer only at a door it would change.
    pub door: Option<bool>,
    /// How it is seen by those who are there and not in it, if it is.
    pub seen: Option<Sight>,
    /// How seeing others do it draws a villager to do it too, if it does.
    pub joining: Option<Joining>,
    /// For the act of sleeping (`"sleep": { "pull": 3 }`, routines build 4): its pull past the
    /// mark. Such an act lasts until the sleeper wakes, and is chosen only as
    /// [`sleep`](crate::sleep) says.
    pub sleep: Option<f32>,
    /// For an act of planning a gathering (routines build 8a, "An act it chooses"): the kind it
    /// plans, and when the host makes it private. Offered by `decide` alone, to the planner
    /// itself, while planning is open.
    pub gathering: Option<Planning>,
    /// For an act done while a gathering runs where the doer is, such as keeping a stall at a
    /// market (routines build 8b, "An act at the market"): offered by `decide` alone, to the doer
    /// itself.
    pub during: Option<During>,
    /// For an act on someone possible only while they are doing an act (routines build 8b,
    /// buying from one keeping a stall): that act, as the first affordance with its action.
    pub while_they: Option<AffordanceId>,
    /// The kinds of mind that do it (Nov 30, "The class says what it has"); empty, any kind
    /// that has every drive it serves.
    pub by: Vec<KindId>,
    /// How much of its target's stock it takes (Nov 30, "A stock that regrows"); 0 for none.
    /// It is possible only while the target holds that much.
    pub takes: u32,
    /// The action `while_they` names, until [`Affordances::parse`] finds it.
    pub(crate) while_they_action: Option<String>,
    /// What doing it is counted as, for joining: the first affordance in the document with
    /// this action, whichever kind offers it. So work at the field and work at the forge are
    /// one act.
    pub counted_as: AffordanceId,
    /// The pull of each kind of memory the doer holds about the target, multiplied by how
    /// strong the memory now is: `appeal.memories` in the document.
    pub appeal_memories: Vec<(Named, f32)>,
    /// The pull of each kind of memory the doer holds about anyone at all, multiplied by how
    /// strong it now is: `appeal.any_memories` in the document.
    pub appeal_any_memories: Vec<(Named, f32)>,
    /// What pulls an NPC toward doing it, beyond what it does for unmet drives.
    pub appeal: Appeal,
}

/// An affordance's `during` section (routines build 8b): `{ "kind": "market", "host": 1.0 }`.
/// The act is offered only while a gathering of `kind` runs where the doer is, and `host` is
/// added to its score for the gathering's host (0 if left out).
#[derive(Clone, Debug, PartialEq)]
pub struct During {
    /// The kind, by name.
    pub kind_name: String,
    /// The kind, by its place among the gatherings' kinds, once found.
    pub kind: Option<usize>,
    /// What being the host adds to its score.
    pub host: f32,
}

/// An affordance's `gathering` section: the act of planning one (routines build 8a).
///
/// ```json
/// "gathering": { "kind": "celebration",
///                "private": { "base": -0.3, "moods": { "private": 1 }, "traits": { "sociable": -1 } } }
/// ```
///
/// `kind` names a kind of the events document's `gatherings` section and is required. The
/// host makes it private when `private`'s base plus each of its moods and traits times its
/// weight comes to more than 0 ("The host chooses"); with no `private`, it is public.
#[derive(Clone, Debug, PartialEq)]
pub struct Planning {
    /// The kind it plans, by name.
    pub kind_name: String,
    /// The kind, by its place among the gatherings' kinds, once found
    /// ([`Affordances::link`]).
    pub kind: Option<usize>,
    /// When the host makes it private.
    pub private: Leaning,
}

/// A lean one way, from a mind's state: `base` plus each mood and trait times its weight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leaning {
    pub base: f32,
    pub moods: [f32; MAX_MOODS],
    pub traits: [f32; MAX_TRAITS],
}

impl Leaning {
    /// How far a mind with these moods and traits leans.
    pub fn of(&self, moods: Option<&Moods>, traits: Option<&Traits>) -> f32 {
        let dot = |weights: &[f32], values: &[f32]| -> f32 {
            weights.iter().zip(values).map(|(w, v)| w * v).sum()
        };
        self.base
            + moods.map_or(0.0, |moods| dot(&self.moods, moods.values()))
            + traits.map_or(0.0, |traits| dot(&self.traits, traits.values()))
    }
}

/// What pulls an NPC toward an affordance, or away from it: the reference mind's weights. Each is
/// multiplied by the thing it names and added to the affordance's score. The default pulls
/// neither way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Appeal {
    /// A constant pull, whatever the NPC's state.
    pub base: f32,
    /// The pull of each of the doer's moods, in the feelings document's order.
    pub moods: [f32; MAX_MOODS],
    /// The pull of each of the doer's traits.
    pub traits: [f32; MAX_TRAITS],
    /// The pull of the doer's trust in the target.
    pub trust: f32,
    /// The pull of the doer's affection for the target.
    pub affection: f32,
    /// The pull of the doer's fear of the target.
    pub fear: f32,
    /// The pull of each mood the doer sees in the target, multiplied by how strongly the target
    /// feels it (decided Nov 13: anyone in the same region can tell another's moods).
    pub their_moods: [f32; MAX_MOODS],
    /// The pull of each need the doer sees unmet in the target, multiplied by how unmet it is:
    /// 1 less the drive's level.
    pub their_needs: [f32; MAX_DRIVES],
    /// The pull of each of the doer's own needs, multiplied by how unmet it is, whatever the
    /// affordance does for that need: being out of sorts.
    pub needs: [f32; MAX_DRIVES],
    /// The pull of each drive the doer sees better met in the target than in itself, multiplied
    /// by how far the target's level is above its own: envy.
    pub they_exceed_drives: [f32; MAX_DRIVES],
    /// The same for each mood the target feels more strongly than the doer.
    pub they_exceed_moods: [f32; MAX_MOODS],
}

impl Affordance {
    /// Applies what it gives a doer standing indoors (`drives_indoors`), scaled as
    /// [`apply_to`](Affordance::apply_to) scales what it restores.
    pub fn apply_indoors(&self, drives: Option<&mut Drives>, satisfaction: f32) {
        change(
            &self.drives_indoors,
            &[0.0; MAX_MOODS],
            drives,
            None,
            satisfaction,
            1.0,
        );
    }

    /// Applies the effects of having done it to the doer. A drive or mood component the doer
    /// doesn't have is passed as `None` and skipped. Bring the doer's feelings up to the present
    /// first, so a change isn't faded for time before it happened.
    pub fn apply(&self, drives: Option<&mut Drives>, moods: Option<&mut Moods>) {
        self.apply_to(drives, moods, 1.0, 1.0);
    }

    /// Applies its effects to a doer whose temperament scales them: what it restores of a drive
    /// is multiplied by `satisfaction` (what it costs a drive is not), and every change to a
    /// mood by `action_mood`.
    pub fn apply_to(
        &self,
        drives: Option<&mut Drives>,
        moods: Option<&mut Moods>,
        satisfaction: f32,
        action_mood: f32,
    ) {
        change(
            &self.drives,
            &self.moods,
            drives,
            moods,
            satisfaction,
            action_mood,
        );
    }

    /// Applies what it does to the one it is done to, scaled by that NPC's temperament as its
    /// own actions are.
    pub fn apply_to_them(
        &self,
        drives: Option<&mut Drives>,
        moods: Option<&mut Moods>,
        satisfaction: f32,
        action_mood: f32,
    ) {
        change(
            &self.to_them_drives,
            &self.to_them_moods,
            drives,
            moods,
            satisfaction,
            action_mood,
        );
    }

    /// Whether it changes the one it is done to, or how either of the two regards the other.
    /// Such an act is landed by [`land_acts`](crate::decisions::land_acts), not by `act`.
    pub fn reaches_other(&self) -> bool {
        self.to_them_drives.iter().any(|&change| change != 0.0)
            || self.to_them_moods.iter().any(|&change| change != 0.0)
            || self.regard_mine != Regard::default()
            || self.regard_theirs != Regard::default()
            || self.remember_mine.is_some()
            || self.remember_theirs.is_some()
            || !self.eases.is_empty()
            || self.seen.is_some()
            || self.door.is_some()
    }
}

/// Adds drive and mood changes to an NPC: what restores a drive is multiplied by `satisfaction`
/// (what it costs a drive is not), and every change to a mood by `action_mood`.
fn change(
    drive_changes: &[f32; MAX_DRIVES],
    mood_changes: &[f32; MAX_MOODS],
    drives: Option<&mut Drives>,
    moods: Option<&mut Moods>,
    satisfaction: f32,
    action_mood: f32,
) {
    if let Some(drives) = drives {
        for (index, &change) in drive_changes.iter().enumerate() {
            if change > 0.0 {
                drives.add(index, change * satisfaction);
            } else if change != 0.0 {
                drives.add(index, change);
            }
        }
    }
    if let Some(moods) = moods {
        for (index, &change) in mood_changes.iter().enumerate() {
            if change != 0.0 {
                moods.add(index, change * action_mood);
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
    envy: Option<Envy>,
    /// What the act of sleeping goes by: the feelings document's `sleep` section and the
    /// world's day (routines build 4).
    sleep_rules: SleepRules,
    /// How habits form, fade and pull, read with the feelings document (routines builds 6 and 7).
    habit_rules: Option<HabitSettings>,
}

/// What seeing someone better off costs an NPC, each time it chooses what to do (decided Nov
/// 14, `DECISIONS.md`, "organic events, build 3: envy's cost"). The affordances document's
/// optional `envy` section:
///
/// ```json
/// "envy": { "mood": "cheerful", "cost": 0.05,
///           "drives": { "fed": 1, "rested": 1 }, "moods": { "cheerful": 1 } }
/// ```
///
/// The NPC loses `cost` × its gap to the one it sees most better off from the mood named.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Envy {
    /// The mood that is lost, by its place in the feelings document.
    pub mood: usize,
    /// How much of it is lost for a gap of 1. 0 or more.
    pub cost: f32,
    /// What counts toward the gap, and how much: each drive the other has better met.
    pub drives: [f32; MAX_DRIVES],
    /// And each mood the other feels more strongly.
    pub moods: [f32; MAX_MOODS],
}

impl Envy {
    /// How much better off `theirs` is than an NPC with these drives and moods: for each drive
    /// and mood listed, its weight × how far the other's level is above the NPC's own, where it
    /// is. A part the NPC lacks has nothing to compare.
    pub fn gap(&self, drives: Option<&Drives>, moods: Option<&Moods>, theirs: &Shown) -> f32 {
        let above = |weights: &[f32], theirs: &[f32], mine: &[f32]| -> f32 {
            weights
                .iter()
                .zip(theirs.iter().zip(mine))
                .map(|(weight, (theirs, mine))| weight * (theirs - mine).max(0.0))
                .sum()
        };
        drives.map_or(0.0, |drives| {
            above(&self.drives, &theirs.drives, drives.values())
        }) + moods.map_or(0.0, |moods| {
            above(&self.moods, &theirs.moods, moods.values())
        })
    }
}

impl Affordance {
    /// Whether a doer who knows this of the one it would be done to can do it at all: always,
    /// for an act that requires nothing, and otherwise only while it holds one of the memories
    /// the act requires, of that one, not faded to nothing.
    /// Whether a mind of `kind`, lacking what `lacks` says, may do it at all (Nov 30): a kind it
    /// names, or, naming none, a mind that has every drive it serves.
    pub fn open_to(&self, kind: Option<KindId>, lacks: Option<&crate::kinds::Lacks>) -> bool {
        if !self.by.is_empty() {
            return kind.is_some_and(|kind| self.by.contains(&kind));
        }
        lacks.is_none_or(|lacks| {
            self.drives
                .iter()
                .zip(lacks.drives)
                .all(|(change, lacked)| *change == 0.0 || !lacked)
        })
    }

    pub fn possible(&self, known: &Knowledge) -> bool {
        // Sleep is offered by `decide` alone, at the sleeper's own bed (routines build 4), and
        // planning a gathering, to the planner itself (routines build 8a).
        if self.sleep.is_some() || self.gathering.is_some() || self.during.is_some() {
            return false;
        }
        // Taking from a stock only while the target holds that much (Nov 30).
        if self.takes > 0
            && known
                .target_stock
                .is_none_or(|left| left + 1.0e-6 < self.takes as f32)
        {
            return false;
        }
        // Done to someone only while they are doing an act (routines build 8b).
        if let Some(wanted) = self.while_they
            && known.target_doing != Some(wanted)
        {
            return false;
        }
        // An act on a door only where it would change it: opening a closed one, closing an open
        // one.
        if let Some(opens) = self.door
            && known.door_open != Some(!opens)
        {
            return false;
        }
        self.requires.is_empty()
            || self.requires.iter().any(|named| {
                named.kind.is_some_and(|kind| {
                    known
                        .memories
                        .iter()
                        .any(|&(what, strength)| what == kind && strength > 0.0)
                })
            })
    }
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
        let mut envy = None;
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["affordances", "envy"]);
            if let Some(value) = member(&members, "envy") {
                envy = read_envy(&mut report, value, feelings);
            }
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
                    let Some(mut affordance) =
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
                    // An act is counted as the first affordance with its action.
                    let first = list
                        .iter()
                        .position(|earlier: &Affordance| earlier.action == affordance.action)
                        .unwrap_or(list.len());
                    affordance.counted_as = AffordanceId(first as u16);
                    list.push(affordance);
                }
                // An act done while another is being done names it by action (routines build
                // 8b): the first affordance with that action, once all are read.
                for index in 0..list.len() {
                    let Some(action) = list[index].while_they_action.clone() else {
                        continue;
                    };
                    match list.iter().position(|other| other.action == action) {
                        Some(found) => list[index].while_they = Some(AffordanceId(found as u16)),
                        None => report.error(
                            format!("affordances[{index}].while_they"),
                            format!("no affordance does `{action}`"),
                        ),
                    }
                }
            }
        }
        let sleep_rules = SleepRules {
            settings: feelings.sleep(),
            day: world.day(),
        };
        report.finish(Affordances {
            list,
            envy,
            sleep_rules,
            habit_rules: feelings.habits(),
        })
    }

    /// How habits form, fade and pull, if the feelings document keeps habits (routines builds 6
    /// and 7).
    pub fn habit_rules(&self) -> Option<HabitSettings> {
        self.habit_rules
    }

    /// What the act of sleeping goes by: how pressure builds and drains, and the day, for the
    /// sun (routines build 4).
    pub fn sleep_rules(&self) -> &SleepRules {
        &self.sleep_rules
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
    /// Finds every event kind the affordances name, in `remember` and `eases`, or returns every
    /// name the events document doesn't have. A game calls it once the events document is read;
    /// [`Loaded::parse`](crate::setup::Loaded::parse) does. Until then an act lays down no
    /// memory and clears none.
    pub fn link(&mut self, kinds: &EventKinds) -> Result<(), Vec<DataError>> {
        let mut errors = Vec::new();
        for (index, affordance) in self.list.iter_mut().enumerate() {
            let path = format!("affordances[{index}]");
            let mut find = |named: &mut Named, at: String| {
                named.kind = kinds.kind(&named.name);
                if named.kind.is_none() {
                    errors.push(DataError {
                        document: "affordances",
                        path: at,
                        message: format!("no event kind is named `{}`", named.name),
                    });
                }
            };
            if let Some(named) = &mut affordance.remember_mine {
                find(named, format!("{path}.remember.mine"));
            }
            if let Some(named) = &mut affordance.remember_theirs {
                find(named, format!("{path}.remember.theirs"));
            }
            for (eased, named) in affordance.eases.iter_mut().enumerate() {
                find(named, format!("{path}.eases[{eased}]"));
            }
            for (required, named) in affordance.requires.iter_mut().enumerate() {
                find(named, format!("{path}.requires.memories[{required}]"));
            }
            if let Some(named) = affordance.seen.as_mut().and_then(|seen| seen.kind.as_mut()) {
                find(named, format!("{path}.seen.as"));
            }
            if let Some(named) = affordance
                .seen
                .as_mut()
                .and_then(|seen| seen.kind_to.as_mut())
            {
                find(named, format!("{path}.seen.as_to"));
            }
            for (named, _) in &mut affordance.appeal_any_memories {
                let at = format!("{path}.appeal.any_memories.{}", named.name);
                find(named, at);
            }
            for (named, _) in &mut affordance.appeal_memories {
                let at = format!("{path}.appeal.memories.{}", named.name);
                find(named, at);
            }
            // The kind of gathering an act done during one goes with (routines build 8b).
            if let Some(during) = &mut affordance.during {
                let at = format!("{path}.during");
                match kinds.gatherings() {
                    None => errors.push(DataError {
                        document: "affordances",
                        path: at,
                        message: "needs the events document's gatherings section".into(),
                    }),
                    Some(gatherings) => {
                        during.kind = gatherings
                            .kinds
                            .iter()
                            .position(|kind| kind.name == during.kind_name);
                        if during.kind.is_none() {
                            errors.push(DataError {
                                document: "affordances",
                                path: format!("{at}.kind"),
                                message: format!(
                                    "no kind of gathering is named `{}`",
                                    during.kind_name
                                ),
                            });
                        }
                    }
                }
            }
            // The kind of gathering an act of planning plans (routines build 8a).
            if let Some(planning) = &mut affordance.gathering {
                let at = format!("{path}.gathering");
                match kinds.gatherings() {
                    None => errors.push(DataError {
                        document: "affordances",
                        path: at,
                        message: "needs the events document's gatherings section".into(),
                    }),
                    Some(gatherings) => {
                        planning.kind = gatherings
                            .kinds
                            .iter()
                            .position(|kind| kind.name == planning.kind_name);
                        if planning.kind.is_none() {
                            errors.push(DataError {
                                document: "affordances",
                                path: format!("{at}.kind"),
                                message: format!(
                                    "no kind of gathering is named `{}`",
                                    planning.kind_name
                                ),
                            });
                        }
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// What seeing someone better off costs an NPC, if the document says.
    pub fn envy(&self) -> Option<&Envy> {
        self.envy.as_ref()
    }

    /// Whether any affordance's appeal reads the one it is done to, or the document has envy,
    /// so a chooser needs to know what others show.
    pub fn reads_others(&self) -> bool {
        self.envy.is_some()
            || self.list.iter().any(|affordance| {
                let appeal = &affordance.appeal;
                appeal.their_moods.iter().any(|&pull| pull != 0.0)
                    || appeal.their_needs.iter().any(|&pull| pull != 0.0)
                    || appeal.they_exceed_drives.iter().any(|&pull| pull != 0.0)
                    || appeal.they_exceed_moods.iter().any(|&pull| pull != 0.0)
            })
    }

    /// Whether any affordance holds the one it is done to, so that [`hold`](crate::decisions::hold)
    /// has anything to do.
    pub fn holds(&self) -> bool {
        self.list.iter().any(|affordance| affordance.holds)
    }

    /// The acts done while a gathering runs (routines build 8b), each with its id.
    pub fn during_acts(&self) -> impl Iterator<Item = (AffordanceId, &Affordance)> {
        self.list
            .iter()
            .enumerate()
            .filter(|(_, affordance)| affordance.during.is_some())
            .map(|(index, affordance)| (AffordanceId(index as u16), affordance))
    }

    /// The acts of planning a gathering (routines build 8a), each with its id.
    pub fn plan_acts(&self) -> impl Iterator<Item = (AffordanceId, &Affordance)> {
        self.list
            .iter()
            .enumerate()
            .filter(|(_, affordance)| affordance.gathering.is_some())
            .map(|(index, affordance)| (AffordanceId(index as u16), affordance))
    }

    /// The act of sleeping: the first affordance with a `sleep` section, if any has one.
    pub fn sleep_act(&self) -> Option<AffordanceId> {
        self.list
            .iter()
            .position(|affordance| affordance.sleep.is_some())
            .map(|index| AffordanceId(index as u16))
    }

    /// Whether any affordance can be joined, so that what others are doing has to be counted.
    pub fn reads_doings(&self) -> bool {
        self.list
            .iter()
            .any(|affordance| affordance.joining.is_some() || affordance.while_they.is_some())
    }

    /// Whether any affordance's appeal reads the doer's memories of the one it is done to.
    pub fn reads_memories(&self) -> bool {
        self.list.iter().any(|affordance| {
            !affordance.appeal_memories.is_empty()
                || !affordance.appeal_any_memories.is_empty()
                || !affordance.requires.is_empty()
        })
    }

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
        &[
            "action",
            "offered_by",
            "seconds",
            "drives",
            "drives_indoors",
            "moods",
            "to_them",
            "regard",
            "remember",
            "eases",
            "requires",
            "holds",
            "door",
            "seen",
            "joining",
            "appeal",
            "sleep",
            "gathering",
            "during",
            "while_they",
            "by",
            "takes",
        ],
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
    let during = match member(entry, "during") {
        None => Some(None),
        Some(value) => read_during(report, &join(path, "during"), value).map(Some),
    };
    let while_they_action = match member(entry, "while_they") {
        None => Some(None),
        Some(value) => {
            let action = value.as_str().filter(|action| !action.is_empty());
            if action.is_none() {
                report.error(
                    join(path, "while_they"),
                    format!("has to be an action's name, and is {}", value.to_text()),
                );
            }
            action.map(|action| Some(action.to_string()))
        }
    };
    let gathering = match member(entry, "gathering") {
        None => Some(None),
        Some(value) => read_planning(report, &join(path, "gathering"), value, feelings).map(Some),
    };
    let sleep = match member(entry, "sleep") {
        None => Some(None),
        Some(value) => read_sleep_act(report, &join(path, "sleep"), value, feelings).map(Some),
    };
    // A sleep lasts until the sleeper wakes, so it says no seconds.
    let seconds = if member(entry, "sleep").is_some() {
        if member(entry, "seconds").is_some() {
            report.error(
                join(path, "seconds"),
                "is not for an act of sleeping, which lasts until the sleeper wakes",
            );
            None
        } else {
            Some(0.0)
        }
    } else {
        report.required(path, entry, "seconds").and_then(|value| {
            let seconds = number(value).filter(|&seconds| seconds >= 0.0);
            if seconds.is_none() {
                report.error(
                    join(path, "seconds"),
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            seconds
        })
    };
    let unit = Some((-1.0, 1.0));
    let drives = read_named(
        report,
        path,
        entry,
        "drives",
        "drive",
        &feelings.drive_names(),
        unit,
    );
    let drives_indoors = read_named(
        report,
        path,
        entry,
        "drives_indoors",
        "drive",
        &feelings.drive_names(),
        unit,
    );
    let moods = read_named(
        report,
        path,
        entry,
        "moods",
        "mood",
        &feelings.mood_names(),
        unit,
    );
    let to_them = match member(entry, "to_them") {
        None => Some(([0.0; MAX_DRIVES], [0.0; MAX_MOODS])),
        Some(value) => read_to_them(report, &join(path, "to_them"), value, feelings),
    };
    let regard = match member(entry, "regard") {
        None => Some((Regard::default(), Regard::default())),
        Some(value) => read_regard(report, &join(path, "regard"), value),
    };
    let remember = match member(entry, "remember") {
        None => Some((None, None)),
        Some(value) => read_remember(report, &join(path, "remember"), value),
    };
    let requires = match member(entry, "requires") {
        None => Some(Vec::new()),
        Some(value) => read_requires(report, &join(path, "requires"), value),
    };
    let eases = match member(entry, "eases") {
        None => Some(Vec::new()),
        Some(value) => read_eases(report, &join(path, "eases"), value),
    };
    let holds = match member(entry, "holds") {
        None => Some(false),
        Some(value) => {
            let flag = value.as_bool();
            if flag.is_none() {
                report.error(
                    join(path, "holds"),
                    format!("has to be true or false, and is {}", value.to_text()),
                );
            }
            flag
        }
    };
    let takes = match member(entry, "takes") {
        None => Some(0),
        Some(value) => {
            let given = number(value)
                .filter(|units| {
                    units.fract() == 0.0 && *units >= 1.0 && *units <= f64::from(u32::MAX)
                })
                .map(|units| units as u32);
            if given.is_none() {
                report.error(
                    join(path, "takes"),
                    format!(
                        "has to be a whole number, 1 or more, and is {}",
                        value.to_text()
                    ),
                );
            }
            given
        }
    };
    let by = match member(entry, "by") {
        None => Some(Vec::new()),
        Some(value) => match value.as_array() {
            None => {
                report.error(
                    join(path, "by"),
                    format!("has to be an array of kinds, and is {}", value.kind()),
                );
                None
            }
            Some(items) => {
                let mut kinds = Vec::new();
                let mut good = true;
                for (index, item) in items.iter().enumerate() {
                    match item.as_str().and_then(|name| world.kind_id(name)) {
                        Some(kind) => kinds.push(kind),
                        None => {
                            report.error(
                                format!("{path}.by[{index}]"),
                                format!("{} isn't a kind in the world document", item.to_text()),
                            );
                            good = false;
                        }
                    }
                }
                good.then_some(kinds)
            }
        },
    };
    let door = match member(entry, "door") {
        None => Some(None),
        Some(value) => match value.as_str() {
            Some("open") => Some(Some(true)),
            Some("close") => Some(Some(false)),
            _ => {
                report.error(
                    join(path, "door"),
                    format!(
                        "has to be \"open\" or \"close\", and is {}",
                        value.to_text()
                    ),
                );
                None
            }
        },
    };
    let seen = match member(entry, "seen") {
        None => Some(None),
        Some(value) => read_sight(report, &join(path, "seen"), value, feelings).map(Some),
    };
    let joining = match member(entry, "joining") {
        None => Some(None),
        Some(value) => read_joining(
            report,
            &join(path, "joining"),
            value,
            Some(&feelings.trait_names()),
        )
        .map(Some),
    };
    let appeal = read_appeal(report, path, entry, feelings);
    let appeal_memories = read_appeal_memories(report, path, entry, "memories");
    let appeal_any_memories = read_appeal_memories(report, path, entry, "any_memories");
    let (to_them_drives, to_them_moods) = to_them?;
    let (regard_mine, regard_theirs) = regard?;
    let (remember_mine, remember_theirs) = remember?;
    let affordance = Affordance {
        action: action?.to_string(),
        offered_by: offered_by?,
        seconds: seconds?,
        drives: drives?,
        drives_indoors: drives_indoors?,
        moods: moods?,
        to_them_drives,
        to_them_moods,
        regard_mine,
        regard_theirs,
        remember_mine,
        remember_theirs,
        eases: eases?,
        requires: requires?,
        holds: holds?,
        door: door?,
        seen: seen?,
        joining: joining?,
        sleep: sleep?,
        gathering: gathering?,
        during: during?,
        while_they: None,
        by: by?,
        takes: takes?,
        while_they_action: while_they_action?,
        // `Affordances::parse` finds it, once it has the affordances before this one.
        counted_as: AffordanceId(0),
        appeal_memories: appeal_memories?,
        appeal_any_memories: appeal_any_memories?,
        appeal: appeal?,
    };
    if affordance.holds && !affordance.reaches_other() {
        report.error(
            join(path, "holds"),
            "is for an act that reaches the one it is done to, and this one reaches nobody",
        );
        return None;
    }
    Some(affordance)
}

/// An affordance's `during` section (routines build 8b). The kind is found by
/// [`Affordances::link`], with the events document.
fn read_during(report: &mut Report, path: &str, value: &Json) -> Option<During> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["kind", "host"]);
    let kind_name = report.required(path, written, "kind").and_then(|value| {
        let name = value.as_str().filter(|name| !name.is_empty());
        if name.is_none() {
            report.error(
                join(path, "kind"),
                format!(
                    "has to be a kind of gathering's name, and is {}",
                    value.to_text()
                ),
            );
        }
        name.map(str::to_string)
    });
    let host = match member(written, "host") {
        None => Some(0.0),
        Some(value) => {
            let host = number(value).map(|host| host as f32);
            if host.is_none() {
                report.error(
                    join(path, "host"),
                    format!("has to be a number, and is {}", value.to_text()),
                );
            }
            host
        }
    };
    Some(During {
        kind_name: kind_name?,
        kind: None,
        host: host?,
    })
}

/// An affordance's `gathering` section (routines build 8a). The kind is found by
/// [`Affordances::link`], with the events document.
fn read_planning(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<Planning> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["kind", "private"]);
    let kind_name = report.required(path, written, "kind").and_then(|value| {
        let name = value.as_str().filter(|name| !name.is_empty());
        if name.is_none() {
            report.error(
                join(path, "kind"),
                format!(
                    "has to be a kind of gathering's name, and is {}",
                    value.to_text()
                ),
            );
        }
        name.map(str::to_string)
    });
    let private = match member(written, "private") {
        None => Some(Leaning {
            base: -1.0,
            ..Leaning::default()
        }),
        Some(value) => {
            let at = join(path, "private");
            report.object(&at, value).and_then(|section| {
                report.keys(&at, section, &["base", "moods", "traits"]);
                let base = match member(section, "base") {
                    None => Some(0.0),
                    Some(value) => {
                        let base = number(value).map(|base| base as f32);
                        if base.is_none() {
                            report.error(
                                join(&at, "base"),
                                format!("has to be a number, and is {}", value.to_text()),
                            );
                        }
                        base
                    }
                };
                let moods = read_named(
                    report,
                    &at,
                    section,
                    "moods",
                    "mood",
                    &feelings.mood_names(),
                    None,
                );
                let traits = read_named(
                    report,
                    &at,
                    section,
                    "traits",
                    "trait",
                    &feelings.trait_names(),
                    None,
                );
                Some(Leaning {
                    base: base?,
                    moods: moods?,
                    traits: traits?,
                })
            })
        }
    };
    Some(Planning {
        kind_name: kind_name?,
        kind: None,
        private: private?,
    })
}

/// An affordance's `sleep` section: `{ "pull": 3 }`, the pull of sleep past the mark. It needs
/// the feelings document's `sleep` section.
fn read_sleep_act(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<f32> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["pull"]);
    if feelings.sleep().is_none() {
        report.error(
            path,
            "needs the feelings document's sleep section, which says how sleep pressure builds",
        );
        return None;
    }
    let value = report.required(path, written, "pull")?;
    let pull = number(value).filter(|pull| pull.is_finite() && *pull >= 0.0);
    if pull.is_none() {
        report.error(
            join(path, "pull"),
            format!("has to be a number, 0 or more, and is {}", value.to_text()),
        );
    }
    pull.map(|pull| pull as f32)
}

/// The `memories` or `any_memories` part of an affordance's `appeal`: an event kind's name to
/// a pull, any number.
fn read_appeal_memories(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    part: &str,
) -> Option<Vec<(Named, f32)>> {
    let Some(appeal) = member(entry, "appeal").and_then(Json::as_object) else {
        return Some(Vec::new());
    };
    let Some(value) = member(appeal, part) else {
        return Some(Vec::new());
    };
    let at = join(&join(path, "appeal"), part);
    let written = report.object(&at, value)?;
    let mut pulls = Vec::new();
    let mut all = true;
    for (name, value) in written {
        let pull = number(value);
        if name.is_empty() {
            report.error(format!("{at}."), "is an empty name");
            all = false;
        } else if pull.is_none() {
            report.error(
                join(&at, name),
                format!("has to be a number, and is {}", value.to_text()),
            );
            all = false;
        }
        if let (false, Some(pull)) = (name.is_empty(), pull) {
            pulls.push((
                Named {
                    name: name.clone(),
                    kind: None,
                },
                pull as f32,
            ));
        }
    }
    all.then_some(pulls)
}

/// The `they_exceed` part of an `appeal`: pulls by drive and by mood.
fn read_they_exceed(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<([f32; MAX_DRIVES], [f32; MAX_MOODS])> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["drives", "moods"]);
    let drives = read_named(
        report,
        path,
        written,
        "drives",
        "drive",
        &feelings.drive_names(),
        None,
    );
    let moods = read_named(
        report,
        path,
        written,
        "moods",
        "mood",
        &feelings.mood_names(),
        None,
    );
    Some((drives?, moods?))
}

/// An affordance's `seen` section.
fn read_sight(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<Sight> {
    let written = report.object(path, value)?;
    report.keys(
        path,
        written,
        &["as", "as_to", "regard", "sides", "excused_by"],
    );
    let kind = match member(written, "as") {
        None => Some(None),
        Some(value) => read_kind_name(report, &join(path, "as"), value).map(Some),
    };
    let kind_to = match member(written, "as_to") {
        None => Some(None),
        Some(value) => read_kind_name(report, &join(path, "as_to"), value).map(Some),
    };
    let regard = match member(written, "regard") {
        None => Some(Regard::default()),
        Some(value) => read_regard_change(report, &join(path, "regard"), value),
    };
    let sides = match member(written, "sides") {
        None => Some(0.0),
        Some(value) => {
            let sides = number(value).filter(|sides| *sides >= 0.0 && sides.is_finite());
            if sides.is_none() {
                report.error(
                    join(path, "sides"),
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            sides.map(|sides| sides as f32)
        }
    };
    let excused = match member(written, "excused_by") {
        None => Some(([0.0; MAX_DRIVES], [0.0; MAX_MOODS], 0.0)),
        Some(value) => read_excused(report, &join(path, "excused_by"), value, feelings),
    };
    let (excused_needs, excused_moods, excused_most) = excused?;
    Some(Sight {
        kind: kind?,
        kind_to: kind_to?,
        regard: regard?,
        sides: sides?,
        excused_needs,
        excused_moods,
        excused_most,
    })
}

/// A `seen` section's `excused_by`: weights for the doer's unmet needs and its moods, and the
/// most that can be excused.
fn read_excused(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<([f32; MAX_DRIVES], [f32; MAX_MOODS], f32)> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["needs", "moods", "most"]);
    let needs = read_named(
        report,
        path,
        written,
        "needs",
        "drive",
        &feelings.drive_names(),
        None,
    );
    let moods = read_named(
        report,
        path,
        written,
        "moods",
        "mood",
        &feelings.mood_names(),
        None,
    );
    let most = match member(written, "most") {
        None => Some(1.0),
        Some(value) => {
            let most = number(value).filter(|most| (0.0..=1.0).contains(most));
            if most.is_none() {
                report.error(
                    join(path, "most"),
                    format!("has to be a number from 0 to 1, and is {}", value.to_text()),
                );
            }
            most.map(|most| most as f32)
        }
    };
    Some((needs?, moods?, most?))
}

/// The document's `envy` section.
fn read_envy(report: &mut Report, value: &Json, feelings: &FeelingsSchema) -> Option<Envy> {
    let path = "envy";
    let written = report.object(path, value)?;
    report.keys(path, written, &["mood", "cost", "drives", "moods"]);
    let mood = report.required(path, written, "mood").and_then(|value| {
        let mood = value.as_str().and_then(|name| feelings.mood(name));
        if mood.is_none() {
            report.error(
                join(path, "mood"),
                format!("{} isn't a mood in the feelings document", value.to_text()),
            );
        }
        mood
    });
    let cost = report.required(path, written, "cost").and_then(|value| {
        let cost = number(value).filter(|cost| *cost >= 0.0 && cost.is_finite());
        if cost.is_none() {
            report.error(
                join(path, "cost"),
                format!("has to be a number, 0 or more, and is {}", value.to_text()),
            );
        }
        cost.map(|cost| cost as f32)
    });
    let drives = read_named(
        report,
        path,
        written,
        "drives",
        "drive",
        &feelings.drive_names(),
        None,
    );
    let moods = read_named(
        report,
        path,
        written,
        "moods",
        "mood",
        &feelings.mood_names(),
        None,
    );
    Some(Envy {
        mood: mood?,
        cost: cost?,
        drives: drives?,
        moods: moods?,
    })
}

/// An event kind's name, not yet linked: a string that isn't empty.
fn read_kind_name(report: &mut Report, path: &str, value: &Json) -> Option<Named> {
    let name = value.as_str().filter(|name| !name.is_empty());
    if name.is_none() {
        report.error(
            path,
            format!("has to be an event kind's name, and is {}", value.to_text()),
        );
    }
    name.map(|name| Named {
        name: name.to_owned(),
        kind: None,
    })
}

/// An affordance's `remember` section: `mine`, what the doer remembers it as, and `theirs`, what
/// the one it is done to does. Each is an event kind's name.
fn read_remember(
    report: &mut Report,
    path: &str,
    value: &Json,
) -> Option<(Option<Named>, Option<Named>)> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["mine", "theirs"]);
    let mut side = |key: &str| match member(written, key) {
        None => Some(None),
        Some(value) => read_kind_name(report, &join(path, key), value).map(Some),
    };
    let (mine, theirs) = (side("mine"), side("theirs"));
    Some((mine?, theirs?))
}

/// An affordance's `requires` section: `memories`, the event kinds one of whose memories the
/// doer has to hold of the one it is done to.
fn read_requires(report: &mut Report, path: &str, value: &Json) -> Option<Vec<Named>> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["memories"]);
    match member(written, "memories") {
        None => Some(Vec::new()),
        Some(value) => read_eases(report, &join(path, "memories"), value),
    }
}

/// An affordance's `eases` list: the event kinds whose memories it clears.
fn read_eases(report: &mut Report, path: &str, value: &Json) -> Option<Vec<Named>> {
    let Some(items) = value.as_array() else {
        report.error(path, format!("has to be an array, and is {}", value.kind()));
        return None;
    };
    let mut eased = Vec::new();
    let mut all = true;
    for (index, item) in items.iter().enumerate() {
        match read_kind_name(report, &format!("{path}[{index}]"), item) {
            Some(named) => eased.push(named),
            None => all = false,
        }
    }
    all.then_some(eased)
}

/// An affordance's `to_them` section: the changes to the drives and moods of the one it is done
/// to, each from -1 to 1.
fn read_to_them(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<([f32; MAX_DRIVES], [f32; MAX_MOODS])> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["drives", "moods"]);
    let unit = Some((-1.0, 1.0));
    let drives = read_named(
        report,
        path,
        written,
        "drives",
        "drive",
        &feelings.drive_names(),
        unit,
    );
    let moods = read_named(
        report,
        path,
        written,
        "moods",
        "mood",
        &feelings.mood_names(),
        unit,
    );
    Some((drives?, moods?))
}

/// An affordance's `regard` section: `mine`, the change to how the doer regards the other, and
/// `theirs`, the change to how the other regards the doer.
fn read_regard(report: &mut Report, path: &str, value: &Json) -> Option<(Regard, Regard)> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["mine", "theirs"]);
    let mut side = |key: &str| match member(written, key) {
        None => Some(Regard::default()),
        Some(value) => read_regard_change(report, &join(path, key), value),
    };
    let (mine, theirs) = (side("mine"), side("theirs"));
    Some((mine?, theirs?))
}

/// One side of a `regard` section: changes to trust, affection and fear, each from -1 to 1.
fn read_regard_change(report: &mut Report, path: &str, value: &Json) -> Option<Regard> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["trust", "affection", "fear"]);
    let mut part = |key: &str| match member(written, key) {
        None => Some(0.0),
        Some(value) => {
            let change = number(value).filter(|change| (-1.0..=1.0).contains(change));
            if change.is_none() {
                report.error(
                    join(path, key),
                    format!(
                        "has to be a number from -1 to 1, and is {}",
                        value.to_text()
                    ),
                );
            }
            change.map(|change| change as f32)
        }
    };
    let (trust, affection, fear) = (part("trust"), part("affection"), part("fear"));
    Some(Regard {
        trust: trust?,
        affection: affection?,
        fear: fear?,
    })
}

/// An affordance's `appeal` section. Leaving it out, or anything in it, means no pull.
fn read_appeal(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    feelings: &FeelingsSchema,
) -> Option<Appeal> {
    let Some(value) = member(entry, "appeal") else {
        return Some(Appeal::default());
    };
    let appeal_path = join(path, "appeal");
    let written = report.object(&appeal_path, value)?;
    report.keys(
        &appeal_path,
        written,
        &[
            "base",
            "moods",
            "traits",
            "trust",
            "affection",
            "fear",
            "their_moods",
            "their_needs",
            "needs",
            "memories",
            "any_memories",
            "they_exceed",
        ],
    );
    let mut weight = |key: &str| match member(written, key) {
        None => Some(0.0),
        Some(value) => {
            let weight = number(value);
            if weight.is_none() {
                report.error(
                    join(&appeal_path, key),
                    format!("has to be a number, and is {}", value.to_text()),
                );
            }
            weight.map(|weight| weight as f32)
        }
    };
    let (base, trust, affection, fear) = (
        weight("base"),
        weight("trust"),
        weight("affection"),
        weight("fear"),
    );
    let moods = read_named(
        report,
        &appeal_path,
        written,
        "moods",
        "mood",
        &feelings.mood_names(),
        None,
    );
    let traits = read_named(
        report,
        &appeal_path,
        written,
        "traits",
        "trait",
        &feelings.trait_names(),
        None,
    );
    let their_moods = read_named(
        report,
        &appeal_path,
        written,
        "their_moods",
        "mood",
        &feelings.mood_names(),
        None,
    );
    let their_needs = read_named(
        report,
        &appeal_path,
        written,
        "their_needs",
        "drive",
        &feelings.drive_names(),
        None,
    );
    let needs = read_named(
        report,
        &appeal_path,
        written,
        "needs",
        "drive",
        &feelings.drive_names(),
        None,
    );
    let they_exceed = match member(written, "they_exceed") {
        None => Some(([0.0; MAX_DRIVES], [0.0; MAX_MOODS])),
        Some(value) => {
            read_they_exceed(report, &join(&appeal_path, "they_exceed"), value, feelings)
        }
    };
    let (they_exceed_drives, they_exceed_moods) = they_exceed?;
    Some(Appeal {
        base: base?,
        moods: moods?,
        traits: traits?,
        trust: trust?,
        affection: affection?,
        fear: fear?,
        their_moods: their_moods?,
        their_needs: their_needs?,
        needs: needs?,
        they_exceed_drives,
        they_exceed_moods,
    })
}
