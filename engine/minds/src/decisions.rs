//! The decision layer: the hand-written reference mind.
//!
//! Decided Nov 11 (`DECISIONS.md`, "Living Minds decisions, step 10"). The rule, as the owner
//! approved it, is in `docs/spec/minds.md`, "The decision layer".
//!
//! The part's set is [`Part::Decisions`](crate::Part::Decisions).

use engine_core::json::Json;

use crate::affordances::{Joining, read_joining};
use crate::data::{DataError, FeelingsSchema, Report, join, member, number, read_number};
use crate::temperament::{Rate, Temperament};

pub use crate::choice::{
    Action, Candidate, Choice, Doer, Knowledge, MAX_CANDIDATES, chances, choose, idle,
    intent_chances, nearby, nearby_knowing, nearby_seeing, score, score_knowing, score_seeing,
    target_chances,
};
pub use crate::intent::{
    Acted, Doing, Holding, Intent, Outcome, Seen, TurnedAway, act, decide, finish_on_time, hold,
    land_acts, onlook, show_doings,
};

/// The decisions document: a game's own values for how its NPCs choose. A resource.
///
/// ```json
/// {
///   "need": 1,
///   "idle_score": 0.2,
///   "idle_seconds": 60,
///   "intent_temperature": 0.5,
///   "target_temperature": 0.8,
///   "place": 1,
///   "travel": 0.1,
///   "fear_detour": 3,
///   "seconds_per_cost": 120
/// }
/// ```
///
/// Every value is required: there are no engine defaults. The spec's starting temperatures are
/// 0.5 for the intent and 0.8 for the target, as values to tune.
///
/// One section is optional (decided Nov 14, `DECISIONS.md`, "organic events, build 7"): how
/// leaving a place is joined.
///
/// ```json
/// "joining_leaving": { "pull": 0.6, "point": 0.3, "traits": { "bold": 0.3 } }
/// ```
///
/// With it, an NPC that sees a share of the others awake in its region on their way out is
/// drawn to every journey out of there by `pull` × how far that share is past its own point
/// ([`Joining`]). Its `traits` are named in the feelings document, so a document that names
/// any is read with [`DecisionSettings::parse_knowing`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecisionSettings {
    /// The weight of what an affordance does for the doer's drives.
    pub need: f32,
    /// The score of doing nothing.
    pub idle_score: f32,
    /// How long doing nothing lasts, in game seconds. Above 0.
    pub idle_seconds: f64,
    /// The temperature the intent is drawn at. Above 0; lower holds character more firmly.
    pub intent_temperature: f32,
    /// The temperature the target is drawn at. Above 0.
    pub target_temperature: f32,
    /// The weight of the NPC's feeling about a destination.
    pub place: f32,
    /// The weight of a route's cost. 0 or more.
    pub travel: f32,
    /// How much fear of a region adds to the cost of passing through it. 0 or more.
    pub fear_detour: f32,
    /// How long one unit of travel cost takes, in game seconds. 0 or more.
    pub seconds_per_cost: f64,
    /// How leaving a place is joined, if it is.
    pub joining_leaving: Option<Joining>,
    /// How a mind in the middle of something weighs it again, and may break off, if it does
    /// (decided Nov 15, `DECISIONS.md`).
    pub breaking_off: Option<BreakingOff>,
    /// On a map, the weight of each tile of a trip's walk, added to its link cost (decided Nov
    /// 15, `DECISIONS.md`, "what a trip costs on a map"). 0 or more; 0 if the document leaves it
    /// out.
    pub travel_per_tile: f32,
    /// Whether a journey keeps to where it is going: a stage done short of the destination starts
    /// the next toward it, choosing nothing; without it a mind chooses afresh at each place it
    /// reaches (decided Nov 17, "Keep to the destination" and "A setting, on for the map").
    /// False if the document leaves it out.
    pub keep_to_destination: bool,
    /// For how long, in game seconds, a mind whose walk to do something failed (no room, no way)
    /// leaves that act with that thing, or that trip, out of its choices (decided Nov 18, "Turn
    /// away a while"): `turn_away_seconds` in the document. 0, turning nobody away, if the
    /// document leaves it out.
    pub turn_away_seconds: f64,
}

