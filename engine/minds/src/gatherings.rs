//! Gatherings (Living Minds routines build 8; `DECISIONS.md`, Nov 18 and 19, the gathering's
//! four rounds and "routines build 8a").
//!
//! A gathering is an event in the world with a time, which people can come to ("A gathering is
//! an event in the world where people can come joing and optionally participate in a central
//! theme or activity"). The game's data puts some on a calendar; villagers schedule others.
//! This first step reads the kinds and the calendar, and keeps the calendar's gatherings: each
//! is posted when its start is `ahead_days` off, runs through its part of the day, and is gone
//! when that ends.
//!
//! The events document may have a `gatherings` section:
//!
//! ```json
//! "gatherings": {
//!     "between_days": 7, "ahead_days": 3, "invite": 6,
//!     "kinds": [ { "name": "celebration", "part": "evening", "where": ["green", "taproom"],
//!                  "remember": "gathered" } ],
//!     "calendar": [ { "kind": "celebration", "where": "green", "every_days": 30, "first_day": 10 },
//!                   { "kind": "celebration", "where": "taproom", "day_of_year": 120 } ]
//! }
//! ```
//!
//! - **`between_days`** (more than 0): no villager schedules one within this many game-days of
//!   the last gathering ending ("One a game-week"). **`ahead_days`** (0 or more): how far ahead a
//!   villager sets one ("Some days ahead"), and how far ahead the calendar's are posted (mine).
//!   **`invite`** (a whole number, 0 to 64): how many a host invites to a private one.
//! - **A kind** has a `name`, its `part` of the day ("Each kind's own, as data"), `where` it may
//!   be held (regions by name or tag, as chance events' places are) and optionally what it is
//!   `remember`ed as, an event kind.
//! - **A calendar entry** names a `kind` and a place among the kind's (`where`, one region), and
//!   either a `day_of_year` (from 0, yearly) or `every_days` (whole, 1 or more) from a
//!   `first_day` (0 if left out). Its part is its kind's (mine). Calendar gatherings are public.
//!
//! The world needs a day. Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::message::{MessageReader, MessageWriter};
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};

use crate::affordances::{AffordanceId, Affordances};
use crate::data::{
    DataError, FeelingsSchema, MAX_DRIVES, MAX_MOODS, MAX_TRAITS, Report, join, member, number,
    read_named,
};
use crate::day::Day;
use crate::decisions::{DecisionSettings, Doing, Intent};
use crate::episodes::Lived;
use crate::events::{EventKindId, EventKinds};
use crate::feelings::GameTime;
use crate::feelings::{Drives, SettledAt, settle_to};
use crate::feelings::{Moods, Traits};
use crate::geography::{Geography, RegionId};
use crate::gossip::GossipTally;
use crate::habits::DayPart;
use crate::pace::Pace;
use crate::places::PlaceFeelings;
use crate::places::Whereabouts;
use crate::relationships::{Regard, Relationships};
use crate::senses::Census;

/// A kind of gathering as the events document says it, its places still names.
#[derive(Clone, Debug, PartialEq)]
pub struct KindData {
    /// Its name.
    pub name: String,
    /// The part of the day it takes.
    pub part: DayPart,
    /// Where it may be held: regions by name, or by tag.
    pub places: Vec<String>,
    /// What it is remembered as, an event kind, by name.
    pub remember: Option<String>,
    /// How it pulls those who know of it while it runs.
    pub pull: GatheringPull,
    /// What being there does, each second.
    pub there: There,
    /// The room it needs, in walkable tiles (routines build 8c): any place with that much
    /// `space` may hold it.
    pub room: Option<u32>,
    /// For a contest (routines build 8c), how it is entered, decided and taken.
    pub contest: Option<ContestData>,
    /// For a parade (routines build 8d), its stops, the act that marches and what marchers
    /// remember.
    pub parade: Option<ParadeData>,
}

/// A kind's `parade` section as the events document says it (routines build 8d): `{ "stops": 4,
/// "march": "march", "marched": "marched" }`. `stops` (whole, 1 or more) and `march` are
/// required.
#[derive(Clone, Debug, PartialEq)]
pub struct ParadeData {
    pub stops: u32,
    pub march: String,
    pub marched: Option<String>,
}

/// A kind's parade, its act and memory found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parade {
    /// How many places its host's route takes in.
    pub stops: u32,
    /// The act that marches in it.
    pub march: Option<AffordanceId>,
    /// What a marcher remembers it as.
    pub marched: Option<EventKindId>,
}

/// A kind's `contest` section as the events document says it (routines build 8c, "At its end,
/// best entrant wins", "Rested, fed and bold", "Everyone there at the end"):
///
/// ```json
/// "contest": { "enter": "enter_contest",
///              "suited": { "drives": { "rested": 1, "fed": 1 }, "traits": { "bold": 1 } },
///              "winner": { "moods": { "cheerful": 0.3 } }, "losers": { "moods": { "cheerful": -0.1 } },
///              "regard": { "trust": 0.03, "affection": 0.05 }, "won": "won_contest" }
/// ```
///
/// `enter` (required) names the act that enters it; the rest are optional.
#[derive(Clone, Debug, PartialEq)]
pub struct ContestData {
    pub enter: String,
    pub suited: Suited,
    pub winner: Change,
    pub losers: Change,
    pub regard: Regard,
    pub won: Option<String>,
}

/// How well suited an entrant is: each drive's level and each trait's by its weight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Suited {
    pub drives: [f32; MAX_DRIVES],
    pub traits: [f32; MAX_TRAITS],
}

impl Suited {
    /// How well suited a mind with these drives and traits is.
    pub fn of(&self, drives: Option<&Drives>, traits: Option<&Traits>) -> f32 {
        let dot = |weights: &[f32], values: &[f32]| -> f32 {
            weights.iter().zip(values).map(|(w, v)| w * v).sum()
        };
        drives.map_or(0.0, |drives| dot(&self.drives, drives.values()))
            + traits.map_or(0.0, |traits| dot(&self.traits, traits.values()))
    }
}

/// A change to a mind's drives and moods, taken once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Change {
    pub drives: [f32; MAX_DRIVES],
    pub moods: [f32; MAX_MOODS],
}

/// A kind's contest, its act and memory found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contest {
    /// The act that enters it.
    pub enter: Option<AffordanceId>,
    pub suited: Suited,
    pub winner: Change,
    pub losers: Change,
    pub regard: Regard,
    /// What the winner remembers it as.
    pub won: Option<EventKindId>,
}

/// How a contest came out: who entered, and who won.
#[derive(Clone, Debug, PartialEq)]
pub struct ContestResult {
    /// The gathering's number.
    pub id: u32,
    /// Everyone that entered, in the order they did.
    pub entrants: Vec<Entity>,
    /// The winner, if an entrant was there at the end.
    pub winner: Option<Entity>,
}

/// How a kind of gathering pulls a mind that knows of it while it runs ("A pull while it
/// runs"): `base`, plus each mood and trait times its weight, `host` times its affection for
/// the host, `invited` if it was invited, and `memories` times how strong its memories of the
/// kind are; never below 0. The kind's `pull` section; nothing pulls if it is left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GatheringPull {
    pub base: f32,
    pub moods: [f32; MAX_MOODS],
    pub traits: [f32; MAX_TRAITS],
    pub host: f32,
    pub invited: f32,
    pub memories: f32,
}

impl GatheringPull {
    /// The pull on a mind with these moods and traits, this affection for the host, invited or
    /// not, with memories of the kind this strong in all.
    pub fn of(
        &self,
        moods: Option<&Moods>,
        traits: Option<&Traits>,
        host_affection: f32,
        invited: bool,
        memories: f32,
    ) -> f32 {
        let dot = |weights: &[f32], values: &[f32]| -> f32 {
            weights.iter().zip(values).map(|(w, v)| w * v).sum()
        };
        let pull = self.base
            + moods.map_or(0.0, |moods| dot(&self.moods, moods.values()))
            + traits.map_or(0.0, |traits| dot(&self.traits, traits.values()))
            + self.host * host_affection
            + if invited { self.invited } else { 0.0 }
            + self.memories * memories;
        pull.max(0.0)
    }
}

