//! The trait catalogue: the personality traits an NPC's temperament is drawn from.
//!
//! Decided Nov 12 (`DECISIONS.md`, "Living Minds, the trait catalogue's method" and "the trait
//! catalogue's word groups"):
//! - **A catalogue is a document.** The engine ships one and a game may load its own in the same
//!   format.
//! - **Each trait is placed on personality dimensions,** and each dimension says what it does to
//!   the 28 rates ([`Rate`]). A trait's multipliers are worked out from the two.
//! - **Balance in strength:** every trait is scaled to the same overall size of effect, so only
//!   the proportions of a placement matter.
//! - **The strength is a setting** a game can change: how far a trait's strongest multipliers
//!   move a rate.
//! - **Each trait has a group,** and a game's settings say which groups its NPCs may draw.
//! - **Balance in numbers:** a draw is among the traits the fewest living NPCs hold.
//!
//! ```json
//! {
//!   "format": 1,
//!   "source": "where the words came from",
//!   "strength": 2,
//!   "drawn": ["temperament"],
//!   "effects": { "VOL": { "fright": 0.6, "moods_fade": -0.4 }, "ENT": { "talkativeness": 1 } },
//!   "traits": [ ["grumpy", "temperament", "VOL+2 ENT-1"] ]
//! }
//! ```
//!
//! How multipliers are worked out, for one trait:
//! 1. For each rate, add up placement × effect over the trait's dimensions.
//! 2. Scale the sums so that the first 26 have a root mean square of 1. The 27th, `gullible`,
//!    and the 28th, `restlessness`, are scaled with them and don't count toward that size.
//! 3. A rate at 2 or more is multiplied by the strength, one at −2 or less divided by it, and in
//!    between it is the strength to the power of half the sum.
//!
//! Details: `docs/spec/minds.md`.

use std::collections::HashMap;

use engine_core::json::Json;
use engine_core::math;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::ResMut;
use engine_ecs::signal::Asleep;
use engine_ecs::world::World;

use crate::data::{DataError, Report, join, number};
use crate::entropy::{Entropy, NpcRng, NpcStream};
use crate::temperament::{RATES, Rate, Temper, Temperament, TraitId, set_temperament};

/// The scaled sum at which a rate is moved by the whole strength.
const FULL_AT: f64 = 2.0;

/// How many rates are balanced against each other: the twenty-six of Nov 12. A trait is scaled
/// so that these have a root mean square of 1. [`Rate::Gullible`], the twenty-seventh, is scaled
/// by the same size without counting toward it (decided Nov 14, `DECISIONS.md`, "organic
/// events, build 8"), so adding it changed no multiplier there was; and so is
/// [`Rate::Restlessness`], the twenty-eighth (decided Nov 15, "restlessness"); and so are sleep's
/// three, the twenty-ninth to the thirty-first (routines build 5, decided Nov 18).
const BALANCED: usize = 26;

/// One trait of a catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct Trait {
    name: String,
    group: String,
    /// Its group's place in the catalogue's list.
    group_index: usize,
    /// What it does to each rate, scaled to a root mean square of 1.
    shape: [f32; RATES],
    temper: Temper,
}

impl Trait {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The group it is in, such as `temperament`.
    pub fn group(&self) -> &str {
        &self.group
    }

    /// Its 28 multipliers at the catalogue's strength.
    pub fn temper(&self) -> &Temper {
        &self.temper
    }
}

/// The multipliers a shape comes to at a strength.
fn temper_of(shape: &[f32; RATES], strength: f32) -> Temper {
    let mut temper = Temper::NEUTRAL;
    for rate in Rate::ALL {
        let power = (f64::from(shape[rate.index()]) / FULL_AT).clamp(-1.0, 1.0);
        if power != 0.0 {
            temper = temper.with(rate, math::pow(f64::from(strength), power) as f32);
        }
    }
    temper
}

/// A strength as it is kept: 1 or more, and 1 if it isn't a finite number.
fn clean_strength(strength: f32) -> f32 {
    if strength.is_finite() {
        strength.max(1.0)
    } else {
        1.0
    }
}

/// The trait catalogue. A resource.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalogue {
    source: String,
    strength: f32,
    /// Every group a trait is in, in the order first met.
    groups: Vec<String>,
    /// Whether each group may be drawn.
    drawn: Vec<bool>,
    traits: Vec<Trait>,
}

