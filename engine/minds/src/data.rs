//! The data contract: what a game supplies as data, read from JSON.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds data, step 3"):
//! - **One JSON document per asset,** read with `engine_core::json`. This module parses text it is
//!   handed; the game's loader decides where files sit.
//! - **[`WorldSchema`]:** entity kinds by name, each with the most entities of that kind the world
//!   can hold. The total sizes every NPC's known-entity set.
//! - **[`FeelingsSchema`]:** the game names its drives, moods and traits, up to 8, 8 and 16, and
//!   gives each drive and mood a rate to fade at.
//! - **[`Personalities`]:** for each NPC class, a uniform range per trait and per drive's starting
//!   level. Every class lists every trait and every drive.
//! - **Every problem at once:** a parse returns all of a document's [`DataError`]s, each with the
//!   path of the value at fault.
//!
//! Details: `docs/spec/minds.md`.

use std::fmt;

use engine_core::json::{self, Json};

use crate::day::{Day, read_day};

use crate::beliefs::BeliefRates;

/// The most drives the mind block has room for.
pub const MAX_DRIVES: usize = 8;
/// The most moods the mind block has room for.
pub const MAX_MOODS: usize = 8;
/// The most entities every kind may hold together: what a 32-bit entity number can count, less the
/// 256 numbers regions may take.
const MOST_KIND_ENTITIES: u64 = u32::MAX as u64 - 256;
/// The most traits the mind block has room for.
pub const MAX_TRAITS: usize = 16;

/// One problem in a data document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataError {
    /// The document: `world`, `feelings`, `personalities` or `geography`.
    pub document: &'static str,
    /// The value at fault, such as `kinds[2].max`. Empty for the document as a whole.
    pub path: String,
    /// What is wrong with it.
    pub message: String,
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}: {}", self.document, self.message)
        } else {
            write!(f, "{}: {}: {}", self.document, self.path, self.message)
        }
    }
}

impl std::error::Error for DataError {}

/// Collects a document's problems as it is read.
pub(crate) struct Report {
    document: &'static str,
    errors: Vec<DataError>,
}

impl Report {
    pub(crate) fn new(document: &'static str) -> Self {
        Report {
            document,
            errors: Vec::new(),
        }
    }

    pub(crate) fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(DataError {
            document: self.document,
            path: path.into(),
            message: message.into(),
        });
    }

    /// The document's top-level members, or nothing if the text isn't a JSON object.
    pub(crate) fn document(&mut self, text: &str) -> Option<Json> {
        match json::parse(text) {
            Err(error) => {
                self.error("", format!("isn't JSON: {error}"));
                None
            }
            Ok(value @ Json::Object(_)) => Some(value),
            Ok(other) => {
                self.error(
                    "",
                    format!("has to be a JSON object, and is {}", other.kind()),
                );
                None
            }
        }
    }

    /// Checks an object's keys against the ones it may have: an unknown key and a key written
    /// twice are each a problem.
    pub(crate) fn keys(&mut self, path: &str, members: &[(String, Json)], known: &[&str]) {
        for (index, (key, _)) in members.iter().enumerate() {
            if !known.contains(&key.as_str()) {
                self.error(
                    join(path, key),
                    format!("is an unknown key; the keys here are {}", known.join(", ")),
                );
            } else if members[..index].iter().any(|(earlier, _)| earlier == key) {
                self.error(join(path, key), "is written twice");
            }
        }
    }

    /// A key's value, reporting it missing.
    pub(crate) fn required<'a>(
        &mut self,
        path: &str,
        members: &'a [(String, Json)],
        key: &str,
    ) -> Option<&'a Json> {
        let found = member(members, key);
        if found.is_none() {
            self.error(join(path, key), "is missing");
        }
        found
    }

    /// A key's value as an array, reporting it missing or not an array.
    pub(crate) fn array<'a>(
        &mut self,
        path: &str,
        members: &'a [(String, Json)],
        key: &str,
    ) -> Option<&'a [Json]> {
        let value = self.required(path, members, key)?;
        let items = value.as_array();
        if items.is_none() {
            self.error(
                join(path, key),
                format!("has to be an array, and is {}", value.kind()),
            );
        }
        items
    }

    /// A value as an object's members, reporting anything else.
    pub(crate) fn object<'a>(
        &mut self,
        path: &str,
        value: &'a Json,
    ) -> Option<&'a [(String, Json)]> {
        let members = value.as_object();
        if members.is_none() {
            self.error(
                path,
                format!("has to be an object, and is {}", value.kind()),
            );
        }
        members
    }

    /// A name: a string that isn't empty and that `taken` doesn't hold yet. A good name is added
    /// to `taken` with its path, so a later use can say where it was first used.
    pub(crate) fn name(
        &mut self,
        path: String,
        value: &Json,
        taken: &mut Vec<(String, String)>,
    ) -> Option<String> {
        let Some(name) = value.as_str() else {
            self.error(path, format!("has to be a string, and is {}", value.kind()));
            return None;
        };
        if name.is_empty() {
            self.error(path, "is empty");
            return None;
        }
        if let Some((_, first)) = taken.iter().find(|(used, _)| used == name) {
            self.error(path, format!("\"{name}\" is already used by {first}"));
            return None;
        }
        taken.push((name.to_string(), path));
        Some(name.to_string())
    }

    pub(crate) fn finish<T>(self, value: T) -> Result<T, Vec<DataError>> {
        if self.errors.is_empty() {
            Ok(value)
        } else {
            Err(self.errors)
        }
    }
}

