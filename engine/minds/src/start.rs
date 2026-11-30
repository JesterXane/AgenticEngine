//! The start document: what a game's world begins with.
//!
//! Decided Nov 10 and 11 (`DECISIONS.md`, "Living Minds known entities, step 7" and "Living Minds
//! decisions, step 10"). So far it holds:
//! - **the named entities per kind,** which is what numbering them needs;
//! - **homes:** where a named entity is usually found, which is what an NPC's hope of finding it
//!   somewhere rests on.
//!
//! - **what each entity knows at the start** and **who regards whom**, added for the showcase village
//!   (`DECISIONS.md`, "Living Minds showcase, step 17").
//! - **each NPC's start state** (`people`): its house or none, and any starting value it begins
//!   with in place of a drawn one; and **housemates' fondness** (`housemates`), the ranges their
//!   trust and affection toward each other are drawn from (routines build 3, Nov 15 and 18).
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_ecs::entity::Entity;

use crate::data::{DataError, Report, WorldSchema, join, member, number};
use crate::geography::{Geography, RegionId};
use crate::known::{EntityNumbers, KnownEntities};
use crate::relationships::{Regard, Relationships, SLOTS};

/// The start document.
///
/// ```json
/// {
///   "entities": { "npc": ["ada", "bob"], "stall": ["bakery"] },
///   "homes": { "bakery": "market", "ada": "mill" },
///   "knows": { "npc": ["market", "bakery"], "ada": ["ford"] },
///   "relationships": [
///     { "of": "ada", "toward": "bob", "trust": 0.6, "affection": 0.5 },
///     { "between": ["bob", "cal"], "trust": 0.4, "fear": 0 }
///   ]
/// }
/// ```
///
/// - Each key under `entities` is a kind from the world document, and its list names that kind's
///   entities. An entity's place in its list fixes its number for the whole game, so a new name
///   goes at the end. No two entities share a name, across kinds, and none shares a region's.
/// - `homes` is optional. Each key is a named entity and its value the region it is usually found
///   in. An entity may have no home.
/// - `knows` is optional. Each key is a kind, for every entity of it, or one entity's name; its
///   value lists regions and entities by name. An entity also knows its home region and everyone
///   it has a relationship with.
/// - `relationships` is optional. `of` and `toward` is one way; `between` is the same both ways.
///   `trust`, `affection` and `fear` are each 0 to 1, and 0 if left out. An entity has at most
///   [`SLOTS`], the relationship slots it has.
#[derive(Clone, Debug, PartialEq)]
pub struct StartState {
    /// Each kind with named entities, and their names in the document's order.
    entities: Vec<(String, Vec<String>)>,
    /// Where each named entity that has a home is usually found.
    homes: Vec<(String, RegionId)>,
    /// What each kind, and each entity by name, is listed as knowing.
    knows: Vec<(String, KnownAtStart)>,
    /// Who regards whom, one way each, in the document's order.
    relationships: Vec<(String, String, Regard)>,
    /// The ranges housemates' starting trust and affection toward each other are drawn from.
    housemates: Option<Housemates>,
    /// Each NPC's start state, by name, in the document's order.
    people: Vec<(String, PersonStart)>,
}

/// The kind a house is (routines build 3, Nov 18, "A thing in the world").
pub const HOUSE_KIND: &str = "house";

/// The ranges housemates' starting trust and affection toward each other are drawn from, each
/// from its low to its high, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Housemates {
    pub trust: (f32, f32),
    pub affection: (f32, f32),
}