impl Catalogue {
    /// The catalogue the engine ships: all 2,818 words of the open list of English personality
    /// adjectives (Condon, Coughlin & Weston 2022, CC0), each in a group and placed on eleven
    /// dimensions by the builder's judgment. A game may use it as it is, change its strength and
    /// the groups drawn, or load a document of its own with [`Catalogue::parse`].
    ///
    /// # Panics
    /// If the shipped document is wrong, which the engine's own tests rule out.
    pub fn standard() -> Catalogue {
        Catalogue::parse(include_str!("../data/traits.json"))
            .unwrap_or_else(|errors| panic!("the engine's trait catalogue is wrong: {errors:#?}"))
    }

    /// Reads a catalogue document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<Catalogue, Vec<DataError>> {
        let mut report = Report::new("traits");
        let mut catalogue = Catalogue {
            source: String::new(),
            strength: 1.0,
            groups: Vec::new(),
            drawn: Vec::new(),
            traits: Vec::new(),
        };
        let Some(Json::Object(members)) = report.document(text) else {
            return report.finish(catalogue);
        };
        report.keys(
            "",
            &members,
            &["format", "source", "strength", "drawn", "effects", "traits"],
        );
        if let Some(format) = report.required("", &members, "format")
            && number(format) != Some(1.0)
        {
            report.error("format", "has to be 1");
        }
        match report.required("", &members, "source").map(Json::as_str) {
            Some(Some(source)) => catalogue.source = source.to_owned(),
            Some(None) => report.error("source", "has to be a string"),
            None => {}
        }
        if let Some(strength) = report.required("", &members, "strength") {
            match number(strength) {
                Some(strength) if strength >= 1.0 => catalogue.strength = strength as f32,
                _ => report.error("strength", "has to be a number, 1 or more"),
            }
        }

        // What each dimension does to each rate.
        let mut dimensions: Vec<(String, [f64; RATES])> = Vec::new();
        if let Some(effects) = report.required("", &members, "effects")
            && let Some(effects) = report.object("effects", effects)
        {
            report.keys(
                "effects",
                effects,
                &effects
                    .iter()
                    .map(|(key, _)| key.as_str())
                    .collect::<Vec<_>>(),
            );
            for (dimension, does) in effects {
                let path = join("effects", dimension);
                let mut weights = [0.0; RATES];
                if let Some(does) = report.object(&path, does) {
                    for (index, (rate, weight)) in does.iter().enumerate() {
                        let at = join(&path, rate);
                        let Some(known) = Rate::named(rate) else {
                            report.error(at, "isn't one of the 28 rates a trait may multiply");
                            continue;
                        };
                        if does[..index].iter().any(|(earlier, _)| earlier == rate) {
                            report.error(at, "is written twice");
                            continue;
                        }
                        match number(weight) {
                            Some(weight) => weights[known.index()] = weight,
                            None => report.error(at, "has to be a number"),
                        }
                    }
                }
                dimensions.push((dimension.clone(), weights));
            }
        }

        // The traits.
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut placed: HashMap<Vec<(usize, i64)>, usize> = HashMap::new();
        if let Some(traits) = report.array("", &members, "traits") {
            if traits.is_empty() {
                report.error("traits", "has to list at least one trait");
            }
            for (index, entry) in traits.iter().enumerate() {
                let path = format!("traits[{index}]");
                let fields: Option<Vec<&str>> = entry
                    .as_array()
                    .filter(|fields| fields.len() == 3)
                    .and_then(|fields| fields.iter().map(Json::as_str).collect());
                let Some(fields) = fields else {
                    report.error(
                        path,
                        "has to be an array of three strings: a name, a group and a placement",
                    );
                    continue;
                };
                let (name, group, placement) = (fields[0], fields[1], fields[2]);
                if name.is_empty() || group.is_empty() {
                    report.error(&path, "has an empty name or group");
                    continue;
                }
                if let Some(first) = seen.get(name) {
                    report.error(
                        &path,
                        format!("the name \"{name}\" is already used by traits[{first}]"),
                    );
                    continue;
                }
                seen.insert(name.to_owned(), index);
                let Some(places) = read_placement(&mut report, &path, placement, &dimensions)
                else {
                    continue;
                };
                // Proportional placements are one trait: every trait is scaled to the same size.
                let divisor = places.iter().fold(0, |held, &(_, grade)| gcd(held, grade));
                let mut key: Vec<(usize, i64)> = places
                    .iter()
                    .map(|&(dimension, grade)| (dimension, grade / divisor))
                    .collect();
                key.sort_unstable();
                if let Some(&first) = placed.get(&key) {
                    let other = traits[first]
                        .as_array()
                        .and_then(|fields| fields.first())
                        .and_then(Json::as_str)
                        .unwrap_or("another trait");
                    report.error(
                        &path,
                        format!("\"{name}\" has the same multipliers as {other}: their placements are in the same proportions"),
                    );
                    continue;
                }
                let mut sums = [0.0f64; RATES];
                for &(dimension, grade) in &places {
                    for (sum, weight) in sums.iter_mut().zip(&dimensions[dimension].1) {
                        *sum += grade as f64 * weight;
                    }
                }
                let mean_square =
                    sums[..BALANCED].iter().map(|sum| sum * sum).sum::<f64>() / BALANCED as f64;
                if mean_square <= 0.0 {
                    report.error(
                        &path,
                        format!(
                            "\"{name}\" changes nothing: its dimensions do nothing to any rate"
                        ),
                    );
                    continue;
                }
                placed.insert(key, index);
                let size = math::sqrt(mean_square);
                let shape = sums.map(|sum| (sum / size) as f32);
                let group_index = match catalogue.groups.iter().position(|held| held == group) {
                    Some(at) => at,
                    None => {
                        catalogue.groups.push(group.to_owned());
                        catalogue.groups.len() - 1
                    }
                };
                catalogue.traits.push(Trait {
                    name: name.to_owned(),
                    group: group.to_owned(),
                    group_index,
                    shape,
                    temper: Temper::NEUTRAL,
                });
            }
        }