pub(crate) fn member<'a>(members: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    members
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

pub(crate) fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// A JSON number as `f64`, if it is one and is finite.
pub(crate) fn number(value: &Json) -> Option<f64> {
    match value {
        Json::Number(text) => text.parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

// --- world schema ---

/// A kind's id: its place in the world document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KindId(pub u16);

/// One kind of entity in a game's world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    /// The kind's name, such as `npc` or `item`.
    pub name: String,
    /// The most entities of this kind the world can hold.
    pub max: u32,
    /// The stock each of its things holds, if it holds one (Nov 30, "A stock that regrows"): the
    /// most it holds, and the game seconds a unit takes to regrow.
    pub stock: Option<(u32, u32)>,
}

/// The world schema: a game's entity kinds, and how many of each its world can hold.
///
/// ```json
/// { "kinds": [ { "name": "npc", "max": 1000 }, { "name": "item", "max": 200 } ] }
/// ```
///
/// Regions aren't a kind: they come from the geography document, and take the first numbers.
/// A kind's properties aren't part of it yet: they are added at the first step that needs one.
///
/// The document may also have a `day` section, which says what a game-day and a game-year are
/// and how light the days are ([`crate::day`]).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSchema {
    kinds: Vec<Kind>,
    day: Option<Day>,
}

impl WorldSchema {
    /// Reads the `world` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<WorldSchema, Vec<DataError>> {
        let mut report = Report::new("world");
        let mut kinds = Vec::new();
        let mut day = None;
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["kinds", "day"]);
            if let Some(value) = member(&members, "day") {
                day = read_day(&mut report, value);
            }
            if let Some(items) = report.array("", &members, "kinds") {
                if items.is_empty() {
                    report.error("kinds", "needs at least one kind");
                }
                if items.len() > usize::from(u16::MAX) {
                    report.error(
                        "kinds",
                        format!(
                            "has {} kinds, and a kind's id counts to {}",
                            items.len(),
                            u16::MAX
                        ),
                    );
                }
                let mut taken = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let path = format!("kinds[{index}]");
                    if let Some(kind) = read_kind(&mut report, &path, item, &mut taken) {
                        kinds.push(kind);
                    }
                }
            }
        }
        let schema = WorldSchema { kinds, day };
        if schema.entity_count() > MOST_KIND_ENTITIES {
            report.error(
                "kinds",
                format!(
                    "allow {} entities together, and entity numbers run out at {MOST_KIND_ENTITIES}",
                    schema.entity_count()
                ),
            );
        }
        report.finish(schema)
    }

    /// The game's day and year, if the document has a `day` section.
    pub fn day(&self) -> Option<Day> {
        self.day
    }

    /// The kinds, in the document's order.
    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// A kind by name.
    pub fn kind(&self, name: &str) -> Option<&Kind> {
        self.kinds.iter().find(|kind| kind.name == name)
    }

    /// A kind's id by name: its place in the document.
    pub fn kind_id(&self, name: &str) -> Option<KindId> {
        self.kinds
            .iter()
            .position(|kind| kind.name == name)
            .map(|place| KindId(place as u16))
    }

    /// The most entities the world can hold, across every kind.
    pub fn entity_count(&self) -> u64 {
        self.kinds.iter().map(|kind| u64::from(kind.max)).sum()
    }
}

fn read_kind(
    report: &mut Report,
    path: &str,
    item: &Json,
    taken: &mut Vec<(String, String)>,
) -> Option<Kind> {
    let members = report.object(path, item)?;
    report.keys(path, members, &["name", "max", "stock"]);
    let stock = match member(members, "stock") {
        None => Some(None),
        Some(value) => {
            let at = join(path, "stock");
            report.object(&at, value).and_then(|section| {
                report.keys(&at, section, &["most", "regrows_seconds"]);
                let mut whole = |key: &str| -> Option<u32> {
                    let value = report.required(&at, section, key)?;
                    let given = match value {
                        Json::Number(text) => text.parse::<u32>().ok().filter(|&n| n >= 1),
                        _ => None,
                    };
                    if given.is_none() {
                        report.error(
                            join(&at, key),
                            format!(
                                "has to be a whole number, 1 or more, and is {}",
                                value.to_text()
                            ),
                        );
                    }
                    given
                };
                let (most, regrows) = (whole("most"), whole("regrows_seconds"));
                Some(Some((most?, regrows?)))
            })
        }
    };
    let name = report
        .required(path, members, "name")
        .and_then(|value| report.name(join(path, "name"), value, taken));
    let max = report.required(path, members, "max").and_then(|value| {
        let whole = match value {
            Json::Number(text) => text.parse::<u32>().ok().filter(|&max| max >= 1),
            _ => None,
        };
        if whole.is_none() {
            report.error(
                join(path, "max"),
                format!(
                    "has to be a whole number, at least 1 and at most {}; it is {}",
                    u32::MAX,
                    item_text(value)
                ),
            );
        }
        whole
    });
    Some(Kind {
        name: name?,
        max: max?,
        stock: stock?,
    })
}

/// A value as it was written, for an error.
fn item_text(value: &Json) -> String {
    value.to_text()
}