/// What being at a gathering while it runs does, each game second ("Cheer, company, regard, a
/// memory"): the change to each drive and mood, and to its affection for each of the others
/// there. The kind's `there` section; nothing if it is left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct There {
    pub drives: [f32; MAX_DRIVES],
    pub moods: [f32; MAX_MOODS],
    pub affection: f32,
}

/// When a calendar gathering comes round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// On this day of each year, counting from 0.
    Yearly(u32),
    /// Every `every` game-days from game-day `first`.
    Every { every: u32, first: u32 },
}

/// A calendar entry as the events document says it.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryData {
    /// The kind, by name.
    pub kind: String,
    /// The place, a region by name.
    pub place: String,
    /// When it comes round.
    pub when: When,
}

/// The events document's `gatherings` section.
#[derive(Clone, Debug, PartialEq)]
pub struct GatheringSettings {
    /// No villager schedules one within this many game-days of the last ending.
    pub between_days: f64,
    /// How far ahead one is set, or posted, in game-days.
    pub ahead_days: f64,
    /// How many a host invites to a private one.
    pub invite: usize,
    /// The kinds, in the document's order.
    pub kinds: Vec<KindData>,
    /// The calendar, in the document's order.
    pub calendar: Vec<EntryData>,
}

const PARTS: [(&str, DayPart); 4] = [
    ("morning", DayPart::Morning),
    ("afternoon", DayPart::Afternoon),
    ("evening", DayPart::Evening),
    ("night", DayPart::Night),
];