        // The groups NPCs may draw.
        catalogue.drawn = vec![false; catalogue.groups.len()];
        if let Some(drawn) = report.array("", &members, "drawn") {
            for (index, group) in drawn.iter().enumerate() {
                let path = format!("drawn[{index}]");
                match group
                    .as_str()
                    .and_then(|group| catalogue.groups.iter().position(|held| held == group))
                {
                    Some(at) => catalogue.drawn[at] = true,
                    None => report.error(
                        path,
                        format!("{} isn't a group any trait is in", group.to_text()),
                    ),
                }
            }
        }
        catalogue.set_strength(catalogue.strength);
        report.finish(catalogue)
    }

    /// How many traits there are.
    pub fn len(&self) -> usize {
        self.traits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.traits.is_empty()
    }

    /// Where the document says its words came from.
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn get(&self, which: TraitId) -> Option<&Trait> {
        self.traits.get(usize::from(which.0))
    }

    /// The trait with this name.
    pub fn named(&self, name: &str) -> Option<TraitId> {
        self.traits
            .iter()
            .position(|held| held.name == name)
            .map(|at| TraitId(at as u16))
    }

    /// A trait as the temperament an NPC would have: its number and its multipliers now.
    pub fn temperament(&self, which: TraitId) -> Option<Temperament> {
        self.get(which)
            .map(|held| Temperament::new(which, held.temper))
    }

    /// How far a trait's strongest multipliers move a rate: they multiply it by this, or divide.
    pub fn strength(&self) -> f32 {
        self.strength
    }

    /// Changes the strength, and with it every trait's multipliers. Below 1, or not a finite
    /// number, is taken as 1, at which no trait changes anything. NPCs that already have a
    /// temperament keep the multipliers they were given.
    pub fn set_strength(&mut self, strength: f32) {
        self.strength = clean_strength(strength);
        for held in &mut self.traits {
            held.temper = temper_of(&held.shape, self.strength);
        }
    }

    /// Every group a trait is in, in the order first met.
    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    /// Whether NPCs may draw traits of a group.
    pub fn draws(&self, group: &str) -> bool {
        self.groups
            .iter()
            .position(|held| held == group)
            .is_some_and(|at| self.drawn[at])
    }

    /// Says whether NPCs may draw traits of a group. False if no trait is in that group.
    pub fn set_drawn(&mut self, group: &str, drawn: bool) -> bool {
        match self.groups.iter().position(|held| held == group) {
            Some(at) => {
                self.drawn[at] = drawn;
                true
            }
            None => false,
        }
    }

    /// Draws a trait for a new NPC: one of the traits, among the groups that may be drawn, that
    /// the fewest NPCs hold by `tally`, each as likely as the others. The tally then counts it.
    /// Nothing if no group may be drawn.
    pub fn draw(&self, tally: &mut TraitTally, rng: &mut NpcRng<'_>) -> Option<Temperament> {
        let may = |held: &Trait| self.drawn[held.group_index];
        let fewest = self
            .traits
            .iter()
            .enumerate()
            .filter(|(_, held)| may(held))
            .map(|(at, _)| tally.held(TraitId(at as u16)))
            .min()?;
        let least_held: Vec<usize> = self
            .traits
            .iter()
            .enumerate()
            .filter(|(at, held)| may(held) && tally.held(TraitId(*at as u16)) == fewest)
            .map(|(at, _)| at)
            .collect();
        let which = TraitId(least_held[rng.below(least_held.len() as u32) as usize] as u16);
        tally.add(which);
        self.temperament(which)
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Reads a placement such as `VOL+2 ENT-1`: each dimension's place in the catalogue's list and
/// its signed grade.
fn read_placement(
    report: &mut Report,
    path: &str,
    placement: &str,
    dimensions: &[(String, [f64; RATES])],
) -> Option<Vec<(usize, i64)>> {
    let mut places: Vec<(usize, i64)> = Vec::new();
    let mut sound = true;
    for part in placement.split_whitespace() {
        let split = part.find(['+', '-']);
        let grade = split.and_then(|at| part[at + 1..].parse::<i64>().ok().map(|n| (at, n)));
        let Some((at, grade)) = grade.filter(|&(at, grade)| at > 0 && (1..=9).contains(&grade))
        else {
            report.error(
                path,
                format!("\"{part}\" isn't a placement: a dimension, + or -, and a whole number from 1 to 9"),
            );
            sound = false;
            continue;
        };
        let code = &part[..at];
        let Some(dimension) = dimensions.iter().position(|(name, _)| name == code) else {
            report.error(
                path,
                format!("\"{code}\" isn't one of the catalogue's dimensions"),
            );
            sound = false;
            continue;
        };
        if places.iter().any(|&(held, _)| held == dimension) {
            report.error(path, format!("names {code} twice"));
            sound = false;
            continue;
        }
        let sign = if part.as_bytes()[at] == b'-' { -1 } else { 1 };
        places.push((dimension, sign * grade));
    }
    if sound && places.is_empty() {
        report.error(path, "has an empty placement");
        sound = false;
    }
    sound.then_some(places)
}

/// How many NPCs hold each trait. A resource: [`tally_traits`] counts the living, and a draw
/// adds to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraitTally {
    held: Vec<u32>,
}