// --- feelings ---

/// A drive or a mood: its name, and how fast it fades toward zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Fading {
    /// The name the game gave it.
    pub name: String,
    /// The rate in the spec's `v × e^(−λΔt)`, per second of game time. Zero never fades.
    pub rate_per_second: f64,
    /// For a drive, whether it fades only out of doors: it holds still while its NPC stands
    /// sheltered (`"outdoors": true`; the walkable village, map build 8, warmth). Never for a
    /// mood.
    pub outdoors: bool,
}

/// The feelings document: the drives, moods and traits a game names.
///
/// ```json
/// {
///   "drives": [ { "name": "fed", "half_life_seconds": 21600 } ],
///   "moods":  [ { "name": "irritated", "rate_per_second": 0.001 } ],
///   "traits": [ "patient", "fussy" ]
/// }
/// ```
///
/// - A **drive** is how satisfied it is, from 0 to 1, fading toward 0.
/// - A **mood** is how strongly it is felt, from 0 to 1, fading toward 0.
/// - A **trait** is how much of it an NPC has, from 0 to 1. It doesn't fade.
///
/// A drive may say `"outdoors": true`: it fades only while its NPC stands out of doors, and
/// holds still while it is sheltered (see [`crate::feelings::shelter`]).
///
/// A rate is given as `half_life_seconds` or as `rate_per_second`, never both. No two of the
/// names may match, across all three lists, since later documents use a name alone.
///
/// A mood may also say what it does to the events its NPC witnesses (decided Nov 13,
/// `DECISIONS.md`, "Living Minds Phase 1 step 2c"):
///
/// ```json
/// { "name": "afraid", "half_life_seconds": 120, "events": { "fright": 1.5, "comfort": 0.5 } }
/// ```
///
/// `fright` is what a frightening event is multiplied by when the mood is at its full 1, and
/// `comfort` the same for a pleasant one; each is 0 or more, and 1, which changes nothing, if
/// left out. Between no mood and full mood the multiplier runs evenly from 1.
///
/// A mood may also say how it catches between minds that are together (decided Nov 14,
/// `DECISIONS.md`, "organic events, build 6"):
///
/// ```json
/// { "name": "afraid", "half_life_seconds": 120, "catches": { "half_seconds": 120, "liking": 2 } }
/// ```
///
/// `half_seconds`, above 0, is how long a mind takes to close half the gap to what those with
/// it feel. `liking`, 0 or more and 0 if left out, is how much more someone liked counts: each
/// other mind counts 1 + `liking` × the affection for it.
#[derive(Clone, Debug, PartialEq)]
pub struct FeelingsSchema {
    drives: Vec<Fading>,
    moods: Vec<Fading>,
    /// What each mood does to events, mood for mood with `moods`.
    mood_events: Vec<MoodOnEvents>,
    /// How each mood catches, mood for mood with `moods`.
    mood_catches: Vec<MoodCatch>,
    /// How a crowd raises each mood, if it does, mood for mood with `moods`.
    mood_crowds: Vec<Option<MoodCrowd>>,
    traits: Vec<String>,
    /// The rate a belief of someone in sight closes on what is seen, if minds hold beliefs.
    belief_linger: Option<f64>,
    /// How sleep pressure builds and drains, and its marks, if minds sleep (routines build 4).
    sleep: Option<crate::sleep::SleepSettings>,
    /// How habits form and fade, and how many are kept, if minds keep habits (routines build 6).
    habits: Option<crate::habits::HabitSettings>,
}

/// How a crowd raises a mood (the walkable village, map build 8; decided Nov 16, "Five or more").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodCrowd {
    /// How many others in sight make a crowd: minds or the player, not things.
    pub from: u32,
    /// How much the mood rises a second with just `from` in sight; with more, that much more
    /// for each one past it.
    pub per_second: f32,
}

/// How a mood catches between minds that are together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodCatch {
    /// How fast a mind closes the gap to what those with it feel: the formula's own rate, so
    /// half the gap closes every ln 2 / rate seconds. 0 for a mood that doesn't catch.
    pub rate_per_second: f64,
    /// How much more someone liked counts: each other mind counts 1 + this × the affection.
    pub liking: f32,
}

impl MoodCatch {
    /// A mood that doesn't catch.
    pub const NONE: MoodCatch = MoodCatch {
        rate_per_second: 0.0,
        liking: 0.0,
    };
}

/// What a mood at its full 1 multiplies a witnessed event by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoodOnEvents {
    /// For a frightening event: one that lowers the feeling about its place.
    pub fright: f32,
    /// For a pleasant event: one that raises it.
    pub comfort: f32,
}

impl MoodOnEvents {
    /// A mood that changes nothing about an event.
    pub const NONE: MoodOnEvents = MoodOnEvents {
        fright: 1.0,
        comfort: 1.0,
    };
}