/// Reads the events document's `gatherings` section, reporting every problem in it. The event
/// kinds a kind is remembered as are checked by the caller, once all are read.
pub(crate) fn read_gatherings(
    report: &mut Report,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<GatheringSettings> {
    let path = "gatherings";
    let written = report.object(path, value)?;
    report.keys(
        path,
        written,
        &["between_days", "ahead_days", "invite", "kinds", "calendar"],
    );
    let amount = |report: &mut Report, key: &str, above_nought: bool| -> Option<f64> {
        let value = report.required(path, written, key)?;
        let given = number(value).filter(|given| {
            if above_nought {
                *given > 0.0
            } else {
                *given >= 0.0
            }
        });
        if given.is_none() {
            let wanted = if above_nought {
                "more than 0"
            } else {
                "0 or more"
            };
            report.error(
                join(path, key),
                format!("has to be a number, {wanted}, and is {}", value.to_text()),
            );
        }
        given
    };
    let between_days = amount(report, "between_days", true);
    let ahead_days = amount(report, "ahead_days", false);
    let invite = report.required(path, written, "invite").and_then(|value| {
        let given = number(value)
            .filter(|given| given.fract() == 0.0 && (0.0..=64.0).contains(given))
            .map(|given| given as usize);
        if given.is_none() {
            report.error(
                join(path, "invite"),
                format!(
                    "has to be a whole number from 0 to 64, and is {}",
                    value.to_text()
                ),
            );
        }
        given
    });
    let mut kinds = Vec::new();
    let mut taken = Vec::new();
    let mut kinds_read = true;
    if let Some(items) = report.array(path, written, "kinds") {
        for (index, item) in items.iter().enumerate() {
            match read_kind(
                report,
                &format!("{path}.kinds[{index}]"),
                item,
                &mut taken,
                feelings,
            ) {
                Some(kind) => kinds.push(kind),
                None => kinds_read = false,
            }
        }
    } else {
        kinds_read = false;
    }
    let mut calendar = Vec::new();
    if let Some(value) = member(written, "calendar") {
        match value.as_array() {
            None => report.error(
                join(path, "calendar"),
                format!("has to be an array, and is {}", value.kind()),
            ),
            Some(items) => {
                for (index, item) in items.iter().enumerate() {
                    let at = format!("{path}.calendar[{index}]");
                    if let Some(entry) = read_entry(report, &at, item, &kinds, kinds_read) {
                        calendar.push(entry);
                    }
                }
            }
        }
    }
    Some(GatheringSettings {
        between_days: between_days?,
        ahead_days: ahead_days?,
        invite: invite?,
        kinds,
        calendar,
    })
}

fn read_kind(
    report: &mut Report,
    path: &str,
    item: &Json,
    taken: &mut Vec<(String, String)>,
    feelings: &FeelingsSchema,
) -> Option<KindData> {
    let entry = report.object(path, item)?;
    report.keys(
        path,
        entry,
        &[
            "name", "part", "where", "remember", "pull", "there", "room", "contest", "parade",
        ],
    );
    let parade = match member(entry, "parade") {
        None => Some(None),
        Some(value) => read_parade(report, &join(path, "parade"), value).map(Some),
    };
    let room = match member(entry, "room") {
        None => Some(None),
        Some(value) => {
            let room = number(value)
                .filter(|room| room.fract() == 0.0 && *room >= 0.0 && *room <= f64::from(u32::MAX))
                .map(|room| room as u32);
            if room.is_none() {
                report.error(
                    join(path, "room"),
                    format!(
                        "has to be a whole number, 0 or more, and is {}",
                        value.to_text()
                    ),
                );
            }
            room.map(Some)
        }
    };
    if member(entry, "where").is_none() && member(entry, "room").is_none() {
        report.error(path, "needs where or room");
    }
    let contest = match member(entry, "contest") {
        None => Some(None),
        Some(value) => read_contest(report, &join(path, "contest"), value, feelings).map(Some),
    };
    let pull = read_pull(report, path, entry, feelings);
    let there = read_there(report, path, entry, feelings);
    let name = report
        .required(path, entry, "name")
        .and_then(|value| report.name(join(path, "name"), value, taken));
    let part = report.required(path, entry, "part").and_then(|value| {
        let part = value
            .as_str()
            .and_then(|text| PARTS.iter().find(|(name, _)| *name == text))
            .map(|(_, part)| *part);
        if part.is_none() {
            report.error(
                join(path, "part"),
                format!(
                    "has to be one of morning, afternoon, evening and night, and is {}",
                    value.to_text()
                ),
            );
        }
        part
    });
    let places = match member(entry, "where") {
        None => Some(Vec::new()),
        Some(_) => report.array(path, entry, "where").and_then(|items| {
            let mut places = Vec::new();
            for (index, item) in items.iter().enumerate() {
                match item.as_str().filter(|text| !text.is_empty()) {
                    Some(text) => places.push(text.to_string()),
                    None => report.error(
                        format!("{path}.where[{index}]"),
                        format!(
                            "has to be a region's name or tag, and is {}",
                            item.to_text()
                        ),
                    ),
                }
            }
            if items.is_empty() {
                report.error(join(path, "where"), "names no place");
            }
            (places.len() == items.len() && !items.is_empty()).then_some(places)
        }),
    };
    let remember = match member(entry, "remember") {
        None => Some(None),
        Some(value) => match value.as_str() {
            Some(text) => Some(Some(text.to_string())),
            None => {
                report.error(
                    join(path, "remember"),
                    format!("has to be an event kind's name, and is {}", value.to_text()),
                );
                None
            }
        },
    };
    Some(KindData {
        name: name?,
        part: part?,
        places: places?,
        remember: remember?,
        pull: pull?,
        there: there?,
        room: room?,
        contest: contest?,
        parade: parade?,
    })
}

fn read_parade(report: &mut Report, path: &str, value: &Json) -> Option<ParadeData> {
    let section = report.object(path, value)?;
    report.keys(path, section, &["stops", "march", "marched"]);
    let stops = report.required(path, section, "stops").and_then(|value| {
        let stops = number(value)
            .filter(|stops| stops.fract() == 0.0 && (1.0..=16.0).contains(stops))
            .map(|stops| stops as u32);
        if stops.is_none() {
            report.error(
                join(path, "stops"),
                format!(
                    "has to be a whole number from 1 to 16, and is {}",
                    value.to_text()
                ),
            );
        }
        stops
    });
    let mut name = |key: &str, required: bool| -> Option<Option<String>> {
        let Some(value) = member(section, key) else {
            if required {
                report.error(join(path, key), "is missing");
                return None;
            }
            return Some(None);
        };
        let text = value.as_str().filter(|text| !text.is_empty());
        if text.is_none() {
            report.error(
                join(path, key),
                format!("has to be a name, and is {}", value.to_text()),
            );
        }
        text.map(|text| Some(text.to_string()))
    };
    let march = name("march", true);
    let marched = name("marched", false);
    Some(ParadeData {
        stops: stops?,
        march: march??,
        marched: marched?,
    })
}

fn read_contest(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<ContestData> {
    let section = report.object(path, value)?;
    report.keys(
        path,
        section,
        &["enter", "suited", "winner", "losers", "regard", "won"],
    );
    let enter = report.required(path, section, "enter").and_then(|value| {
        let name = value.as_str().filter(|name| !name.is_empty());
        if name.is_none() {
            report.error(
                join(path, "enter"),
                format!("has to be an action's name, and is {}", value.to_text()),
            );
        }
        name.map(str::to_string)
    });
    let drive_names = feelings.drive_names();
    let mood_names = feelings.mood_names();
    let trait_names = feelings.trait_names();
    let suited = match member(section, "suited") {
        None => Some(Suited::default()),
        Some(value) => {
            let at = join(path, "suited");
            report.object(&at, value).and_then(|inner| {
                report.keys(&at, inner, &["drives", "traits"]);
                let drives = read_named(report, &at, inner, "drives", "drive", &drive_names, None);
                let traits = read_named(report, &at, inner, "traits", "trait", &trait_names, None);
                Some(Suited {
                    drives: drives?,
                    traits: traits?,
                })
            })
        }
    };
    let mut change = |key: &str| -> Option<Change> {
        let Some(value) = member(section, key) else {
            return Some(Change::default());
        };
        let at = join(path, key);
        let inner = report.object(&at, value)?;
        report.keys(&at, inner, &["drives", "moods"]);
        let unit = Some((-1.0, 1.0));
        let drives = read_named(report, &at, inner, "drives", "drive", &drive_names, unit);
        let moods = read_named(report, &at, inner, "moods", "mood", &mood_names, unit);
        Some(Change {
            drives: drives?,
            moods: moods?,
        })
    };
    let (winner, losers) = (change("winner"), change("losers"));
    let regard = match member(section, "regard") {
        None => Some(Regard::default()),
        Some(value) => {
            let at = join(path, "regard");
            report.object(&at, value).and_then(|inner| {
                report.keys(&at, inner, &["trust", "affection"]);
                let trust = plain(report, &at, inner, "trust");
                let affection = plain(report, &at, inner, "affection");
                Some(Regard {
                    trust: trust?,
                    affection: affection?,
                    fear: 0.0,
                })
            })
        }
    };
    let won = match member(section, "won") {
        None => Some(None),
        Some(value) => match value.as_str() {
            Some(text) => Some(Some(text.to_string())),
            None => {
                report.error(
                    join(path, "won"),
                    format!("has to be an event kind's name, and is {}", value.to_text()),
                );
                None
            }
        },
    };
    Some(ContestData {
        enter: enter?,
        suited: suited?,
        winner: winner?,
        losers: losers?,
        regard: regard?,
        won: won?,
    })
}

/// A plain number at `key` of a section, 0 if it is left out.
fn plain(report: &mut Report, path: &str, section: &[(String, Json)], key: &str) -> Option<f32> {
    match member(section, key) {
        None => Some(0.0),
        Some(value) => {
            let given = number(value).map(|given| given as f32);
            if given.is_none() {
                report.error(
                    join(path, key),
                    format!("has to be a number, and is {}", value.to_text()),
                );
            }
            given
        }
    }
}

fn read_pull(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    feelings: &FeelingsSchema,
) -> Option<GatheringPull> {
    let Some(value) = member(entry, "pull") else {
        return Some(GatheringPull::default());
    };
    let at = join(path, "pull");
    let section = report.object(&at, value)?;
    report.keys(
        &at,
        section,
        &["base", "moods", "traits", "host", "invited", "memories"],
    );
    let base = plain(report, &at, section, "base");
    let host = plain(report, &at, section, "host");
    let invited = plain(report, &at, section, "invited");
    let memories = plain(report, &at, section, "memories");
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
    Some(GatheringPull {
        base: base?,
        moods: moods?,
        traits: traits?,
        host: host?,
        invited: invited?,
        memories: memories?,
    })
}

fn read_there(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    feelings: &FeelingsSchema,
) -> Option<There> {
    let Some(value) = member(entry, "there") else {
        return Some(There::default());
    };
    let at = join(path, "there");
    let section = report.object(&at, value)?;
    report.keys(&at, section, &["drives", "moods", "affection"]);
    let unit = Some((-1.0, 1.0));
    let drives = read_named(
        report,
        &at,
        section,
        "drives",
        "drive",
        &feelings.drive_names(),
        unit,
    );
    let moods = read_named(
        report,
        &at,
        section,
        "moods",
        "mood",
        &feelings.mood_names(),
        unit,
    );
    let affection = plain(report, &at, section, "affection");
    Some(There {
        drives: drives?,
        moods: moods?,
        affection: affection?,
    })
}

fn whole(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    key: &str,
    least: f64,
    most: f64,
) -> Option<u32> {
    let value = member(entry, key)?;
    let given = number(value)
        .filter(|given| given.fract() == 0.0 && *given >= least && *given <= most)
        .map(|given| given as u32);
    if given.is_none() {
        let range = if most == f64::from(u32::MAX) {
            format!("{least} or more")
        } else {
            format!("from {least} to {most}")
        };
        report.error(
            join(path, key),
            format!(
                "has to be a whole number {range}, and is {}",
                value.to_text()
            ),
        );
    }
    given
}

fn read_entry(
    report: &mut Report,
    path: &str,
    item: &Json,
    kinds: &[KindData],
    kinds_read: bool,
) -> Option<EntryData> {
    let entry = report.object(path, item)?;
    report.keys(
        path,
        entry,
        &["kind", "where", "day_of_year", "every_days", "first_day"],
    );
    let kind = report.required(path, entry, "kind").and_then(|value| {
        let text = value.as_str();
        let found = text.and_then(|text| kinds.iter().find(|kind| kind.name == text));
        if found.is_none() && kinds_read {
            report.error(
                join(path, "kind"),
                format!("{} isn't a kind of gathering", value.to_text()),
            );
        }
        found
    });
    let place = report.required(path, entry, "where").and_then(|value| {
        let text = value.as_str().filter(|text| !text.is_empty());
        if text.is_none() {
            report.error(
                join(path, "where"),
                format!("has to be a region's name, and is {}", value.to_text()),
            );
        }
        text.map(str::to_string)
    });
    // The year has `year_days` days; the world document is not read here, so a day of the year
    // past 364 is refused as the engine's years are 365 days (mine: checked against the
    // world's own year in `Gatherings::resolve`).
    let yearly = member(entry, "day_of_year").is_some();
    let every = member(entry, "every_days").is_some();
    let when = match (yearly, every) {
        (false, false) => {
            report.error(path, "needs day_of_year or every_days");
            None
        }
        (true, true) => {
            report.error(path, "has both day_of_year and every_days");
            None
        }
        (true, false) => {
            if member(entry, "first_day").is_some() {
                report.error(join(path, "first_day"), "is only for every_days");
            }
            whole(report, path, entry, "day_of_year", 0.0, f64::from(u32::MAX)).map(When::Yearly)
        }
        (false, true) => {
            let every = whole(report, path, entry, "every_days", 1.0, f64::from(u32::MAX));
            let first = match member(entry, "first_day") {
                None => Some(0),
                Some(_) => whole(report, path, entry, "first_day", 0.0, f64::from(u32::MAX)),
            };
            match (every, first) {
                (Some(every), Some(first)) => Some(When::Every { every, first }),
                _ => None,
            }
        }
    };
    let (kind, place, when) = (kind?, place?, when?);
    Some(EntryData {
        kind: kind.name.clone(),
        place,
        when,
    })
}

/// A kind of gathering, its places found.
#[derive(Clone, Debug, PartialEq)]
pub struct GatheringKind {
    /// Its name.
    pub name: String,
    /// The part of the day it takes.
    pub part: DayPart,
    /// The regions it may be held in, in the geography's order, each once.
    pub regions: Vec<RegionId>,
    /// What it is remembered as.
    pub remember: Option<EventKindId>,
    /// How it pulls those who know of it while it runs.
    pub pull: GatheringPull,
    /// What being there does, each second.
    pub there: There,
    /// For a contest, how it is entered, decided and taken (routines build 8c).
    pub contest: Option<Contest>,
    /// For a parade, its stops, march and memory (routines build 8d).
    pub parade: Option<Parade>,
}

/// A calendar entry, its kind and place found.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    kind: usize,
    region: RegionId,
    when: When,
    /// The next game-day it comes round on that has not been posted.
    next: u64,
}

/// A gathering planned or running.
#[derive(Clone, Debug, PartialEq)]
pub struct Gathering {
    /// Its number, unique in the world.
    pub id: u32,
    /// Its kind, by its place among the kinds.
    pub kind: usize,
    /// Where it is held.
    pub region: RegionId,
    /// Who scheduled it; nothing for the calendar's.
    pub host: Option<Entity>,
    /// Whether anyone may hear of it; a private one is known only to those invited.
    pub public: bool,
    /// When it starts and ends, in game seconds.
    pub starts: f64,
    pub ends: f64,
    /// For a private one, those its host means to invite, each when it next chats with them
    /// ("Those it likes most, up to a number"). Empty for a public one.
    pub invitees: Vec<Entity>,
    /// For a contest, those who have entered it, in the order they did (routines build 8c);
    /// for a parade, those who have marched in it (routines build 8d).
    pub entrants: Vec<Entity>,
    /// For a parade, its route: the places it is at in turn, each for an even share of its
    /// time (routines build 8d). Empty for any other gathering, which stays where it is.
    pub route: Vec<RegionId>,
}

impl Gathering {
    /// Whether it is running at `now`.
    pub fn running(&self, now: f64) -> bool {
        self.starts <= now && now < self.ends
    }
}

/// The world's gatherings: the kinds, the calendar, and those planned or running. A resource.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Gatherings {
    settings: Option<GatheringSettings>,
    kinds: Vec<GatheringKind>,
    calendar: Vec<Entry>,
    day: Option<Day>,
    planned: Vec<Gathering>,
    last_ended: Option<f64>,
    next_id: u32,
    /// The game time [`attend_gatherings`] last ran, for how long those there have been there.
    attended_at: Option<f64>,
    /// How the last contests came out, the newest last: up to sixteen (mine).
    results: Vec<ContestResult>,
    /// The parades that moved on this step, each with the stop it left and the one it is at
    /// now (routines build 8d), for [`lead_parades`].
    moved: Vec<(u32, RegionId, RegionId)>,
}