impl DecisionSettings {
    /// These settings as one NPC has them: each of the six a personality trait may multiply,
    /// times its temperament's multiplier. The same settings for an NPC with no temperament. The
    /// two lengths of time are left alone, and a temperature stays above 0.
    #[must_use]
    pub fn tempered(&self, temperament: Option<&Temperament>) -> DecisionSettings {
        let Some(own) = temperament else {
            return *self;
        };
        /// The least a temperature may come to: a trait may make choices all but certain.
        const COLDEST: f32 = 1.0e-4;
        let impulsiveness = own.get(Rate::Impulsiveness);
        DecisionSettings {
            need: self.need * own.get(Rate::Urgency),
            idle_score: self.idle_score * own.get(Rate::Idleness),
            intent_temperature: (self.intent_temperature * impulsiveness).max(COLDEST),
            target_temperature: (self.target_temperature * impulsiveness).max(COLDEST),
            place: self.place * own.get(Rate::PlacePull),
            travel: self.travel * own.get(Rate::TravelReluctance),
            fear_detour: self.fear_detour * own.get(Rate::RoadCaution),
            ..*self
        }
    }

    /// Reads the `decisions` document, or returns every problem in it. Read this way, a
    /// `joining_leaving` section can name no traits.
    pub fn parse(text: &str) -> Result<DecisionSettings, Vec<DataError>> {
        DecisionSettings::read(text, None)
    }

    /// Reads the `decisions` document with the feelings document, whose traits its
    /// `joining_leaving` section may name, or returns every problem in it.
    pub fn parse_knowing(
        text: &str,
        feelings: &FeelingsSchema,
    ) -> Result<DecisionSettings, Vec<DataError>> {
        DecisionSettings::read(text, Some(&feelings.trait_names()))
    }

    fn read(text: &str, trait_names: Option<&[&str]>) -> Result<DecisionSettings, Vec<DataError>> {
        const KEYS: [&str; 9] = [
            "need",
            "idle_score",
            "idle_seconds",
            "intent_temperature",
            "target_temperature",
            "place",
            "travel",
            "fear_detour",
            "seconds_per_cost",
        ];
        let mut report = Report::new("decisions");
        let mut values = [0.0_f64; 9];
        let mut joining_leaving = None;
        let mut breaking_off = None;
        let mut travel_per_tile = 0.0;
        let mut keep_to_destination = false;
        let mut turn_away_seconds = 0.0;
        if let Some(Json::Object(members)) = report.document(text) {
            let mut known = KEYS.to_vec();
            known.push("joining_leaving");
            known.push("breaking_off");
            known.push("travel_per_tile");
            known.push("keep_to_destination");
            known.push("turn_away_seconds");
            report.keys("", &members, &known);
            if member(&members, "turn_away_seconds").is_some() {
                turn_away_seconds = read_number(
                    &mut report,
                    &members,
                    "turn_away_seconds",
                    |given| given >= 0.0 && given.is_finite(),
                    "a number, 0 or more",
                )
                .unwrap_or(0.0);
            }
            if member(&members, "travel_per_tile").is_some() {
                travel_per_tile = read_number(
                    &mut report,
                    &members,
                    "travel_per_tile",
                    |given| given >= 0.0,
                    "a number, 0 or more",
                )
                .unwrap_or(0.0) as f32;
            }
            match member(&members, "keep_to_destination") {
                Some(Json::Bool(keep)) => keep_to_destination = *keep,
                Some(value) => report.error(
                    "keep_to_destination".to_owned(),
                    format!("has to be true or false, and is {}", value.to_text()),
                ),
                None => {}
            }
            if let Some(value) = member(&members, "breaking_off") {
                breaking_off = read_breaking_off(&mut report, value);
            }
            if let Some(value) = member(&members, "joining_leaving") {
                joining_leaving = read_joining(&mut report, "joining_leaving", value, trait_names);
            }
            for (value, key) in values.iter_mut().zip(KEYS) {
                let read = match key {
                    "need" | "idle_score" | "place" => {
                        read_number(&mut report, &members, key, |_| true, "a number")
                    }
                    "idle_seconds" | "intent_temperature" | "target_temperature" => read_number(
                        &mut report,
                        &members,
                        key,
                        |given| given > 0.0,
                        "a number above 0",
                    ),
                    _ => read_number(
                        &mut report,
                        &members,
                        key,
                        |given| given >= 0.0,
                        "a number, 0 or more",
                    ),
                };
                if let Some(read) = read {
                    *value = read;
                }
            }
        }
        let [
            need,
            idle_score,
            idle_seconds,
            intent_temperature,
            target_temperature,
            place,
            travel,
            fear_detour,
            seconds_per_cost,
        ] = values;
        report.finish(DecisionSettings {
            need: need as f32,
            idle_score: idle_score as f32,
            idle_seconds,
            intent_temperature: intent_temperature as f32,
            target_temperature: target_temperature as f32,
            place: place as f32,
            travel: travel as f32,
            fear_detour: fear_detour as f32,
            seconds_per_cost,
            joining_leaving,
            breaking_off,
            travel_per_tile,
            keep_to_destination,
            turn_away_seconds,
        })
    }
}