impl FeelingsSchema {
    /// Reads the `feelings` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<FeelingsSchema, Vec<DataError>> {
        let mut report = Report::new("feelings");
        let mut schema = FeelingsSchema {
            drives: Vec::new(),
            moods: Vec::new(),
            mood_events: Vec::new(),
            mood_catches: Vec::new(),
            mood_crowds: Vec::new(),
            traits: Vec::new(),
            belief_linger: None,
            sleep: None,
            habits: None,
        };
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys(
                "",
                &members,
                &["drives", "moods", "traits", "beliefs", "sleep", "habits"],
            );
            if let Some(value) = member(&members, "beliefs") {
                schema.belief_linger = read_beliefs(&mut report, value);
            }
            if let Some(value) = member(&members, "sleep") {
                schema.sleep = crate::sleep::read_sleep(&mut report, value);
            }
            if let Some(value) = member(&members, "habits") {
                schema.habits = crate::habits::read_habits(&mut report, value);
            }
            let mut taken = Vec::new();
            schema.drives = read_fading(
                &mut report,
                &members,
                "drives",
                MAX_DRIVES,
                &mut taken,
                None,
            );
            let mut says = Vec::new();
            schema.moods = read_fading(
                &mut report,
                &members,
                "moods",
                MAX_MOODS,
                &mut taken,
                Some(&mut says),
            );
            for (on_events, catching, crowding) in says {
                schema.mood_events.push(on_events);
                schema.mood_catches.push(catching);
                schema.mood_crowds.push(crowding);
            }
            if let Some(items) = report.array("", &members, "traits") {
                too_many(&mut report, "traits", items.len(), MAX_TRAITS);
                for (index, item) in items.iter().enumerate() {
                    let path = format!("traits[{index}]");
                    if let Some(name) = report.name(path, item, &mut taken) {
                        schema.traits.push(name);
                    }
                }
            }
        }
        report.finish(schema)
    }

    /// The drives, in the document's order, which is their order in the mind block.
    pub fn drives(&self) -> &[Fading] {
        &self.drives
    }

    /// The moods, in the document's order.
    pub fn moods(&self) -> &[Fading] {
        &self.moods
    }

    /// The traits' names, in the document's order.
    pub fn traits(&self) -> &[String] {
        &self.traits
    }

    /// How habits form and fade, and how many are kept, if the document has a `habits` section.
    pub fn habits(&self) -> Option<crate::habits::HabitSettings> {
        self.habits
    }

    /// How sleep pressure builds and drains, if the document has a `sleep` section.
    pub fn sleep(&self) -> Option<crate::sleep::SleepSettings> {
        self.sleep
    }

    /// A drive's place in the mind block, by name.
    pub fn drive(&self, name: &str) -> Option<usize> {
        self.drives.iter().position(|drive| drive.name == name)
    }

    /// A mood's place in the mind block, by name.
    pub fn mood(&self, name: &str) -> Option<usize> {
        self.moods.iter().position(|mood| mood.name == name)
    }

    /// A trait's place in the mind block, by name.
    pub fn trait_index(&self, name: &str) -> Option<usize> {
        self.traits.iter().position(|known| known == name)
    }

    /// What a mood does to the events its NPC witnesses. Nothing, for a mood that doesn't say
    /// and for one there isn't.
    pub fn mood_on_events(&self, mood: usize) -> MoodOnEvents {
        self.mood_events
            .get(mood)
            .copied()
            .unwrap_or(MoodOnEvents::NONE)
    }

    /// How beliefs change with time, if the document says minds hold beliefs of each other
    /// (decided Nov 14, `DECISIONS.md`, "organic events, build 9"): its `beliefs` section,
    ///
    /// ```json
    /// "beliefs": { "linger_half_seconds": 30 }
    /// ```
    ///
    /// with each mood's own rate for how a believed mood fades.
    pub fn belief_rates(&self) -> Option<BeliefRates> {
        let linger = self.belief_linger?;
        let mut moods = [0.0; MAX_MOODS];
        for (rate, mood) in moods.iter_mut().zip(&self.moods) {
            *rate = mood.rate_per_second as f32;
        }
        Some(BeliefRates {
            moods,
            linger: linger as f32,
        })
    }

    /// How a mood catches between minds that are together. Not at all, for a mood that doesn't
    /// say and for one there isn't.
    pub fn mood_catch(&self, mood: usize) -> MoodCatch {
        self.mood_catches
            .get(mood)
            .copied()
            .unwrap_or(MoodCatch::NONE)
    }

    /// How a crowd raises a mood (map build 8), or nothing for a mood that doesn't say and for
    /// one there isn't.
    pub fn mood_crowd(&self, mood: usize) -> Option<MoodCrowd> {
        self.mood_crowds.get(mood).copied().flatten()
    }

    /// Whether any mood rises in a crowd.
    pub fn moods_crowd(&self) -> bool {
        self.mood_crowds.iter().any(Option::is_some)
    }

    /// Whether any mood catches.
    pub fn moods_catch(&self) -> bool {
        self.mood_catches
            .iter()
            .any(|catching| catching.rate_per_second > 0.0)
    }

    /// Whether any mood does anything to events.
    pub fn moods_shape_events(&self) -> bool {
        self.mood_events.iter().any(|on| *on != MoodOnEvents::NONE)
    }

    /// What an NPC in these moods multiplies a witnessed event by: for each mood, evenly from 1
    /// at no mood to the mood's own multiplier at full mood, all multiplied together. `moods` is
    /// in the document's order, and a mood past 0 or 1 counts as that end.
    pub fn event_scale(&self, moods: &[f32], frightening: bool) -> f32 {
        self.mood_events
            .iter()
            .zip(moods)
            .fold(1.0, |scale, (on, &level)| {
                let full = if frightening { on.fright } else { on.comfort };
                scale * (1.0 + level.clamp(0.0, 1.0) * (full - 1.0))
            })
    }
}