impl Gatherings {
    /// Finds the places of every kind and calendar entry the events document has, or returns
    /// every one that can't be found. A world with no `gatherings` section has none.
    pub fn resolve(
        events: &EventKinds,
        geography: &Geography,
        day: Option<Day>,
        affordances: &Affordances,
    ) -> Result<Gatherings, Vec<DataError>> {
        let Some(settings) = events.gatherings() else {
            return Ok(Gatherings::default());
        };
        let mut errors = Vec::new();
        let error = |errors: &mut Vec<DataError>, path: String, message: String| {
            errors.push(DataError {
                document: "events",
                path,
                message,
            });
        };
        if day.is_none() {
            error(
                &mut errors,
                "gatherings".into(),
                "needs the world document's day, whose time a gathering keeps".into(),
            );
        }
        let mut kinds = Vec::new();
        for (index, kind) in settings.kinds.iter().enumerate() {
            let mut regions = Vec::new();
            for (place_index, place) in kind.places.iter().enumerate() {
                let before = regions.len();
                for (region_index, region) in geography.regions().iter().enumerate() {
                    if region.name == *place || region.tags.iter().any(|tag| tag == place) {
                        regions.push(RegionId(region_index as u8));
                    }
                }
                if regions.len() == before {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}].where[{place_index}]"),
                        format!("no region is named or tagged `{place}`"),
                    );
                }
            }
            // With no `where`, any place; with a `room`, only those with that much space
            // (routines build 8c).
            if kind.places.is_empty() {
                regions = (0..geography.regions().len())
                    .map(|at| RegionId(at as u8))
                    .collect();
            }
            if let Some(room) = kind.room {
                regions.retain(|region| {
                    geography.regions()[usize::from(region.0)]
                        .space
                        .is_some_and(|space| space >= room)
                });
                if regions.is_empty() {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}]"),
                        format!("no place has room for {room}"),
                    );
                }
            }
            regions.sort_unstable();
            regions.dedup();
            let parade = kind.parade.as_ref().map(|parade| {
                let march = affordances
                    .all()
                    .iter()
                    .position(|act| act.action == parade.march)
                    .map(|at| AffordanceId(at as u16));
                if march.is_none() {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}].parade.march"),
                        format!("no affordance does `{}`", parade.march),
                    );
                }
                let marched = parade.marched.as_deref().and_then(|name| events.kind(name));
                if parade.marched.is_some() && marched.is_none() {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}].parade.marched"),
                        format!(
                            "no event kind is named `{}`",
                            parade.marched.as_deref().unwrap_or("")
                        ),
                    );
                }
                Parade {
                    stops: parade.stops,
                    march,
                    marched,
                }
            });
            let contest = kind.contest.as_ref().map(|contest| {
                let enter = affordances
                    .all()
                    .iter()
                    .position(|act| act.action == contest.enter)
                    .map(|at| AffordanceId(at as u16));
                if enter.is_none() {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}].contest.enter"),
                        format!("no affordance does `{}`", contest.enter),
                    );
                }
                let won = contest.won.as_deref().and_then(|name| events.kind(name));
                if contest.won.is_some() && won.is_none() {
                    error(
                        &mut errors,
                        format!("gatherings.kinds[{index}].contest.won"),
                        format!(
                            "no event kind is named `{}`",
                            contest.won.as_deref().unwrap_or("")
                        ),
                    );
                }
                Contest {
                    enter,
                    suited: contest.suited,
                    winner: contest.winner,
                    losers: contest.losers,
                    regard: contest.regard,
                    won,
                }
            });
            kinds.push(GatheringKind {
                name: kind.name.clone(),
                part: kind.part,
                regions,
                remember: kind.remember.as_deref().and_then(|name| events.kind(name)),
                pull: kind.pull,
                there: kind.there,
                contest,
                parade,
            });
        }
        let mut calendar = Vec::new();
        for (index, entry) in settings.calendar.iter().enumerate() {
            let path = format!("gatherings.calendar[{index}]");
            let Some(kind) = kinds.iter().position(|kind| kind.name == entry.kind) else {
                continue;
            };
            let region = geography
                .regions()
                .iter()
                .position(|region| region.name == entry.place)
                .map(|at| RegionId(at as u8));
            let Some(region) = region.filter(|region| kinds[kind].regions.contains(region)) else {
                error(
                    &mut errors,
                    format!("{path}.where"),
                    format!("`{}` isn't one of the kind's places", entry.place),
                );
                continue;
            };
            if let (When::Yearly(on), Some(day)) = (entry.when, day)
                && f64::from(on) >= day.year_days
            {
                error(
                    &mut errors,
                    format!("{path}.day_of_year"),
                    format!(
                        "has to be a whole number from 0 to {}, and is {on}",
                        day.year_days - 1.0
                    ),
                );
                continue;
            }
            let next = match entry.when {
                When::Yearly(on) => u64::from(on),
                When::Every { first, .. } => u64::from(first),
            };
            calendar.push(Entry {
                kind,
                region,
                when: entry.when,
                next,
            });
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(Gatherings {
            settings: Some(settings.clone()),
            kinds,
            calendar,
            day,
            planned: Vec::new(),
            last_ended: None,
            next_id: 0,
            attended_at: None,
            results: Vec::new(),
            moved: Vec::new(),
        })
    }

    /// The `gatherings` section, if the world has one.
    pub fn settings(&self) -> Option<&GatheringSettings> {
        self.settings.as_ref()
    }

    /// The kinds, in the document's order.
    pub fn kinds(&self) -> &[GatheringKind] {
        &self.kinds
    }

    /// Every gathering planned or running, in the order they were set.
    pub fn planned(&self) -> &[Gathering] {
        &self.planned
    }

    /// A gathering planned or running, by its number.
    pub fn get(&self, id: u32) -> Option<&Gathering> {
        self.planned.iter().find(|gathering| gathering.id == id)
    }

    /// Those running at `now`.
    pub fn running(&self, now: f64) -> impl Iterator<Item = &Gathering> + '_ {
        self.planned
            .iter()
            .filter(move |gathering| gathering.running(now))
    }

    /// Those running at `now` in a region.
    pub fn at(&self, region: RegionId, now: f64) -> impl Iterator<Item = &Gathering> + '_ {
        self.running(now)
            .filter(move |gathering| gathering.region == region)
    }

    /// Gives a gathering its route (routines build 8d): it is at each place in turn, from the
    /// first, for an even share of its time.
    pub fn set_route(&mut self, id: u32, route: Vec<RegionId>) {
        if let Some(gathering) = self.planned.iter_mut().find(|held| held.id == id)
            && let Some(&first) = route.first()
        {
            gathering.region = first;
            gathering.route = route;
        }
    }

    /// How the last contests came out, the newest last (routines build 8c).
    pub fn results(&self) -> &[ContestResult] {
        &self.results
    }

    /// When the last gathering ended, if one has.
    pub fn last_ended(&self) -> Option<f64> {
        self.last_ended
    }

    /// Whether a villager may plan a gathering at `now` ("One a game-week"): the world has
    /// gatherings and a day, none a villager set is planned or running, and `between_days` have
    /// passed since the last gathering ended, if one has (mine: from the start of the world
    /// one may be planned at once).
    pub fn planning_open(&self, now: f64) -> bool {
        let (Some(day), Some(settings)) = (self.day, &self.settings) else {
            return false;
        };
        if self
            .planned
            .iter()
            .any(|gathering| gathering.host.is_some())
        {
            return false;
        }
        self.last_ended
            .is_none_or(|ended| now >= ended + settings.between_days * day.seconds)
    }

    /// When a gathering of `kind` set at `now` would be: its part of the day, `ahead_days`
    /// game-days on ("Some days ahead").
    pub fn ahead(&self, kind: usize, now: f64) -> Option<(f64, f64)> {
        let (day, settings, kind) = (self.day?, self.settings.as_ref()?, self.kinds.get(kind)?);
        let on = day.at(now).day + settings.ahead_days.round().max(0.0) as u64;
        Some(part_window(&day, on, kind.part))
    }

    /// Sets a gathering, giving it its number.
    fn set(&mut self, mut gathering: Gathering) -> u32 {
        let id = self.next_id;
        gathering.id = id;
        self.next_id += 1;
        self.planned.push(gathering);
        id
    }

    /// Sets a gathering a villager hosts: of `kind`, in `region`, public or private, from
    /// `when.0` to `when.1`, with those it means to invite to a private one. Returns its number.
    /// The host is not told of it here: whatever schedules it gives the host's
    /// [`KnownGatherings`] the news.
    pub fn schedule(
        &mut self,
        kind: usize,
        region: RegionId,
        host: Entity,
        public: bool,
        when: (f64, f64),
        invitees: Vec<Entity>,
    ) -> u32 {
        self.set(Gathering {
            id: 0,
            kind,
            region,
            host: Some(host),
            public,
            starts: when.0,
            ends: when.1,
            invitees: if public { Vec::new() } else { invitees },
            entrants: Vec::new(),
            route: Vec::new(),
        })
    }

    /// Moves the gatherings on to `now`: those ended are gone, and the calendar's whose start is
    /// `ahead_days` off or nearer are posted. Returns the number and start of each posted.
    fn keep(&mut self, now: f64) -> Vec<(u32, f64)> {
        let (Some(day), Some(settings)) = (self.day, &self.settings) else {
            return Vec::new();
        };
        if !now.is_finite() {
            return Vec::new();
        }
        let mut ended = None::<f64>;
        self.planned.retain(|gathering| {
            let over = gathering.ends <= now;
            if over {
                ended = Some(ended.map_or(gathering.ends, |was| was.max(gathering.ends)));
            }
            !over
        });
        if let Some(ended) = ended {
            self.last_ended = Some(self.last_ended.map_or(ended, |was| was.max(ended)));
        }
        // A parade is at each stop of its route for an even share of its time (routines build
        // 8d, "Even stops along its time").
        self.moved.clear();
        for gathering in &mut self.planned {
            if gathering.route.is_empty() {
                continue;
            }
            let stops = gathering.route.len();
            let share = ((now - gathering.starts) / (gathering.ends - gathering.starts)).max(0.0);
            let stop = ((share * stops as f64).floor() as usize).min(stops - 1);
            let at = gathering.route[stop];
            if at != gathering.region {
                self.moved.push((gathering.id, gathering.region, at));
                gathering.region = at;
            }
        }
        let ahead = settings.ahead_days * day.seconds;
        let mut posted = Vec::new();
        for entry in &mut self.calendar {
            let part = self.kinds[entry.kind].part;
            loop {
                let (starts, ends) = part_window(&day, entry.next, part);
                if starts - ahead > now {
                    break;
                }
                if ends > now {
                    posted.push(Gathering {
                        id: 0,
                        kind: entry.kind,
                        region: entry.region,
                        host: None,
                        public: true,
                        starts,
                        ends,
                        invitees: Vec::new(),
                        entrants: Vec::new(),
                        route: Vec::new(),
                    });
                }
                entry.next += match entry.when {
                    When::Yearly(_) => day.year_days.round().max(1.0) as u64,
                    When::Every { every, .. } => u64::from(every),
                };
            }
        }
        posted
            .into_iter()
            .map(|gathering| {
                let starts = gathering.starts;
                (self.set(gathering), starts)
            })
            .collect()
    }
}