impl TraitTally {
    /// How many hold a trait.
    pub fn held(&self, which: TraitId) -> u32 {
        self.held.get(usize::from(which.0)).copied().unwrap_or(0)
    }

    /// Counts one more holder of a trait.
    pub fn add(&mut self, which: TraitId) {
        let at = usize::from(which.0);
        if self.held.len() <= at {
            self.held.resize(at + 1, 0);
        }
        self.held[at] += 1;
    }
}

/// Counts again how many living NPCs hold each trait, sleepers included, so a trait whose
/// holders have gone is drawn again.
///
/// A game adds it to a step phase: `tally_traits.in_set(...)`, without tick rates. It needs the
/// [`TraitTally`] resource.
pub fn tally_traits(
    mut tally: ResMut<TraitTally>,
    // Naming `Asleep` is what lets the query reach sleepers.
    mut npcs: Query<(&Temperament, Has<Asleep>)>,
) {
    tally.held.clear();
    npcs.for_each(|(temperament, _asleep)| tally.add(temperament.which()));
}

/// Draws a trait for an NPC from its own stream and gives it the temperament: the one call a
/// game makes when it spawns an NPC. The draw is among the traits the fewest NPCs hold.
///
/// It needs the [`Catalogue`], [`TraitTally`] and [`Entropy`] resources, and the NPC its
/// [`NpcStream`]. Nothing, with nothing changed, if any is missing, the entity is gone, no group
/// may be drawn, or the NPC's fading parts can't be settled
/// ([`set_temperament`](crate::temperament::set_temperament)).
pub fn give_temperament(world: &mut World, npc: Entity) -> Option<TraitId> {
    let mut stream: NpcStream = world.get::<NpcStream>(npc)?.clone();
    let mut tally = world.resource::<TraitTally>()?.clone();
    let temperament = {
        let catalogue = world.resource::<Catalogue>()?;
        let entropy = world.resource::<Entropy>()?;
        catalogue.draw(&mut tally, &mut entropy.rng(&mut stream))?
    };
    if !set_temperament(world, npc, temperament) {
        return None;
    }
    *world.get_mut::<NpcStream>(npc)? = stream;
    *world.resource_mut::<TraitTally>()? = tally;
    Some(temperament.which())
}