fn too_many(report: &mut Report, path: &str, count: usize, most: usize) {
    if count > most {
        report.error(
            path,
            format!("has {count} entries, and the mind block holds at most {most}"),
        );
    }
}

/// Reads a list of fading values. `says`, given for moods, takes what each says it does to
/// events and how it catches, entry for entry with the list returned.
fn read_fading(
    report: &mut Report,
    members: &[(String, Json)],
    key: &str,
    most: usize,
    taken: &mut Vec<(String, String)>,
    mut says: Option<&mut Vec<(MoodOnEvents, MoodCatch, Option<MoodCrowd>)>>,
) -> Vec<Fading> {
    let mut list = Vec::new();
    let Some(items) = report.array("", members, key) else {
        return list;
    };
    too_many(report, key, items.len(), most);
    for (index, item) in items.iter().enumerate() {
        let path = format!("{key}[{index}]");
        let Some(entry) = report.object(&path, item) else {
            continue;
        };
        let known: &[&str] = if says.is_some() {
            &[
                "name",
                "half_life_seconds",
                "rate_per_second",
                "events",
                "catches",
                "crowded",
            ]
        } else {
            &["name", "half_life_seconds", "rate_per_second", "outdoors"]
        };
        report.keys(&path, entry, known);
        let name = report
            .required(&path, entry, "name")
            .and_then(|value| report.name(join(&path, "name"), value, taken));
        let rate = read_rate(report, &path, entry);
        let on_events = match (&says, member(entry, "events")) {
            (Some(_), Some(value)) => read_mood_on_events(report, &join(&path, "events"), value),
            _ => Some(MoodOnEvents::NONE),
        };
        let catching = match (&says, member(entry, "catches")) {
            (Some(_), Some(value)) => read_mood_catch(report, &join(&path, "catches"), value),
            _ => Some(MoodCatch::NONE),
        };
        let crowding = match (&says, member(entry, "crowded")) {
            (Some(_), Some(value)) => {
                read_mood_crowd(report, &join(&path, "crowded"), value).map(Some)
            }
            _ => Some(None),
        };
        // Only a drive may fade out of doors alone; a mood's `outdoors` is an unknown key above.
        let outdoors = match (&says, member(entry, "outdoors")) {
            (None, Some(Json::Bool(outdoors))) => Some(*outdoors),
            (None, Some(value)) => {
                report.error(
                    join(&path, "outdoors"),
                    format!("has to be true or false, and is {}", value.to_text()),
                );
                None
            }
            _ => Some(false),
        };
        if let (
            Some(name),
            Some(rate_per_second),
            Some(on_events),
            Some(catching),
            Some(outdoors),
            Some(crowding),
        ) = (name, rate, on_events, catching, outdoors, crowding)
        {
            list.push(Fading {
                name,
                rate_per_second,
                outdoors,
            });
            if let Some(says) = says.as_deref_mut() {
                says.push((on_events, catching, crowding));
            }
        }
    }
    list
}