/// How many coming gatherings a mind knows of ("a mind knows up to 4", Nov 19).
pub const KNOWN: usize = 4;

/// A gathering a mind knows of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knowing {
    /// The gathering's number.
    pub id: u32,
    /// When it starts.
    pub starts: f64,
    /// Whether the mind was invited to it.
    pub invited: bool,
}

/// The coming gatherings a mind knows of, up to [`KNOWN`]. A component, which every mind has
/// where the events document has a `gatherings` section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KnownGatherings {
    list: Vec<Knowing>,
    /// The gatherings it has been at, while they are planned or running: each remembered once.
    been: Vec<u32>,
    /// The parades it has marched in, while they are planned or running: their pull keeps on it
    /// wherever it goes ("Marchers keep the pull", Nov 30).
    marched: Vec<u32>,
}

impl Component for KnownGatherings {}

impl KnownGatherings {
    /// Learns of a gathering, or of being invited to one it knows. With [`KNOWN`] already
    /// known, it forgets the one furthest off if this one is sooner, and otherwise does not
    /// take it in (mine). Returns whether it learned anything.
    pub fn learn(&mut self, id: u32, starts: f64, invited: bool) -> bool {
        if let Some(knowing) = self.list.iter_mut().find(|knowing| knowing.id == id) {
            let news = invited && !knowing.invited;
            knowing.invited |= invited;
            return news;
        }
        let new = Knowing {
            id,
            starts,
            invited,
        };
        if self.list.len() < KNOWN {
            self.list.push(new);
            return true;
        }
        let furthest = self
            .list
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.starts.total_cmp(&b.1.starts))
            .map(|(at, knowing)| (at, knowing.starts));
        match furthest {
            Some((at, latest)) if starts < latest => {
                self.list[at] = new;
                true
            }
            _ => false,
        }
    }

    /// What it knows of a gathering, by its number.
    pub fn get(&self, id: u32) -> Option<Knowing> {
        self.list.iter().copied().find(|knowing| knowing.id == id)
    }

    /// Whether it knows of a gathering.
    pub fn knows(&self, id: u32) -> bool {
        self.get(id).is_some()
    }

    /// The gatherings it knows of, in the order it learned of them.
    pub fn iter(&self) -> impl Iterator<Item = &Knowing> {
        self.list.iter()
    }

    /// How many it knows of.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether it knows of none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether it has been at a gathering while it ran.
    pub fn been(&self, id: u32) -> bool {
        self.been.contains(&id)
    }

    /// Whether it has marched in a parade (routines build 8d).
    pub fn marched(&self, id: u32) -> bool {
        self.marched.contains(&id)
    }

    /// Forgets the gatherings that are no longer planned.
    fn forget_gone(&mut self, gatherings: &Gatherings) {
        self.list
            .retain(|knowing| gatherings.get(knowing.id).is_some());
        self.been.retain(|id| gatherings.get(*id).is_some());
        self.marched.retain(|id| gatherings.get(*id).is_some());
    }
}