/// How a mind in the middle of something weighs it again (decided Nov 15, `DECISIONS.md`:
/// "always thinking"; every 5 game seconds, most minds finishing and the restless breaking off
/// a lot; "restlessness"). The decisions document's optional
///
/// ```json
/// "breaking_off": { "every_seconds": 5, "carry_on": 1.2, "at_most": 1.6 }
/// ```
///
/// Every `every_seconds` of game time after it began, or last weighed it, a mind acting or on
/// its way somewhere chooses again as if it had nothing in hand, with `carry_on` ÷ the square root of its
/// restlessness ([`Rate::Restlessness`](crate::temperament::Rate::Restlessness)) added to the
/// score of what it is doing, kept to `at_most` if the section has it (decided Nov 15, "the pull
/// to carry on" and "the steadiest"); it breaks off if it chooses something else. A mind held by an act
/// being done to it doesn't weigh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakingOff {
    /// How often, in game seconds. Above 0.
    pub every_seconds: f64,
    /// The pull to carry on, before restlessness. 0 or more.
    pub carry_on: f32,
    /// The most the pull may come to, after restlessness, if it is kept to a ceiling (decided Nov
    /// 15, "the steadiest": so the steadiest still break off, rarely). Above 0.
    pub at_most: Option<f32>,
}

/// Reads the `breaking_off` section.
fn read_breaking_off(report: &mut Report, value: &Json) -> Option<BreakingOff> {
    let path = "breaking_off";
    let members = report.object(path, value)?;
    report.keys(path, members, &["every_seconds", "carry_on", "at_most"]);
    let mut field = |key: &str, fits: fn(f64) -> bool, what: &str| {
        let value = report.required(path, members, key)?;
        let found = number(value).filter(|found| found.is_finite() && fits(*found));
        if found.is_none() {
            report.error(
                join(path, key),
                format!("has to be {what}, and is {}", value.to_text()),
            );
        }
        found
    };
    let every_seconds = field("every_seconds", |given| given > 0.0, "a number above 0");
    let carry_on = field("carry_on", |given| given >= 0.0, "a number, 0 or more");
    let at_most = match member(members, "at_most") {
        None => Some(None),
        Some(value) => {
            let found = number(value).filter(|found| found.is_finite() && *found > 0.0);
            if found.is_none() {
                report.error(
                    join(path, "at_most"),
                    format!("has to be a number above 0, and is {}", value.to_text()),
                );
            }
            found.map(|found| Some(found as f32))
        }
    };
    Some(BreakingOff {
        every_seconds: every_seconds?,
        carry_on: carry_on? as f32,
        at_most: at_most?,
    })
}