/// Reads how a crowd raises a mood, reporting every problem in it.
fn read_mood_crowd(report: &mut Report, path: &str, value: &Json) -> Option<MoodCrowd> {
    let entry = report.object(path, value)?;
    report.keys(path, entry, &["from", "per_second"]);
    let from = report.required(path, entry, "from").and_then(|value| {
        let from =
            number(value).filter(|from| *from >= 1.0 && from.fract() == 0.0 && *from <= 1.0e6);
        if from.is_none() {
            report.error(
                join(path, "from"),
                format!(
                    "has to be a whole number, 1 or more, and is {}",
                    value.to_text()
                ),
            );
        }
        from.map(|from| from as u32)
    });
    let per_second = report
        .required(path, entry, "per_second")
        .and_then(|value| {
            let rate = number(value).filter(|rate| *rate >= 0.0 && rate.is_finite());
            if rate.is_none() {
                report.error(
                    join(path, "per_second"),
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            rate.map(|rate| rate as f32)
        });
    Some(MoodCrowd {
        from: from?,
        per_second: per_second?,
    })
}

/// Reads what a mood does to events, reporting every problem in it.
fn read_mood_on_events(report: &mut Report, path: &str, value: &Json) -> Option<MoodOnEvents> {
    let entry = report.object(path, value)?;
    report.keys(path, entry, &["fright", "comfort"]);
    let mut side = |key: &str| match member(entry, key) {
        None => Some(1.0),
        Some(value) => {
            let by = number(value).filter(|by| *by >= 0.0 && by.is_finite());
            if by.is_none() {
                report.error(
                    join(path, key),
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            by.map(|by| by as f32)
        }
    };
    let (fright, comfort) = (side("fright"), side("comfort"));
    Some(MoodOnEvents {
        fright: fright?,
        comfort: comfort?,
    })
}

/// Reads the `beliefs` section: how long a first impression lingers, as a rate.
fn read_beliefs(report: &mut Report, value: &Json) -> Option<f64> {
    let written = report.object("beliefs", value)?;
    report.keys("beliefs", written, &["linger_half_seconds"]);
    let value = report.required("beliefs", written, "linger_half_seconds")?;
    let seconds = number(value).filter(|seconds| *seconds > 0.0 && seconds.is_finite());
    if seconds.is_none() {
        report.error(
            "beliefs.linger_half_seconds",
            format!("has to be a number above 0, and is {}", value.to_text()),
        );
    }
    seconds.map(|seconds| std::f64::consts::LN_2 / seconds)
}

/// Reads how a mood catches, reporting every problem in it.
fn read_mood_catch(report: &mut Report, path: &str, value: &Json) -> Option<MoodCatch> {
    let entry = report.object(path, value)?;
    report.keys(path, entry, &["half_seconds", "liking"]);
    let rate = report
        .required(path, entry, "half_seconds")
        .and_then(|value| {
            let seconds = number(value).filter(|seconds| *seconds > 0.0 && seconds.is_finite());
            if seconds.is_none() {
                report.error(
                    join(path, "half_seconds"),
                    format!("has to be a number above 0, and is {}", value.to_text()),
                );
            }
            seconds.map(|seconds| std::f64::consts::LN_2 / seconds)
        });
    let liking = match member(entry, "liking") {
        None => Some(0.0),
        Some(value) => {
            let liking = number(value).filter(|liking| *liking >= 0.0 && liking.is_finite());
            if liking.is_none() {
                report.error(
                    join(path, "liking"),
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            liking.map(|liking| liking as f32)
        }
    };
    Some(MoodCatch {
        rate_per_second: rate?,
        liking: liking?,
    })
}

/// A rate, from a half-life or as the formula's own rate. Exactly one has to be given.
pub(crate) fn read_rate(report: &mut Report, path: &str, entry: &[(String, Json)]) -> Option<f64> {
    let half_life = member(entry, "half_life_seconds").map(|value| {
        let seconds = number(value).filter(|&seconds| seconds > 0.0);
        if seconds.is_none() {
            report.error(
                join(path, "half_life_seconds"),
                format!("has to be a number above 0, and is {}", value.to_text()),
            );
        }
        seconds.map(|seconds| std::f64::consts::LN_2 / seconds)
    });
    let rate = member(entry, "rate_per_second").map(|value| {
        let rate = number(value).filter(|&rate| rate >= 0.0);
        if rate.is_none() {
            report.error(
                join(path, "rate_per_second"),
                format!("has to be a number, 0 or more, and is {}", value.to_text()),
            );
        }
        rate
    });
    match (half_life, rate) {
        (Some(_), Some(_)) => {
            report.error(
                path,
                "gives both half_life_seconds and rate_per_second; give one",
            );
            None
        }
        (None, None) => {
            report.error(path, "needs half_life_seconds or rate_per_second");
            None
        }
        (Some(rate), None) | (None, Some(rate)) => rate,
    }
}

// --- personalities ---

/// One class of NPC: the ranges an NPC of the class draws from when it is spawned.
#[derive(Clone, Debug, PartialEq)]
pub struct PersonalityClass {
    /// The class's name, such as `villager`.
    pub name: String,
    /// The lowest and highest value of each trait, in the feelings document's trait order.
    pub traits: Vec<(f32, f32)>,
    /// The lowest and highest starting level of each drive, in the feelings document's drive
    /// order. A drive the class lacks starts, and stays, met: (1, 1).
    pub drives: Vec<(f32, f32)>,
    /// What the class has, if it says (Nov 30, "The class says what it has"); nothing means
    /// everything.
    pub has: Option<Has>,
}

/// What a class of mind has: which drives and moods, in the feelings document's order, and
/// which parts. A lacked drive stays met and a lacked mood at nothing, neither shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Has {
    pub drives: Vec<bool>,
    pub moods: Vec<bool>,
    /// Whether it chats (gossip).
    pub chats: bool,
    /// Whether it knows of and goes to gatherings.
    pub gatherings: bool,
    /// Whether it plans gatherings.
    pub planning: bool,
    /// Whether it has a home.
    pub home: bool,
}

/// The parts a class may have, as the personalities document names them.
const PARTS: [&str; 4] = ["chats", "gatherings", "planning", "home"];

fn read_has(
    report: &mut Report,
    path: &str,
    value: &Json,
    feelings: &FeelingsSchema,
) -> Option<Has> {
    let written = report.object(path, value)?;
    report.keys(path, written, &["drives", "moods", "parts"]);
    let mut names = |key: &str, what: &str, known: &[&str]| -> Option<Vec<bool>> {
        let items = report.array(path, written, key)?;
        let mut had = vec![false; known.len()];
        let mut good = true;
        for (index, item) in items.iter().enumerate() {
            let at = format!("{path}.{key}[{index}]");
            match item
                .as_str()
                .and_then(|name| known.iter().position(|held| *held == name))
            {
                Some(place) => had[place] = true,
                None => {
                    report.error(
                        at,
                        format!("{} isn't a {what} in the feelings document", item.to_text()),
                    );
                    good = false;
                }
            }
        }
        good.then_some(had)
    };
    let drive_names = feelings.drive_names();
    let mood_names = feelings.mood_names();
    let drives = names("drives", "drive", &drive_names);
    let moods = names("moods", "mood", &mood_names);
    let parts = report.array(path, written, "parts").and_then(|items| {
        let mut had = [false; PARTS.len()];
        let mut good = true;
        for (index, item) in items.iter().enumerate() {
            match item
                .as_str()
                .and_then(|name| PARTS.iter().position(|part| *part == name))
            {
                Some(place) => had[place] = true,
                None => {
                    report.error(
                        format!("{path}.parts[{index}]"),
                        "has to be one of chats, gatherings, planning and home",
                    );
                    good = false;
                }
            }
        }
        good.then_some(had)
    });
    let parts = parts?;
    Some(Has {
        drives: drives?,
        moods: moods?,
        chats: parts[0],
        gatherings: parts[1],
        planning: parts[2],
        home: parts[3],
    })
}

/// The personalities document: for each class of NPC, a uniform range per trait and per drive's
/// starting level.
///
/// ```json
/// { "classes": [ {
///     "name": "diner",
///     "traits": { "patient": [0.2, 0.9], "fussy": [0, 0.5] },
///     "drives": { "fed": [0.1, 0.4] }
/// } ] }
/// ```
///
/// Every class lists every trait and every drive. No NPC is authored one by one: an NPC that has
/// to be reliably one way gets a class of its own with narrow ranges, down to a single value.
#[derive(Clone, Debug, PartialEq)]
pub struct Personalities {
    classes: Vec<PersonalityClass>,
}

impl Personalities {
    /// Reads the `personalities` document against the game's traits and drives, or returns every
    /// problem in it.
    pub fn parse(text: &str, feelings: &FeelingsSchema) -> Result<Personalities, Vec<DataError>> {
        let mut report = Report::new("personalities");
        let mut classes = Vec::new();
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &["classes"]);
            if let Some(items) = report.array("", &members, "classes") {
                if items.is_empty() {
                    report.error("classes", "needs at least one class");
                }
                let mut taken = Vec::new();
                for (index, item) in items.iter().enumerate() {
                    let path = format!("classes[{index}]");
                    if let Some(class) = read_class(&mut report, &path, item, feelings, &mut taken)
                    {
                        classes.push(class);
                    }
                }
            }
        }
        report.finish(Personalities { classes })
    }

    /// The classes, in the document's order.
    pub fn classes(&self) -> &[PersonalityClass] {
        &self.classes
    }

    /// A class by name.
    pub fn class(&self, name: &str) -> Option<&PersonalityClass> {
        self.classes.iter().find(|class| class.name == name)
    }
}

fn read_class(
    report: &mut Report,
    path: &str,
    item: &Json,
    feelings: &FeelingsSchema,
    taken: &mut Vec<(String, String)>,
) -> Option<PersonalityClass> {
    let members = report.object(path, item)?;
    report.keys(path, members, &["name", "traits", "drives", "has"]);
    let has = match member(members, "has") {
        None => Some(None),
        Some(value) => read_has(report, &join(path, "has"), value, feelings).map(Some),
    };
    let written_name = member(members, "name").and_then(Json::as_str).unwrap_or("");
    let name = report
        .required(path, members, "name")
        .and_then(|value| report.name(join(path, "name"), value, taken));

    let trait_names: Vec<&str> = feelings.traits().iter().map(String::as_str).collect();
    let drive_names: Vec<&str> = feelings
        .drives()
        .iter()
        .map(|drive| drive.name.as_str())
        .collect();
    let section = Section {
        class_path: path,
        class_name: written_name,
        members,
    };
    let traits = read_ranges(report, &section, "traits", "trait", &trait_names);
    let has = has?;
    let drives = match &has {
        None => read_ranges(report, &section, "drives", "drive", &drive_names),
        Some(has) => read_had_ranges(report, &section, &drive_names, &has.drives),
    };
    Some(PersonalityClass {
        name: name?,
        traits: traits?,
        drives: drives?,
        has,
    })
}

/// A class's drive ranges when it says which drives it has: a range for each it has, none for
/// one it lacks, which starts met.
fn read_had_ranges(
    report: &mut Report,
    section: &Section<'_>,
    names: &[&str],
    had: &[bool],
) -> Option<Vec<(f32, f32)>> {
    let path = join(section.class_path, "drives");
    let written = report
        .required(section.class_path, section.members, "drives")
        .and_then(|value| report.object(&path, value))?;
    let mut ranges: Vec<Option<(f32, f32)>> = had
        .iter()
        .map(|&has| if has { None } else { Some((1.0, 1.0)) })
        .collect();
    let mut good = true;
    for (index, (name, value)) in written.iter().enumerate() {
        let range_path = join(&path, name);
        if written[..index].iter().any(|(earlier, _)| earlier == name) {
            report.error(range_path, "is written twice");
            good = false;
            continue;
        }
        let Some(place) = names.iter().position(|known| known == name) else {
            report.error(range_path, "isn't a drive in the feelings document");
            good = false;
            continue;
        };
        if !had[place] {
            report.error(
                range_path,
                format!("class \"{}\" lacks this drive", section.class_name),
            );
            good = false;
            continue;
        }
        ranges[place] = read_range(report, range_path, value);
    }
    for (place, range) in ranges.iter().enumerate() {
        if range.is_none() && had[place] {
            report.error(
                path.clone(),
                format!(
                    "class \"{}\" gives no range for the drive \"{}\"",
                    section.class_name, names[place]
                ),
            );
            good = false;
        }
    }
    if !good {
        return None;
    }
    ranges.into_iter().collect()
}

/// The class a section of ranges is read from.
struct Section<'a> {
    class_path: &'a str,
    class_name: &'a str,
    members: &'a [(String, Json)],
}

/// One section of a class: a range for each of `names`, written under `key`. A name that is left
/// out, one that isn't in `names`, and one written twice are each a problem.
fn read_ranges(
    report: &mut Report,
    section: &Section<'_>,
    key: &str,
    what: &str,
    names: &[&str],
) -> Option<Vec<(f32, f32)>> {
    let path = join(section.class_path, key);
    let written = report
        .required(section.class_path, section.members, key)
        .and_then(|value| report.object(&path, value))?;

    let mut ranges: Vec<Option<(f32, f32)>> = vec![None; names.len()];
    let mut given = vec![false; names.len()];
    for (index, (name, value)) in written.iter().enumerate() {
        let range_path = join(&path, name);
        if written[..index].iter().any(|(earlier, _)| earlier == name) {
            report.error(range_path, "is written twice");
            continue;
        }
        let Some(place) = names.iter().position(|known| known == name) else {
            report.error(
                range_path,
                format!("isn't a {what} in the feelings document"),
            );
            continue;
        };
        given[place] = true;
        ranges[place] = read_range(report, range_path, value);
    }
    for (place, given) in given.iter().enumerate() {
        if !given {
            report.error(
                path.clone(),
                format!(
                    "class \"{}\" gives no range for the {what} \"{}\"",
                    section.class_name, names[place]
                ),
            );
        }
    }
    ranges.into_iter().collect()
}

/// One range: two numbers from 0 to 1, the lowest then the highest.
fn read_range(report: &mut Report, path: String, value: &Json) -> Option<(f32, f32)> {
    let pair = match value.as_array() {
        Some([Json::Number(low), Json::Number(high)]) => low
            .parse::<f32>()
            .ok()
            .zip(high.parse::<f32>().ok())
            .filter(|(low, high)| low.is_finite() && high.is_finite()),
        _ => None,
    };
    let Some((low, high)) = pair else {
        report.error(
            path,
            format!(
                "has to be two numbers, the lowest then the highest, and is {}",
                value.to_text()
            ),
        );
        return None;
    };
    if !(0.0..=1.0).contains(&low) || !(0.0..=1.0).contains(&high) {
        report.error(
            path,
            format!("has to stay within 0 to 1, and is {}", value.to_text()),
        );
        return None;
    }
    if low > high {
        report.error(
            path,
            format!(
                "has its lowest value above its highest: {}",
                value.to_text()
            ),
        );
        return None;
    }
    Some((low, high))
}

/// Numbers given to named values, such as `"drives": { "fed": 0.6 }`: one for each name written,
/// placed by the name's position in `names`. Leaving the section out means all zeros. A name that
/// isn't in `names` and a name written twice are each a problem. With `within`, each number has to
/// lie in that range.
pub(crate) fn read_named<const N: usize>(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    key: &str,
    what: &str,
    names: &[&str],
    within: Option<(f64, f64)>,
) -> Option<[f32; N]> {
    let mut changes = [0.0; N];
    let Some(value) = member(entry, key) else {
        return Some(changes);
    };
    let section_path = join(path, key);
    let written = report.object(&section_path, value)?;
    let mut good = true;
    for (index, (name, value)) in written.iter().enumerate() {
        let change_path = join(&section_path, name);
        if written[..index].iter().any(|(earlier, _)| earlier == name) {
            report.error(change_path, "is written twice");
            good = false;
            continue;
        }
        let Some(place) = names.iter().position(|known| known == name) else {
            report.error(
                change_path,
                format!("isn't a {what} in the feelings document"),
            );
            good = false;
            continue;
        };
        let given = number(value)
            .filter(|given| within.is_none_or(|(low, high)| (low..=high).contains(given)));
        match given {
            Some(given) if place < N => changes[place] = given as f32,
            Some(_) => {}
            None => {
                let wanted = match within {
                    Some((low, high)) => format!("a number from {low} to {high}"),
                    None => "a number".to_string(),
                };
                report.error(
                    change_path,
                    format!("has to be {wanted}, and is {}", value.to_text()),
                );
                good = false;
            }
        }
    }
    good.then_some(changes)
}

impl FeelingsSchema {
    /// The drives' names, in order.
    pub(crate) fn drive_names(&self) -> Vec<&str> {
        self.drives
            .iter()
            .map(|drive| drive.name.as_str())
            .collect()
    }

    /// The moods' names, in order.
    pub(crate) fn mood_names(&self) -> Vec<&str> {
        self.moods.iter().map(|mood| mood.name.as_str()).collect()
    }
}

impl FeelingsSchema {
    /// The traits' names, in order.
    pub(crate) fn trait_names(&self) -> Vec<&str> {
        self.traits.iter().map(String::as_str).collect()
    }
}

/// A key's value as a finite number, reporting it missing or not a number. With `within`, it has
/// to lie in that range; `what` says so in words, such as "0 or more".
pub(crate) fn read_number(
    report: &mut Report,
    members: &[(String, Json)],
    key: &str,
    within: impl Fn(f64) -> bool,
    what: &str,
) -> Option<f64> {
    let value = report.required("", members, key)?;
    let given = number(value).filter(|&given| within(given));
    if given.is_none() {
        report.error(key, format!("has to be {what}, and is {}", value.to_text()));
    }
    given
}