/// When a part of the day begins and ends on a game-day, in game seconds, by where the sun
/// stands ([`day_part`](crate::habits::day_part)): the morning from dawn to noon, the afternoon
/// to dusk, the evening to midnight and the night to the next dawn. A game-day's noon is a
/// quarter of the way through it.
pub fn part_window(day: &Day, game_day: u64, part: DayPart) -> (f64, f64) {
    let noon = (game_day as f64 + 0.25) * day.seconds;
    let half = |at: f64| f64::from(day.at(at).lit) / 2.0 * day.seconds;
    match part {
        DayPart::Morning => (noon - half(noon), noon),
        DayPart::Afternoon => (noon, noon + half(noon)),
        DayPart::Evening => (noon + half(noon), noon + day.seconds / 2.0),
        DayPart::Night => {
            let next = noon + day.seconds;
            (noon + day.seconds / 2.0, next - half(next))
        }
    }
}

/// Keeps the world's gatherings: those ended go, and the calendar's are posted ahead.
///
/// A game adds it to a step phase, in the decisions set, after `keep_habits`, **without tick
/// rates**. It needs the [`GameTime`] and [`Gatherings`] resources, and does nothing in a world
/// with no `gatherings` section.
pub fn keep_gatherings(
    (time, mut census): (Res<GameTime>, ResMut<Census>),
    mut gatherings: ResMut<Gatherings>,
    mut minds: Query<&mut KnownGatherings>,
) {
    if gatherings.settings.is_none() {
        return;
    }
    let posted = gatherings.keep(time.seconds);
    census.set_planning_open(gatherings.planning_open(time.seconds));
    // Those running, for `decide` to pull minds toward.
    let running = gatherings
        .running(time.seconds)
        .map(|gathering| Running {
            id: gathering.id,
            kind: gathering.kind,
            roams: !gathering.route.is_empty(),
            region: gathering.region,
            host: gathering.host,
            pull: gatherings.kinds[gathering.kind].pull,
            remember: gatherings.kinds[gathering.kind].remember,
        })
        .collect();
    census.set_running_gatherings(running);
    let gatherings = &*gatherings;
    // Everyone knows the calendar's ("Calendar known"); a gathering over is forgotten.
    minds.for_each(|known| {
        known.forget_gone(gatherings);
        for &(id, starts) in &posted {
            known.learn(id, starts, false);
        }
    });
}

/// A gathering running, as `decide` reads it from the census: what it pulls minds that know of
/// it with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Running {
    pub id: u32,
    pub kind: usize,
    /// Whether it moves along a route, as a parade does (routines build 8d): then it pulls only
    /// those at its place or the next place over.
    pub roams: bool,
    pub region: RegionId,
    pub host: Option<Entity>,
    pub pull: GatheringPull,
    pub remember: Option<EventKindId>,
}

/// A mind as [`attend_gatherings`] changes it.
type Attendee<'a> = (
    (Entity, Option<&'a Intent>),
    &'a Whereabouts,
    (
        Option<&'a mut SettledAt>,
        Option<&'a Pace>,
        Option<&'a mut Drives>,
        Option<&'a mut Moods>,
    ),
    Option<&'a mut Relationships>,
    Option<&'a mut KnownGatherings>,
);

/// What being at a gathering while it runs does ("Cheer, company, regard, a memory"): every
/// mind awake in its region takes the kind's `there` changes to its drives and moods for each
/// game second since the step last ran, its affection for each of the others there grows by the
/// kind's `affection` a second, and the first time it is there it remembers it as the kind's
/// `remember`. Anyone there counts, whether it knew of it or not (mine).
///
/// A game adds it to a step phase, in the decisions set, after [`keep_gatherings`] and before
/// `remember_acts`, which lays the memory down, **without tick rates**. It needs the
/// [`GameTime`], [`Census`], [`FeelingsSchema`] and [`Gatherings`] resources.
pub fn attend_gatherings(
    (time, census): (Res<GameTime>, Res<Census>),
    (schema, affordances): (Res<FeelingsSchema>, Res<Affordances>),
    mut gatherings: ResMut<Gatherings>,
    mut lived: MessageWriter<Lived>,
    mut minds: Query<Attendee<'_>>,
) {
    let now = time.seconds;
    if gatherings.settings.is_none() || !now.is_finite() {
        return;
    }
    let since = gatherings.attended_at.replace(now);
    let seconds = since.map_or(0.0, |since| (now - since).max(0.0)) as f32;
    let running: Vec<(
        u32,
        RegionId,
        There,
        Option<EventKindId>,
        Option<AffordanceId>,
    )> = gatherings
        .running(now)
        .map(|gathering| {
            let kind = &gatherings.kinds[gathering.kind];
            // What takes part: entering a contest, or marching in a parade.
            let enter = kind
                .contest
                .and_then(|contest| contest.enter)
                .or_else(|| kind.parade.and_then(|parade| parade.march));
            (
                gathering.id,
                gathering.region,
                kind.there,
                kind.remember,
                enter,
            )
        })
        .collect();
    if running.is_empty() {
        return;
    }
    // Who is at each, awake; and, at a contest, who is entering it (routines build 8c).
    let counted = |act: AffordanceId| affordances.get(act).map_or(act, |done| done.counted_as);
    let mut there: Vec<(usize, Entity)> = Vec::new();
    let mut entering: Vec<(u32, Entity)> = Vec::new();
    minds.for_each(|((entity, intent), whereabouts, ..)| {
        if census.sleeping(entity) {
            return;
        }
        for (at, (id, region, _, _, enter)) in running.iter().enumerate() {
            if whereabouts.0 == *region {
                there.push((at, entity));
                if let (Some(enter), Some(intent)) = (enter, intent)
                    && let Doing::Acting { affordance, .. } = intent.doing()
                    && counted(affordance) == counted(*enter)
                {
                    entering.push((*id, entity));
                }
            }
        }
    });
    for (id, entity) in entering {
        let Some(gathering) = gatherings.planned.iter_mut().find(|held| held.id == id) else {
            continue;
        };
        if gathering.entrants.contains(&entity) {
            continue;
        }
        gathering.entrants.push(entity);
        // A marcher remembers marching, once (routines build 8d), and keeps the parade's pull
        // ("Marchers keep the pull", Nov 30).
        let (kind, region) = (gathering.kind, gathering.region);
        if gatherings.kinds[kind].parade.is_some()
            && let Some((.., Some(known))) = minds.get_mut(entity)
            && !known.marched.contains(&id)
        {
            known.marched.push(id);
        }
        if let Some(what) = gatherings.kinds[kind]
            .parade
            .and_then(|parade| parade.marched)
        {
            lived.send(Lived {
                by: entity,
                what,
                place: region,
                who: None,
                share: 1.0,
            });
        }
    }
    for &(at, entity) in &there {
        let (id, region, effects, remember, _) = running[at];
        let Some((_, _, (settled, pace, drives, moods), relationships, known)) =
            minds.get_mut(entity)
        else {
            continue;
        };
        let (mut drives, mut moods) = (drives, moods);
        if seconds > 0.0 {
            if let Some(settled) = settled {
                settle_to(
                    now,
                    &schema,
                    pace.copied().unwrap_or_default(),
                    settled,
                    drives.as_deref_mut(),
                    moods.as_deref_mut(),
                );
            }
            if let Some(drives) = drives.as_deref_mut() {
                for (index, rate) in effects.drives.iter().enumerate() {
                    if *rate != 0.0 {
                        drives.add(index, rate * seconds);
                    }
                }
            }
            if let Some(moods) = moods.as_deref_mut() {
                for (index, rate) in effects.moods.iter().enumerate() {
                    if *rate != 0.0 {
                        moods.add(index, rate * seconds);
                    }
                }
            }
            if let Some(relationships) = relationships
                && effects.affection != 0.0
            {
                for &(other_at, other) in &there {
                    if other_at == at && other != entity {
                        relationships.adjust(
                            other,
                            Regard {
                                trust: 0.0,
                                affection: effects.affection * seconds,
                                fear: 0.0,
                            },
                        );
                    }
                }
            }
        }
        if let Some(known) = known
            && !known.been(id)
        {
            known.been.push(id);
            if let Some(what) = remember {
                lived.send(Lived {
                    by: entity,
                    what,
                    place: region,
                    who: None,
                    share: 1.0,
                });
            }
        }
    }
}