/// One NPC's start state: where it lives, and the starting values it begins with in place of
/// drawn ones (routines build 3, Nov 18, "Home and any starting value"). Nothing in it steers
/// the NPC once the game runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersonStart {
    /// Its house by name: `None` if the start state doesn't say, `Some(None)` if it has none.
    pub house: Option<Option<String>>,
    /// Drives, moods and traits by name, each 0 to 1. The names are checked against the feelings
    /// document when the world is loaded.
    pub drives: Vec<(String, f32)>,
    pub moods: Vec<(String, f32)>,
    pub traits: Vec<(String, f32)>,
    /// How it feels about places, each −1 to 1.
    pub places: Vec<(RegionId, f32)>,
    /// Its sleep pressure, 0 to 1 (routines build 4), if the start state sets it.
    pub sleep: Option<f32>,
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
        let mut knows = Vec::new();
        let mut relationships = Vec::new();
        let mut housemates = None;
        let mut people = Vec::new();
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys(
                "",
                &members,
                &[
                    "entities",
                    "homes",
                    "knows",
                    "relationships",
                    "housemates",
                    "people",
                ],
            );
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
            if let Some(value) = member(&members, "knows")
                && let Some(written) = report.object("knows", value)
            {
                knows = read_knows(&mut report, written, &entities, world, geography);
            }
            if let Some(value) = member(&members, "relationships") {
                relationships = read_relationships(&mut report, value, &entities);
            }
            if let Some(value) = member(&members, "housemates")
                && let Some(written) = report.object("housemates", value)
            {
                housemates = Some(read_housemates(&mut report, written));
            }
            if let Some(value) = member(&members, "people")
                && let Some(written) = report.object("people", value)
            {
                people = read_people(&mut report, written, &entities, geography);
            }
        }
        report.finish(StartState {
            entities,
            homes,
            knows,
            relationships,
            housemates,
            people,
        })
    }

    /// The ranges housemates' starting fondness is drawn from, if the document gives them.
    pub fn housemates(&self) -> Option<Housemates> {
        self.housemates
    }

    /// A named NPC's start state, if the document gives it one.
    pub fn person(&self, name: &str) -> Option<&PersonStart> {
        self.people
            .iter()
            .find(|(named, _)| named == name)
            .map(|(_, person)| person)
    }

    /// Every NPC's start state, in the document's order.
    pub fn people(&self) -> &[(String, PersonStart)] {
        &self.people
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

/// The `housemates` section: a range for trust and one for affection.
fn read_housemates(report: &mut Report, written: &[(String, Json)]) -> Housemates {
    report.keys("housemates", written, &["trust", "affection"]);
    let mut range = |key: &str| -> (f32, f32) {
        let path = join("housemates", key);
        let Some(value) = member(written, key) else {
            report.error(path, "is missing");
            return (0.0, 0.0);
        };
        let pair: Option<Vec<f64>> = value
            .as_array()
            .filter(|items| items.len() == 2)
            .and_then(|items| items.iter().map(number).collect());
        match pair {
            Some(pair)
                if (0.0..=1.0).contains(&pair[0])
                    && (0.0..=1.0).contains(&pair[1])
                    && pair[0] <= pair[1] =>
            {
                (pair[0] as f32, pair[1] as f32)
            }
            _ => {
                report.error(
                    path,
                    format!(
                        "has to be a low and a high from 0 to 1, the low first, and is {}",
                        value.to_text()
                    ),
                );
                (0.0, 0.0)
            }
        }
    };
    let trust = range("trust");
    let affection = range("affection");
    Housemates { trust, affection }
}

/// Reads an object of names to numbers from `low` to 1, naming each problem at its path.
fn read_values(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    key: &str,
    low: f64,
) -> Vec<(String, f32)> {
    let Some(value) = member(entry, key) else {
        return Vec::new();
    };
    let section = join(path, key);
    let Some(items) = report.object(&section, value) else {
        return Vec::new();
    };
    let mut read = Vec::new();
    for (item, given) in items {
        match number(given).filter(|given| (low..=1.0).contains(given)) {
            Some(given) => read.push((item.clone(), given as f32)),
            None => report.error(
                join(&section, item),
                format!("has to be from {low} to 1, and is {}", given.to_text()),
            ),
        }
    }
    read
}

/// The `people` section: each named NPC's start state.
fn read_people(
    report: &mut Report,
    written: &[(String, Json)],
    entities: &[(String, Vec<String>)],
    geography: &Geography,
) -> Vec<(String, PersonStart)> {
    let kind_of = |name: &str| {
        entities
            .iter()
            .find(|(_, names)| names.iter().any(|named| named == name))
            .map(|(kind, _)| kind.as_str())
    };
    let mut people = Vec::new();
    for (name, value) in written {
        let path = join("people", name);
        if kind_of(name).is_none() {
            report.error(path, "isn't a named entity in the start document");
            continue;
        }
        let Some(entry) = report.object(&path, value) else {
            continue;
        };
        report.keys(
            &path,
            entry,
            &["house", "drives", "moods", "traits", "places", "sleep"],
        );
        let mut person = PersonStart::default();
        if let Some(house) = member(entry, "house") {
            match house {
                Json::Null => person.house = Some(None),
                // Any named thing, a house or a den (Nov 30, "A den in the wood"); that it is no
                // mind is checked with the personalities (`Loaded::parse`).
                Json::Str(house) if kind_of(house).is_some() => {
                    person.house = Some(Some(house.clone()));
                }
                other => report.error(
                    join(&path, "house"),
                    format!(
                        "has to be something named in the start document, or null, and is {}",
                        other.to_text()
                    ),
                ),
            }
        }
        if let Some(value) = member(entry, "sleep") {
            match number(value).filter(|pressure| (0.0..=1.0).contains(pressure)) {
                Some(pressure) => person.sleep = Some(pressure as f32),
                None => report.error(
                    join(&path, "sleep"),
                    format!("has to be a number from 0 to 1, and is {}", value.to_text()),
                ),
            }
        }
        person.drives = read_values(report, &path, entry, "drives", 0.0);
        person.moods = read_values(report, &path, entry, "moods", 0.0);
        person.traits = read_values(report, &path, entry, "traits", 0.0);
        for (region, feeling) in read_values(report, &path, entry, "places", -1.0) {
            match geography.region(&region) {
                Some(id) => person.places.push((id, feeling)),
                None => report.error(
                    join(&join(&path, "places"), &region),
                    "isn't a region in the geography",
                ),
            }
        }
        people.push((name.clone(), person));
    }
    people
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

/// What an entity knows when the game begins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownAtStart {
    /// The regions it knows, in the geography's order.
    pub regions: Vec<RegionId>,
    /// The entities it knows, by name, in the order the document gives them.
    pub entities: Vec<String>,
}

impl KnownAtStart {
    fn add_region(&mut self, region: RegionId) {
        if !self.regions.contains(&region) {
            self.regions.push(region);
            self.regions.sort_unstable_by_key(|region| region.0);
        }
    }

    fn add_entity(&mut self, name: &str) {
        if !self.entities.iter().any(|known| known == name) {
            self.entities.push(name.to_owned());
        }
    }

    fn add(&mut self, other: &KnownAtStart) {
        for &region in &other.regions {
            self.add_region(region);
        }
        for name in &other.entities {
            self.add_entity(name);
        }
    }
}

impl StartState {
    /// The kind a named entity is of.
    fn kind_of(&self, name: &str) -> Option<&str> {
        self.entities
            .iter()
            .find(|(_, names)| names.iter().any(|listed| listed == name))
            .map(|(kind, _)| kind.as_str())
    }

    /// What a named entity knows when the game begins: what its kind is listed as knowing, what
    /// it is listed as knowing itself, its home region, and everyone it has a relationship
    /// toward. Nothing for a name the document doesn't have.
    pub fn knows(&self, name: &str) -> KnownAtStart {
        let mut known = KnownAtStart::default();
        let Some(kind) = self.kind_of(name) else {
            return known;
        };
        for subject in [kind, name] {
            if let Some((_, listed)) = self.knows.iter().find(|(key, _)| key == subject) {
                known.add(listed);
            }
        }
        if let Some(home) = self.home(name) {
            known.add_region(home);
        }
        for (other, _) in self.relationships_of(name) {
            known.add_entity(other);
        }
        known
    }

    /// What a named entity knows when the game begins, as the component a game gives it.
    pub fn known_entities(&self, name: &str, numbers: &EntityNumbers) -> KnownEntities {
        let listed = self.knows(name);
        let mut known = KnownEntities::new(numbers);
        for region in listed.regions {
            if let Some(number) = numbers.of_region(region) {
                known.learn(number);
            }
        }
        for entity in &listed.entities {
            if let Some(number) = numbers.named(entity) {
                known.learn(number);
            }
        }
        known
    }

    /// How a named entity regards others when the game begins: each one's name and the regard,
    /// in the document's order.
    pub fn relationships_of(&self, name: &str) -> Vec<(&str, Regard)> {
        self.relationships
            .iter()
            .filter(|(of, _, _)| of == name)
            .map(|(_, toward, regard)| (toward.as_str(), *regard))
            .collect()
    }

    /// A named entity's relationships as the component a game gives it. Relationships are kept
    /// by entity handle, so the game calls this once it has spawned everyone, with `entity_of`
    /// giving the handle it spawned for a name. A name it gives no handle for is left out.
    pub fn relationships(
        &self,
        name: &str,
        entity_of: impl Fn(&str) -> Option<Entity>,
    ) -> Relationships {
        let mut held = Relationships::default();
        for (other, regard) in self.relationships_of(name) {
            if let Some(entity) = entity_of(other) {
                held.set(entity, regard);
            }
        }
        held
    }
}

/// Whether the document names an entity so.
fn is_named(entities: &[(String, Vec<String>)], name: &str) -> bool {
    entities
        .iter()
        .any(|(_, names)| names.iter().any(|listed| listed == name))
}

/// The `knows` section: what each kind, and each entity by name, is listed as knowing.
fn read_knows(
    report: &mut Report,
    written: &[(String, Json)],
    entities: &[(String, Vec<String>)],
    world: &WorldSchema,
    geography: &Geography,
) -> Vec<(String, KnownAtStart)> {
    let mut knows = Vec::new();
    for (index, (subject, value)) in written.iter().enumerate() {
        let path = join("knows", subject);
        if written[..index]
            .iter()
            .any(|(earlier, _)| earlier == subject)
        {
            report.error(path, "is written twice");
            continue;
        }
        let (kind, entity) = (world.kind(subject).is_some(), is_named(entities, subject));
        if kind && entity {
            report.error(
                path,
                "is both a kind and an entity's name, so it isn't clear which is meant",
            );
            continue;
        }
        if !kind && !entity {
            report.error(path, "isn't a kind or a named entity");
            continue;
        }
        let Some(items) = value.as_array() else {
            report.error(
                path,
                format!("has to be an array of names, and is {}", value.kind()),
            );
            continue;
        };
        let mut listed = KnownAtStart::default();
        for (place, item) in items.iter().enumerate() {
            let item_path = format!("{path}[{place}]");
            let Some(name) = item.as_str() else {
                report.error(
                    item_path,
                    format!("has to be a name, and is {}", item.kind()),
                );
                continue;
            };
            if let Some(region) = geography.region(name) {
                listed.add_region(region);
            } else if is_named(entities, name) {
                listed.add_entity(name);
            } else {
                report.error(
                    item_path,
                    format!("\"{name}\" isn't a region or a named entity"),
                );
            }
        }
        knows.push((subject.clone(), listed));
    }
    knows
}

/// A count as its place in a row: 33 as `33rd`.
fn ordinal(count: usize) -> String {
    let suffix = match (count % 10, count % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{count}{suffix}")
}

/// One of a relationship's two names, reporting one the document doesn't have.
fn read_party(
    report: &mut Report,
    path: &str,
    value: &Json,
    entities: &[(String, Vec<String>)],
) -> Option<String> {
    match value.as_str() {
        Some(name) if is_named(entities, name) => Some(name.to_owned()),
        _ => {
            report.error(
                path,
                format!("{} isn't a named entity in this document", value.to_text()),
            );
            None
        }
    }
}

/// A feeling under `key`: from 0 to 1, and 0 if the key is left out.
fn read_feeling(report: &mut Report, path: &str, entry: &[(String, Json)], key: &str) -> f32 {
    let Some(value) = member(entry, key) else {
        return 0.0;
    };
    match number(value).filter(|given| (0.0..=1.0).contains(given)) {
        Some(given) => given as f32,
        None => {
            report.error(
                join(path, key),
                format!("has to be from 0 to 1, and is {}", value.to_text()),
            );
            0.0
        }
    }
}

/// The one-way relationships an entry gives: one for `of` and `toward`, two for `between`.
fn read_pairs(
    report: &mut Report,
    path: &str,
    entry: &[(String, Json)],
    entities: &[(String, Vec<String>)],
) -> Vec<(String, String)> {
    match (
        member(entry, "of"),
        member(entry, "toward"),
        member(entry, "between"),
    ) {
        (Some(of), Some(toward), None) => {
            let of = read_party(report, &join(path, "of"), of, entities);
            let toward = read_party(report, &join(path, "toward"), toward, entities);
            of.zip(toward).into_iter().collect()
        }
        (None, None, Some(between)) => match between.as_array() {
            Some([first, second]) => {
                let between_path = join(path, "between");
                let first = read_party(report, &between_path, first, entities);
                let second = read_party(report, &between_path, second, entities);
                match first.zip(second) {
                    Some((first, second)) if first == second => vec![(first, second)],
                    Some((first, second)) => {
                        vec![(first.clone(), second.clone()), (second, first)]
                    }
                    None => Vec::new(),
                }
            }
            _ => {
                report.error(join(path, "between"), "has to be an array of two names");
                Vec::new()
            }
        },
        _ => {
            report.error(path, "needs `of` and `toward`, or `between`");
            Vec::new()
        }
    }
}

/// The `relationships` section: who regards whom, one way each.
fn read_relationships(
    report: &mut Report,
    value: &Json,
    entities: &[(String, Vec<String>)],
) -> Vec<(String, String, Regard)> {
    let Some(items) = value.as_array() else {
        report.error(
            "relationships",
            format!("has to be an array, and is {}", value.kind()),
        );
        return Vec::new();
    };
    let mut relationships: Vec<(String, String, Regard)> = Vec::new();
    // Where each one-way relationship was first given, to say so when it is given again.
    let mut given: Vec<(String, String, usize)> = Vec::new();
    for (place, item) in items.iter().enumerate() {
        let path = format!("relationships[{place}]");
        let Some(entry) = report.object(&path, item) else {
            continue;
        };
        report.keys(
            &path,
            entry,
            &["of", "toward", "between", "trust", "affection", "fear"],
        );
        let regard = Regard {
            trust: read_feeling(report, &path, entry, "trust"),
            affection: read_feeling(report, &path, entry, "affection"),
            fear: read_feeling(report, &path, entry, "fear"),
        };
        for (of, toward) in read_pairs(report, &path, entry, entities) {
            if of == toward {
                report.error(
                    path.clone(),
                    format!("is {of}'s relationship toward itself"),
                );
                continue;
            }
            if let Some((_, _, first)) = given
                .iter()
                .find(|(given_of, given_toward, _)| *given_of == of && *given_toward == toward)
            {
                report.error(
                    path.clone(),
                    format!("{of} toward {toward} is already given by relationships[{first}]"),
                );
                continue;
            }
            let held = given
                .iter()
                .filter(|(given_of, _, _)| *given_of == of)
                .count();
            if held >= SLOTS {
                report.error(
                    path.clone(),
                    format!(
                        "is {of}'s {} relationship, and an entity has {SLOTS} slots for them",
                        ordinal(held + 1)
                    ),
                );
                continue;
            }
            given.push((of.clone(), toward.clone(), place));
            relationships.push((of, toward, regard));
        }
    }
    relationships
}