/// A mind as [`settle_contests`] reads and changes it.
type Contestant<'a> = (
    Entity,
    &'a Whereabouts,
    (
        Option<&'a mut SettledAt>,
        Option<&'a Pace>,
        Option<&'a mut Drives>,
        Option<&'a mut Moods>,
    ),
    Option<&'a Traits>,
    Option<&'a mut Relationships>,
);

/// Decides each contest as it ends (routines build 8c, "At its end, best entrant wins"): of its
/// entrants still in its place and awake, the best suited by the kind's `suited` wins, the
/// first among equals; the winner takes `winner` and remembers it as `won`, the other entrants
/// take `losers`, and everyone awake there but the winner comes to regard the winner better by
/// `regard` ("Everyone there at the end"). A contest nobody entered, or whose entrants have all
/// gone, has no winner. The result is kept ([`Gatherings::results`]).
///
/// A game adds it to a step phase, in the decisions set, after `plan_gatherings` and before
/// [`keep_gatherings`], which drops the gatherings over, **without tick rates**. It needs the
/// [`GameTime`], [`Census`], [`FeelingsSchema`] and [`Gatherings`] resources.
pub fn settle_contests(
    (time, census): (Res<GameTime>, Res<Census>),
    schema: Res<FeelingsSchema>,
    mut gatherings: ResMut<Gatherings>,
    mut lived: MessageWriter<Lived>,
    mut minds: Query<Contestant<'_>>,
) {
    let now = time.seconds;
    if gatherings.settings.is_none() || !now.is_finite() {
        return;
    }
    let over: Vec<(u32, RegionId, Contest, Vec<Entity>)> = gatherings
        .planned
        .iter()
        .filter(|gathering| gathering.ends <= now)
        .filter(|gathering| {
            !gatherings
                .results
                .iter()
                .any(|done| done.id == gathering.id)
        })
        .filter_map(|gathering| {
            gatherings.kinds[gathering.kind].contest.map(|contest| {
                (
                    gathering.id,
                    gathering.region,
                    contest,
                    gathering.entrants.clone(),
                )
            })
        })
        .collect();
    for (id, region, contest, entrants) in over {
        // Those awake there now.
        let mut there: Vec<Entity> = Vec::new();
        minds.for_each(|(entity, whereabouts, ..)| {
            if whereabouts.0 == region && !census.sleeping(entity) {
                there.push(entity);
            }
        });
        let mut winner = None::<(Entity, f32)>;
        for &entrant in entrants.iter().filter(|entrant| there.contains(entrant)) {
            let Some((_, _, (_, _, drives, _), traits, _)) = minds.get_mut(entrant) else {
                continue;
            };
            let suited = contest.suited.of(drives.as_deref(), traits);
            if winner.is_none_or(|(_, best)| suited > best) {
                winner = Some((entrant, suited));
            }
        }
        let winner = winner.map(|(entrant, _)| entrant);
        for &who in &there {
            let Some((_, _, (settled, pace, drives, moods), _, relationships)) = minds.get_mut(who)
            else {
                continue;
            };
            let change = if Some(who) == winner {
                Some(contest.winner)
            } else if entrants.contains(&who) {
                Some(contest.losers)
            } else {
                None
            };
            let (mut drives, mut moods) = (drives, moods);
            if let Some(change) = change {
                if let Some(settled) = settled {
                    settle_to(
                        now,
                        &schema,
                        pace.copied().unwrap_or_default(),
                        settled,
                        drives.as_deref_mut(),
                        moods.as_deref_mut(),
                    );
                }
                if let Some(drives) = drives.as_deref_mut() {
                    for (index, amount) in change.drives.iter().enumerate() {
                        if *amount != 0.0 {
                            drives.add(index, *amount);
                        }
                    }
                }
                if let Some(moods) = moods.as_deref_mut() {
                    for (index, amount) in change.moods.iter().enumerate() {
                        if *amount != 0.0 {
                            moods.add(index, *amount);
                        }
                    }
                }
            }
            if let (Some(winner), Some(relationships)) = (winner, relationships)
                && who != winner
                && contest.regard != Regard::default()
            {
                relationships.adjust(winner, contest.regard);
            }
        }
        if let (Some(winner), Some(what)) = (winner, contest.won) {
            lived.send(Lived {
                by: winner,
                what,
                place: region,
                who: None,
                share: 1.0,
            });
        }
        gatherings.results.push(ContestResult {
            id,
            entrants,
            winner,
        });
        if gatherings.results.len() > 16 {
            gatherings.results.remove(0);
        }
    }
}

/// A villager has finished planning a gathering: [`act`](crate::decisions::act) sends this, and
/// [`plan_gatherings`] sets the gathering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planned {
    /// Who planned it.
    pub host: Entity,
    /// The act of planning it was.
    pub affordance: AffordanceId,
}

/// A mind as [`plan_gatherings`] reads it.
type Planner<'a> = (
    Option<&'a PlaceFeelings>,
    Option<&'a Relationships>,
    Option<&'a Moods>,
    Option<&'a Traits>,
    Option<&'a mut KnownGatherings>,
);

/// Sets the gathering each villager that finished planning one has planned, while planning is
/// open, the first first (routines build 8a):
///
/// - **its kind,** the act's; **its time,** that kind's part of the day `ahead_days` game-days
///   on ("Some days ahead");
/// - **its place,** the one of the kind's the host feels best about, the first among equals ("a
///   place it likes");
/// - **public or private,** private if the act's `private` leaning comes to more than 0 ("The
///   host chooses");
/// - **for a private one, whom it invites:** those it holds the most affection for, above
///   none, up to `invite`, the first among equals (mine: nobody it feels nothing for or
///   dislikes);
/// - **and the host knows of it.**
///
/// A game adds it to a step phase, in the decisions set, after `act` and before
/// [`keep_gatherings`], **without tick rates**. It needs the [`GameTime`], [`Affordances`], [`Geography`] and
/// [`Gatherings`] resources.
pub fn plan_gatherings(
    time: Res<GameTime>,
    affordances: Res<Affordances>,
    geography: Res<Geography>,
    mut gatherings: ResMut<Gatherings>,
    mut planned: MessageReader<Planned>,
    mut minds: Query<Planner<'_>>,
) {
    let now = time.seconds;
    let Some(invite) = gatherings.settings.as_ref().map(|settings| settings.invite) else {
        return;
    };
    let finished: Vec<Planned> = planned.read().copied().collect();
    for done in finished {
        if !gatherings.planning_open(now) {
            continue;
        }
        let Some(planning) = affordances
            .get(done.affordance)
            .and_then(|act| act.gathering.as_ref())
        else {
            continue;
        };
        let Some(kind) = planning.kind else {
            continue;
        };
        let (Some(when), Some(regions)) = (
            gatherings.ahead(kind, now),
            gatherings
                .kinds()
                .get(kind)
                .map(|kind| kind.regions.clone()),
        ) else {
            continue;
        };
        let Some((places, relationships, moods, traits, known)) = minds.get_mut(done.host) else {
            continue;
        };
        let at = geography.at(now);
        let feeling = |region: RegionId| places.map_or(0.0, |places| places.feeling(region, at));
        let mut region = None::<(RegionId, f32)>;
        for candidate in regions {
            let feels = feeling(candidate);
            if region.is_none_or(|(_, best)| feels > best) {
                region = Some((candidate, feels));
            }
        }
        let Some((region, _)) = region else {
            continue;
        };
        // A parade's route: its best-liked places with room, the shortest walk round them from
        // the best liked, back to it (routines build 8d, "Places it likes, in walking order").
        let route = match gatherings.kinds().get(kind).and_then(|kind| kind.parade) {
            None => Vec::new(),
            Some(parade) => {
                let mut liked: Vec<(RegionId, f32)> = gatherings.kinds()[kind]
                    .regions
                    .iter()
                    .map(|&candidate| (candidate, feeling(candidate)))
                    .collect();
                // The best liked first, the first among equals.
                liked.sort_by(|a, b| b.1.total_cmp(&a.1));
                let stops: Vec<RegionId> = liked
                    .into_iter()
                    .take(parade.stops as usize)
                    .map(|(stop, _)| stop)
                    .collect();
                walking_order(&geography, now, &stops)
            }
        };
        let region = route.first().copied().unwrap_or(region);
        let public = planning.private.of(moods, traits) <= 0.0;
        let mut invitees = Vec::new();
        if !public && let Some(relationships) = relationships {
            let mut liked: Vec<(Entity, f32)> = relationships
                .iter()
                .filter(|(other, regard)| *other != done.host && regard.affection > 0.0)
                .map(|(other, regard)| (other, regard.affection))
                .collect();
            liked.sort_by(|a, b| b.1.total_cmp(&a.1));
            invitees = liked
                .into_iter()
                .take(invite)
                .map(|(other, _)| other)
                .collect();
        }
        let id = gatherings.schedule(kind, region, done.host, public, when, invitees);
        if !route.is_empty() {
            gatherings.set_route(id, route);
        }
        if let Some(known) = known {
            known.learn(id, when.0, false);
        }
    }
}

/// The shortest walk round `stops` from the first, back to it, by the geography's costs: every
/// order tried for up to seven stops, the first of equals kept; past that, each time the
/// nearest not yet visited (mine). One stop is a route of one.
fn walking_order(geography: &Geography, now: f64, stops: &[RegionId]) -> Vec<RegionId> {
    let Some((&first, rest)) = stops.split_first() else {
        return Vec::new();
    };
    if rest.is_empty() {
        return vec![first];
    }
    let at = geography.at(now);
    let cost = |from: RegionId, to: RegionId| -> f32 {
        if from == to {
            return 0.0;
        }
        crate::routes::route(geography, None, at, 0.0, from, to)
            .map_or(f32::INFINITY, |way| way.cost)
    };
    let tour = |order: &[RegionId]| -> f32 {
        let mut total = 0.0;
        let mut here = first;
        for &next in order {
            total += cost(here, next);
            here = next;
        }
        total + cost(here, first)
    };
    let mut best: Vec<RegionId> = rest.to_vec();
    if rest.len() <= 6 {
        // Every order, in the lexicographic order of the stops' places in `rest`.
        let mut indices: Vec<usize> = (0..rest.len()).collect();
        let mut best_cost = tour(&best);
        while next_permutation(&mut indices) {
            let order: Vec<RegionId> = indices.iter().map(|&at| rest[at]).collect();
            let cost = tour(&order);
            if cost < best_cost {
                best_cost = cost;
                best = order;
            }
        }
    } else {
        let mut left = rest.to_vec();
        let mut here = first;
        best.clear();
        while !left.is_empty() {
            let (at, _) = left
                .iter()
                .enumerate()
                .map(|(at, &next)| (at, cost(here, next)))
                .fold((0, f32::INFINITY), |held, next| {
                    if next.1 < held.1 { next } else { held }
                });
            here = left.remove(at);
            best.push(here);
        }
    }
    let mut route = vec![first];
    route.extend(best);
    route.push(first);
    route
}

/// The next permutation of `items` in lexicographic order, or false at the last.
fn next_permutation(items: &mut [usize]) -> bool {
    let Some(pivot) = (1..items.len()).rev().find(|&at| items[at - 1] < items[at]) else {
        return false;
    };
    let pivot = pivot - 1;
    let swap = (pivot + 1..items.len())
        .rev()
        .find(|&at| items[at] > items[pivot])
        .unwrap_or(pivot);
    items.swap(pivot, swap);
    items[pivot + 1..].reverse();
    true
}

/// A mind as [`lead_parades`] moves it.
type Marcher<'a> = (&'a mut Intent, &'a Whereabouts, Option<&'a PlaceFeelings>);

/// Sets on their way those marching in a parade at the stop it has just left, to the stop it is
/// at now (routines build 8d, "An act during it, following the host"): every mind there doing
/// the kind's `march` act, as counted. Those watching stay.
///
/// A game adds it to a step phase, in the decisions set, after [`keep_gatherings`], which moves
/// the parades on, **without tick rates**. It needs the [`GameTime`], [`Geography`],
/// [`DecisionSettings`], [`Affordances`] and [`Gatherings`] resources.
pub fn lead_parades(
    (time, geography): (Res<GameTime>, Res<Geography>),
    settings: Res<DecisionSettings>,
    affordances: Res<Affordances>,
    gatherings: Res<Gatherings>,
    mut minds: Query<Marcher<'_>>,
) {
    let now = time.seconds;
    if gatherings.moved.is_empty() {
        return;
    }
    let counted = |act: AffordanceId| affordances.get(act).map_or(act, |done| done.counted_as);
    let moves: Vec<(RegionId, RegionId, AffordanceId)> = gatherings
        .moved
        .iter()
        .filter_map(|&(id, from, to)| {
            let gathering = gatherings.get(id)?;
            let march = gatherings.kinds[gathering.kind].parade?.march?;
            Some((from, to, counted(march)))
        })
        .collect();
    minds.for_each(|(intent, whereabouts, places)| {
        for &(from, to, march) in &moves {
            if whereabouts.0 != from {
                continue;
            }
            if let Doing::Acting { affordance, .. } = intent.doing()
                && counted(affordance) == march
            {
                crate::intent::set_off(intent, to, now, from, &geography, &settings, places);
            }
        }
    });
}

/// Passes word of gatherings between those who chatted this step ("Each tells what it knows"):
/// each tells the other the public gatherings it knows of, and a host invites the other to its
/// private one if the other is on its list. The invited pass nothing on of a private one.
///
/// A game adds it to a step phase, in the gossip set, after `share_beliefs` and before
/// `tell_news`, which takes the note of who chatted, **without tick rates**. It needs the
/// [`GossipTally`] and [`Gatherings`] resources.
pub fn tell_gatherings(
    tally: Res<GossipTally>,
    gatherings: Res<Gatherings>,
    mut minds: Query<&mut KnownGatherings>,
) {
    if gatherings.settings.is_none() {
        return;
    }
    for &(starter, partner) in tally.met() {
        for (teller, hearer) in [(starter, partner), (partner, starter)] {
            let Some(told) = minds.get_mut(teller).map(|known| known.list.clone()) else {
                continue;
            };
            let Some(hearer_known) = minds.get_mut(hearer) else {
                continue;
            };
            for knowing in told {
                let Some(gathering) = gatherings.get(knowing.id) else {
                    continue;
                };
                if gathering.public {
                    hearer_known.learn(gathering.id, gathering.starts, false);
                } else if gathering.host == Some(teller) && gathering.invitees.contains(&hearer) {
                    hearer_known.learn(gathering.id, gathering.starts, true);
                }
            }
        }
    }
}
