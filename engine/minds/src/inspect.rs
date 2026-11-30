//! The mind inspector's headless half (`DECISIONS.md`, "Living Minds mind inspector, step 15").
//!
//! - [`inspect`] opens one NPC's mind as plain data, a [`MindView`]: who and where it is, its
//!   feelings as of now, the regions it knows and how it feels about them, its relationships,
//!   episodes and last choices, in the game's own names.
//! - [`MindView::lines`] is the view as text, for a panel, and [`MindView::to_json`] as JSON, for
//!   an agent.
//! - [`survey_place_feelings`] works out the village's mean feeling about each region, for a
//!   heatmap with no NPC open.
//!
//! Nothing here draws, and nothing here changes a mind. The overlay that draws a view is the
//! `engine-minds-overlay` crate.

use engine_core::json::Json;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::Asleep;
use engine_ecs::world::World;

use crate::affordances::Affordances;
use crate::beliefs::Beliefs;
use crate::catalogue::Catalogue;
use crate::data::FeelingsSchema;
use crate::decisions::{Choice, Doing, Intent, Outcome};
use crate::episodes::Episodes;
use crate::events::EventKinds;
use crate::feelings::{Drives, GameTime, Moods, SettledAt, Traits, settle_to};
use crate::geography::{Geography, RegionId};
use crate::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use crate::pace::Pace;
use crate::places::{PlaceFeelings, Whereabouts};
use crate::relationships::{Regard, Relationships};
use crate::senses::{Percepts, Player};
use crate::sleep::Sleep;
use crate::temperament::Temperament;
use crate::tiers::{MindTier, Tier};
use crate::trace::ChoiceTrace;

/// The set the inspector's systems go in.
pub const INSPECTOR_SET: &str = "minds.inspector";

/// How an NPC feels about one region.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceView {
    pub region: RegionId,
    pub name: String,
    /// From −1, frightening, to 1, as of now.
    pub feeling: f32,
}

/// How an NPC regards someone.
#[derive(Clone, Debug, PartialEq)]
pub struct RelationshipView {
    pub who: String,
    pub regard: Regard,
}

/// How many relationships a view lists in words before it counts the rest. A mind holds up to
/// 32, and since Nov 14 every act seen opens one.
pub const RELATIONSHIPS_LISTED: usize = 6;

/// How many beliefs a view lists in words before it counts the rest: the ones longest
/// unrefreshed, which are the ones that may be out of date.
pub const BELIEFS_LISTED: usize = 5;

/// How many relationships and how many beliefs the short form of a view lists
/// ([`MindView::brief`]).
pub const BRIEFLY_LISTED: usize = 3;

/// What an NPC believes of someone: how they were when it last saw or heard, as of now.
#[derive(Clone, Debug, PartialEq)]
pub struct BeliefView {
    pub who: String,
    /// Game seconds since the sighting the belief rests on.
    pub since: f64,
    /// Each mood it believes them to feel, by name, as it has faded since.
    pub moods: Vec<(String, f32)>,
    /// How well it believes each of their needs to be met, by name.
    pub needs: Vec<(String, f32)>,
}

/// Something an NPC remembers.
#[derive(Clone, Debug, PartialEq)]
pub struct EpisodeView {
    /// The kind of event, or `a one-off`.
    pub what: String,
    pub place: String,
    pub who: Option<String>,
    pub felt: f32,
    /// As of now.
    pub intensity: f32,
}

/// One of an NPC's last choices.
#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceView {
    /// The game time it was made.
    pub when: f64,
    pub chose: String,
    /// The chance what was chosen had.
    pub chance: f32,
    /// The likeliest candidates with their chances, likeliest first.
    pub likeliest: Vec<(String, f32)>,
    /// How many candidates there were in all.
    pub candidates: usize,
}

/// One NPC's mind, as plain data in the game's own names. A part the NPC doesn't have, or whose
/// document isn't in the world, is left empty.
#[derive(Clone, Debug, PartialEq)]
pub struct MindView {
    pub entity: Entity,
    /// Its name in the game's data, or `entity` and its handle.
    pub name: String,
    pub region: Option<String>,
    pub tier: Option<Tier>,
    pub asleep: bool,
    /// The game time the view was taken at. Feelings, place feelings and episodes are as of it.
    pub now: f64,
    /// Its own pace, if the game has given it one.
    pub pace: Option<Pace>,
    /// Its personality trait and the trait's group, by the catalogue's names, if it has a
    /// temperament. With no catalogue in the world, the trait's number and no group.
    pub temperament: Option<(String, String)>,
    /// What it is doing, in words.
    pub doing: Option<String>,
    /// How the action in hand ended, if the game has reported it.
    pub outcome: Option<Outcome>,
    pub drives: Vec<(String, f32)>,
    pub moods: Vec<(String, f32)>,
    pub traits: Vec<(String, f32)>,
    /// The regions it knows, or with no record of what it knows, the ones it has a feeling about.
    pub places: Vec<PlaceView>,
    pub relationships: Vec<RelationshipView>,
    /// What it believes of others, for an NPC with the beliefs part.
    pub beliefs: Vec<BeliefView>,
    pub episodes: Vec<EpisodeView>,
    /// How many of the world's entities it knows, and how many there are.
    pub known: Option<(usize, usize)>,
    /// What it perceives, in rank order.
    pub perceives: Vec<String>,
    /// Its last choices, newest first.
    pub choices: Vec<ChoiceView>,
    /// The gatherings it knows of, each as words (routines build 8, for the demo's "a panel
    /// showing it known"): its kind, where and when, and whether it hosts it or was invited.
    pub gatherings: Vec<String>,
}

/// The documents a view takes its names from, whichever of them the world holds.
struct Names<'a> {
    world: &'a World,
    numbers: Option<&'a EntityNumbers>,
    geography: Option<&'a Geography>,
    affordances: Option<&'a Affordances>,
}

impl Names<'_> {
    fn number(&self, number: EntityNumber) -> Option<String> {
        self.numbers?.name(number).map(str::to_owned)
    }

    /// An entity's name in the game's data, or `entity` and its handle.
    fn entity(&self, entity: Entity) -> String {
        self.world
            .get::<WorldNumber>(entity)
            .and_then(|number| self.number(number.0))
            // A player has no name in the data, and its handle tells a reader nothing.
            .or_else(|| {
                self.world
                    .get::<Player>(entity)
                    .map(|_| "a player".to_owned())
            })
            .unwrap_or_else(|| format!("entity {entity}"))
    }

    fn region(&self, region: RegionId) -> String {
        self.geography
            .and_then(|geography| geography.get(region))
            .map_or_else(
                || format!("region {}", region.0),
                |found| found.name.clone(),
            )
    }

    fn choice(&self, choice: Choice) -> String {
        match choice {
            Choice::Idle => "idle".to_owned(),
            Choice::Go { to, next } => {
                format!("go to {} by {}", self.region(to), self.region(next))
            }
            Choice::Do { affordance, target } => {
                let action = self
                    .affordances
                    .and_then(|affordances| affordances.get(affordance))
                    .map_or_else(
                        || format!("affordance {}", affordance.0),
                        |found| found.action.clone(),
                    );
                format!("{action} with {}", self.entity(target))
            }
        }
    }

    /// What a mind in its act of sleeping is doing, in words (routines build 4): sleeping in its
    /// house, out at its usual place, or where it stood; or, short of its bed, going to it.
    fn sleeping(&self, npc: Entity, doing: Doing) -> Option<String> {
        let Doing::Acting {
            affordance,
            target,
            since,
        } = doing
        else {
            return None;
        };
        self.affordances?.get(affordance)?.sleep?;
        let sleep = self.world.get::<Sleep>(npc);
        let asleep = sleep.is_some_and(Sleep::asleep);
        let out_at = || {
            sleep
                .and_then(Sleep::out_at)
                .map_or_else(|| "its usual place".to_owned(), |at| self.region(at))
        };
        Some(match (asleep, target == npc) {
            (true, true) if sleep.is_some_and(Sleep::dropped) => {
                format!("asleep where it stood, since {since:.1} s")
            }
            (true, true) => format!("sleeping out at {}, since {since:.1} s", out_at()),
            (true, false) => format!("sleeping in {}, since {since:.1} s", self.entity(target)),
            (false, true) => format!("going to sleep out at {}", out_at()),
            (false, false) => format!("going to bed in {}", self.entity(target)),
        })
    }

    fn doing(&self, doing: Doing) -> String {
        match doing {
            Doing::Undecided => "undecided".to_owned(),
            Doing::Idle { until } => format!("idle until {until:.1} s"),
            Doing::Acting {
                affordance,
                target,
                since,
            } => format!(
                "{}, since {since:.1} s",
                self.choice(Choice::Do { affordance, target })
            ),
            Doing::Going {
                to, next, since, ..
            } => format!(
                "going to {} by {}, since {since:.1} s",
                self.region(to),
                self.region(next)
            ),
        }
    }
}

/// Opens an NPC's mind: everything the parts it has say about it, as of the world's game time.
/// Nothing if the entity is gone. It only reads.
pub fn inspect(world: &World, npc: Entity) -> Option<MindView> {
    if !world.contains(npc) {
        return None;
    }
    let now = world
        .resource::<GameTime>()
        .map_or(0.0, |time| time.seconds);
    let geography = world.resource::<Geography>();
    let numbers = world.resource::<EntityNumbers>();
    let names = Names {
        world,
        numbers,
        geography,
        affordances: world.resource::<Affordances>(),
    };

    let pace = world.get::<Pace>(npc).copied();
    // Feelings as of now, settled on copies so the mind itself is untouched.
    let (mut drives, mut moods, mut traits) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(schema) = world.resource::<FeelingsSchema>() {
        let mut held_drives = world.get::<Drives>(npc).cloned();
        let mut held_moods = world.get::<Moods>(npc).cloned();
        if let Some(settled) = world.get::<SettledAt>(npc) {
            let mut settled = *settled;
            settle_to(
                now,
                schema,
                pace.unwrap_or_default(),
                &mut settled,
                held_drives.as_mut(),
                held_moods.as_mut(),
            );
        }
        let named = |names: &[crate::data::Fading], values: &[f32]| -> Vec<(String, f32)> {
            names
                .iter()
                .zip(values)
                .map(|(fading, &value)| (fading.name.clone(), value))
                .collect()
        };
        if let Some(held) = held_drives {
            drives = named(schema.drives(), held.values());
        }
        if let Some(held) = held_moods {
            moods = named(schema.moods(), held.values());
        }
        // What its class lacks is not shown (Nov 30, "The class says what it has").
        if let Some(lacks) = world.get::<crate::kinds::Lacks>(npc) {
            let mut at = 0;
            drives.retain(|_| {
                at += 1;
                !lacks.drives[at - 1]
            });
            let mut at = 0;
            moods.retain(|_| {
                at += 1;
                !lacks.moods[at - 1]
            });
        }
        if let Some(held) = world.get::<Traits>(npc) {
            traits = schema
                .traits()
                .iter()
                .zip(held.values())
                .map(|(name, &value)| (name.clone(), value))
                .collect();
        }
    }

    let known = world.get::<KnownEntities>(npc);
    let mut places = Vec::new();
    if let (Some(geography), Some(held)) = (geography, world.get::<PlaceFeelings>(npc)) {
        let at = geography.at(now);
        for index in 0..geography.regions().len() {
            let region = RegionId(index as u8);
            let feeling = held.feeling(region, at);
            let listed = match (known, numbers) {
                (Some(known), Some(numbers)) => numbers
                    .of_region(region)
                    .is_some_and(|number| known.knows(number)),
                _ => feeling != 0.0,
            };
            if listed {
                places.push(PlaceView {
                    region,
                    name: names.region(region),
                    feeling,
                });
            }
        }
    }

    // What it believes of others, as of now. A belief of someone in sight is shown as stored.
    let beliefs = match (
        world.get::<Beliefs>(npc),
        world.resource::<FeelingsSchema>(),
    ) {
        (Some(held), Some(schema)) => {
            let rates = schema.belief_rates().unwrap_or_default();
            held.iter()
                .filter_map(|belief| {
                    let believed = held.of(belief.who(), now, &rates)?;
                    let named = |names: &[crate::data::Fading], values: &[f32]| {
                        names
                            .iter()
                            .zip(values)
                            .map(|(fading, &value)| (fading.name.clone(), value))
                            .collect()
                    };
                    Some(BeliefView {
                        who: names
                            .number(belief.who())
                            .unwrap_or_else(|| format!("number {}", belief.who().0)),
                        since: (now - belief.seen()).max(0.0),
                        moods: named(schema.moods(), &believed.moods),
                        needs: named(schema.drives(), &believed.drives),
                    })
                })
                .collect()
        }
        _ => Vec::new(),
    };

    let relationships = world
        .get::<Relationships>(npc)
        .map(|held| {
            held.iter()
                .map(|(other, regard)| RelationshipView {
                    who: names.entity(other),
                    regard,
                })
                .collect()
        })
        .unwrap_or_default();

    let kinds = world.resource::<EventKinds>();
    let episodes = world
        .get::<Episodes>(npc)
        .map(|held| {
            // As of now, at the rate the episodes were last given and the NPC's pace.
            held.as_of(now)
                .into_iter()
                .map(|episode| EpisodeView {
                    what: episode
                        .what
                        .and_then(|kind| kinds?.get(kind))
                        .map_or_else(|| "a one-off".to_owned(), |kind| kind.name.clone()),
                    place: names.region(episode.place),
                    who: episode.who.and_then(|who| names.number(who)),
                    felt: episode.felt,
                    intensity: episode.intensity,
                })
                .collect()
        })
        .unwrap_or_default();

    let choices = world
        .get::<ChoiceTrace>(npc)
        .map(|trace| {
            trace
                .iter()
                .map(|chosen| ChoiceView {
                    when: chosen.when,
                    chose: names.choice(chosen.chose.choice),
                    chance: chosen.chose.chance,
                    likeliest: chosen
                        .likeliest
                        .iter()
                        .map(|considered| (names.choice(considered.choice), considered.chance))
                        .collect(),
                    candidates: chosen.candidates,
                })
                .collect()
        })
        .unwrap_or_default();

    let intent = world.get::<Intent>(npc);
    Some(MindView {
        entity: npc,
        name: names.entity(npc),
        region: world
            .get::<Whereabouts>(npc)
            .map(|whereabouts| names.region(whereabouts.0)),
        tier: world.get::<MindTier>(npc).and_then(MindTier::tier),
        asleep: world.is_asleep(npc),
        now,
        pace,
        temperament: world.get::<Temperament>(npc).map(|held| {
            world
                .resource::<Catalogue>()
                .and_then(|catalogue| catalogue.get(held.which()))
                .map_or_else(
                    || (format!("trait {}", held.which().0), String::new()),
                    |found| (found.name().to_owned(), found.group().to_owned()),
                )
        }),
        doing: intent.map(|intent| {
            names
                .sleeping(npc, intent.doing())
                .unwrap_or_else(|| names.doing(intent.doing()))
        }),
        outcome: intent.and_then(Intent::outcome),
        drives,
        moods,
        traits,
        places,
        relationships,
        beliefs,
        episodes,
        known: known
            .zip(numbers)
            .map(|(known, numbers)| (known.count() as usize, numbers.count() as usize)),
        perceives: world
            .get::<Percepts>(npc)
            .map(|percepts| {
                percepts
                    .iter()
                    .map(|percept| names.entity(percept.entity))
                    .collect()
            })
            .unwrap_or_default(),
        choices,
        gatherings: known_gatherings(world, npc),
    })
}

/// The gatherings a mind knows of, in words: "market at market, 10783 to 11700 s", with
/// ", hosting" or ", invited" (mine: the wording).
fn known_gatherings(world: &World, npc: Entity) -> Vec<String> {
    let (Some(known), Some(gatherings), Some(geography)) = (
        world.get::<crate::gatherings::KnownGatherings>(npc),
        world.resource::<crate::gatherings::Gatherings>(),
        world.resource::<Geography>(),
    ) else {
        return Vec::new();
    };
    known
        .iter()
        .filter_map(|knowing| {
            let gathering = gatherings.get(knowing.id)?;
            let kind = &gatherings.kinds().get(gathering.kind)?.name;
            let place = &geography.get(gathering.region)?.name;
            let mut words = format!(
                "{kind} at {place}, {:.0} to {:.0} s",
                gathering.starts, gathering.ends
            );
            if gathering.host == Some(npc) {
                words.push_str(", hosting");
            } else if knowing.invited {
                words.push_str(", invited");
            }
            Some(words)
        })
        .collect()
}

fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Near => "near",
        Tier::Mid => "mid",
        Tier::Far => "far",
    }
}

fn outcome_name(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Failed => "failed",
    }
}

/// A chance as a whole percentage.
fn percent(chance: f32) -> String {
    format!("{:.0}%", chance * 100.0)
}

/// The chance of what was chosen. It was chosen, so it had some chance: one that would round
/// to "0%" reads "under 1%" instead.
fn chosen(chance: f32) -> String {
    let rounded = percent(chance);
    if chance > 0.0 && rounded == "0%" {
        "under 1%".to_owned()
    } else {
        rounded
    }
}

/// A number as JSON. One that isn't finite has no JSON form, and is `null`.
fn number(value: f64) -> Json {
    if value.is_finite() {
        Json::Number(format!("{value}"))
    } else {
        Json::Null
    }
}

fn text(value: &str) -> Json {
    Json::Str(value.to_owned())
}

fn object<const N: usize>(members: [(&str, Json); N]) -> Json {
    Json::Object(
        members
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// Named values as an object, in their order.
fn named(values: &[(String, f32)]) -> Json {
    Json::Object(
        values
            .iter()
            .map(|(name, value)| (name.clone(), number(f64::from(*value))))
            .collect(),
    )
}

impl MindView {
    /// The view as lines of plain ASCII text, for a panel. A part with nothing to show has no
    /// line.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{}, in {}, {}, {}",
            self.name,
            self.region.as_deref().unwrap_or("no region"),
            self.tier.map_or("no tier", tier_name),
            if self.asleep { "asleep" } else { "awake" }
        )];
        if let Some(doing) = &self.doing {
            lines.push(match self.outcome {
                Some(outcome) => format!("doing: {doing} (reported {})", outcome_name(outcome)),
                None => format!("doing: {doing}"),
            });
        }
        if let Some(pace) = self.pace {
            lines.push(format!(
                "pace: drives x{:.2}, moods x{:.2}, places x{:.2}, memories x{:.2}",
                pace.drives(),
                pace.moods(),
                pace.places(),
                pace.memories()
            ));
        }
        if let Some((name, group)) = &self.temperament {
            lines.push(if group.is_empty() {
                format!("trait: {name}")
            } else {
                format!("trait: {name} ({group})")
            });
        }
        for (label, values) in [
            ("drives", &self.drives),
            ("moods", &self.moods),
            ("traits", &self.traits),
        ] {
            if !values.is_empty() {
                let listed: Vec<String> = values
                    .iter()
                    .map(|(name, value)| format!("{name} {value:.2}"))
                    .collect();
                lines.push(format!("{label}: {}", listed.join(", ")));
            }
        }
        if !self.places.is_empty() {
            let listed: Vec<String> = self
                .places
                .iter()
                .map(|place| format!("{} {:+.2}", place.name, place.feeling))
                .collect();
            lines.push(format!("places: {}", listed.join(", ")));
        }
        if !self.relationships.is_empty() {
            lines.push("relationships:".to_owned());
            for relationship in self.relationships.iter().take(RELATIONSHIPS_LISTED) {
                let regard = relationship.regard;
                lines.push(format!(
                    "  {}: trust {:.2}, affection {:.2}, fear {:.2}",
                    relationship.who, regard.trust, regard.affection, regard.fear
                ));
            }
            if self.relationships.len() > RELATIONSHIPS_LISTED {
                lines.push(format!(
                    "  and {} more",
                    self.relationships.len() - RELATIONSHIPS_LISTED
                ));
            }
        }
        if !self.beliefs.is_empty() {
            lines.push("beliefs:".to_owned());
            // The longest unrefreshed first; among equals, in the order held.
            let mut stalest: Vec<&BeliefView> = self.beliefs.iter().collect();
            stalest.sort_by(|a, b| b.since.total_cmp(&a.since));
            for belief in stalest.into_iter().take(BELIEFS_LISTED) {
                let listed = |values: &[(String, f32)]| -> String {
                    values
                        .iter()
                        .map(|(name, value)| format!("{name} {value:.2}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                lines.push(format!(
                    "  {}, seen {:.0} s ago: {}; {}",
                    belief.who,
                    belief.since,
                    listed(&belief.moods),
                    listed(&belief.needs)
                ));
            }
            if self.beliefs.len() > BELIEFS_LISTED {
                lines.push(format!(
                    "  and {} more",
                    self.beliefs.len() - BELIEFS_LISTED
                ));
            }
        }
        if !self.episodes.is_empty() {
            lines.push("episodes:".to_owned());
            for episode in &self.episodes {
                let about = episode
                    .who
                    .as_ref()
                    .map_or_else(String::new, |who| format!(" about {who}"));
                lines.push(format!(
                    "  {} at {}{about}: felt {:+.2}, intensity {:.2}",
                    episode.what, episode.place, episode.felt, episode.intensity
                ));
            }
        }
        if let Some((count, of)) = self.known {
            let share = if of == 0 {
                0.0
            } else {
                count as f32 / of as f32
            };
            lines.push(format!("knows: {count} of {of} ({})", percent(share)));
        }
        if !self.perceives.is_empty() {
            lines.push(format!("perceives: {}", self.perceives.join(", ")));
        }
        if !self.gatherings.is_empty() {
            lines.push(format!("gatherings: {}", self.gatherings.join("; ")));
        }
        if !self.choices.is_empty() {
            lines.push("choices:".to_owned());
            for choice in &self.choices {
                let likeliest: Vec<String> = choice
                    .likeliest
                    .iter()
                    .map(|(name, chance)| format!("{name} {}", percent(*chance)))
                    .collect();
                lines.push(format!(
                    "  {:.1} s: {} {} (of {}: {})",
                    choice.when,
                    choice.chose,
                    chosen(choice.chance),
                    choice.candidates,
                    likeliest.join(", ")
                ));
            }
        }
        lines
    }

    /// The view in short rows, for a panel that has to fit a screen: about thirty rows of at
    /// most sixty or so characters for a mind that holds everything it can. Against
    /// [`lines`](MindView::lines):
    ///
    /// - the trait and the traits share a row;
    /// - only the places it feels something about are listed;
    /// - of its relationships, the three it is fondest of ([`BRIEFLY_LISTED`]), and a count of
    ///   the rest;
    /// - of its beliefs, the three whose strongest believed mood is highest, each with the
    ///   moods believed at 0.05 or more and the needs believed under half met, and a count of
    ///   the rest;
    /// - every memory, without its place;
    /// - what it knows and how many it perceives on one row;
    /// - its latest choice alone, without the candidates it was chosen from.
    pub fn brief(&self) -> Vec<String> {
        let listed = |values: &[(String, f32)]| -> String {
            values
                .iter()
                .map(|(name, value)| format!("{name} {value:.2}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        // The first rows are the long form's: who and where, what it is doing, its pace.
        let head = 1 + usize::from(self.doing.is_some()) + usize::from(self.pace.is_some());
        let mut rows: Vec<String> = self.lines().into_iter().take(head).collect();
        // The gatherings it knows of, just under what it is doing (build 8's demo, Nov 30, "All
        // in the plan view").
        if !self.gatherings.is_empty() {
            let at = 1 + usize::from(self.doing.is_some());
            rows.insert(at, format!("gatherings: {}", self.gatherings.join("; ")));
        }
        match &self.temperament {
            Some((name, group)) => {
                let mut row = if group.is_empty() {
                    format!("trait: {name}")
                } else {
                    format!("trait: {name} ({group})")
                };
                if !self.traits.is_empty() {
                    row.push_str("; ");
                    row.push_str(&listed(&self.traits));
                }
                rows.push(row);
            }
            None if !self.traits.is_empty() => {
                rows.push(format!("traits: {}", listed(&self.traits)))
            }
            None => {}
        }
        for (label, values) in [("drives", &self.drives), ("moods", &self.moods)] {
            if !values.is_empty() {
                rows.push(format!("{label}: {}", listed(values)));
            }
        }
        let felt: Vec<String> = self
            .places
            .iter()
            .filter(|place| place.feeling.abs() >= 0.005)
            .map(|place| format!("{} {:+.2}", place.name, place.feeling))
            .collect();
        if !felt.is_empty() {
            rows.push(format!("places: {}", felt.join(", ")));
        }
        if !self.relationships.is_empty() {
            rows.push("relationships:".to_owned());
            // The fondest first; among equals the more trusted, and then in the order held.
            let mut fondest: Vec<&RelationshipView> = self.relationships.iter().collect();
            fondest.sort_by(|a, b| {
                (b.regard.affection, b.regard.trust)
                    .partial_cmp(&(a.regard.affection, a.regard.trust))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for relationship in fondest.into_iter().take(BRIEFLY_LISTED) {
                let regard = relationship.regard;
                rows.push(format!(
                    "  {}: trust {:.2}, affection {:.2}, fear {:.2}",
                    relationship.who, regard.trust, regard.affection, regard.fear
                ));
            }
            if self.relationships.len() > BRIEFLY_LISTED {
                rows.push(format!(
                    "  and {} more",
                    self.relationships.len() - BRIEFLY_LISTED
                ));
            }
        }
        if !self.beliefs.is_empty() {
            rows.push("beliefs:".to_owned());
            // Those believed most stirred first; among equals, in the order held.
            let stirred = |belief: &BeliefView| -> f32 {
                belief
                    .moods
                    .iter()
                    .map(|(_, level)| *level)
                    .fold(0.0, f32::max)
            };
            let mut most: Vec<&BeliefView> = self.beliefs.iter().collect();
            most.sort_by(|a, b| stirred(b).total_cmp(&stirred(a)));
            for belief in most.into_iter().take(BRIEFLY_LISTED) {
                let pick =
                    |values: &[(String, f32)], keep: &dyn Fn(f32) -> bool| -> Vec<(String, f32)> {
                        values
                            .iter()
                            .filter(|(_, value)| keep(*value))
                            .cloned()
                            .collect()
                    };
                let moods = pick(&belief.moods, &|level| level >= 0.05);
                let needs = pick(&belief.needs, &|met| met < 0.5);
                let believed = match (moods.is_empty(), needs.is_empty()) {
                    (true, true) => "calm, in want of nothing".to_owned(),
                    (false, true) => listed(&moods),
                    (true, false) => listed(&needs),
                    (false, false) => format!("{}; {}", listed(&moods), listed(&needs)),
                };
                rows.push(format!(
                    "  {}, seen {:.0} s ago: {believed}",
                    belief.who, belief.since
                ));
            }
            if self.beliefs.len() > BRIEFLY_LISTED {
                rows.push(format!(
                    "  and {} more",
                    self.beliefs.len() - BRIEFLY_LISTED
                ));
            }
        }
        if !self.episodes.is_empty() {
            rows.push("episodes:".to_owned());
            for episode in &self.episodes {
                let about = episode
                    .who
                    .as_ref()
                    .map_or_else(String::new, |who| format!(" about {who}"));
                rows.push(format!(
                    "  {}{about}: felt {:+.2}, intensity {:.2}",
                    episode.what, episode.felt, episode.intensity
                ));
            }
        }
        let perceived = match self.perceives.len() {
            0 => "perceives nobody".to_owned(),
            count => format!("perceives {count}"),
        };
        match self.known {
            Some((count, of)) => {
                let share = if of == 0 {
                    0.0
                } else {
                    count as f32 / of as f32
                };
                rows.push(format!(
                    "knows: {count} of {of} ({}); {perceived}",
                    percent(share)
                ));
            }
            None if !self.perceives.is_empty() => rows.push(perceived),
            None => {}
        }
        // The trace lists the newest choice first.
        if let Some(choice) = self.choices.first() {
            rows.push(format!(
                "last choice, at {:.1} s: {} {} (of {})",
                choice.when,
                choice.chose,
                chosen(choice.chance),
                choice.candidates
            ));
        }
        rows
    }

    /// The view as JSON, for an agent: every field, with `null` for one that is absent.
    pub fn to_json(&self) -> String {
        let optional = |value: Option<&str>| value.map_or(Json::Null, text);
        let places = self
            .places
            .iter()
            .map(|place| {
                object([
                    ("region", text(&place.name)),
                    ("feeling", number(f64::from(place.feeling))),
                ])
            })
            .collect();
        let relationships = self
            .relationships
            .iter()
            .map(|relationship| {
                let regard = relationship.regard;
                object([
                    ("who", text(&relationship.who)),
                    ("trust", number(f64::from(regard.trust))),
                    ("affection", number(f64::from(regard.affection))),
                    ("fear", number(f64::from(regard.fear))),
                ])
            })
            .collect();
        let beliefs = self
            .beliefs
            .iter()
            .map(|belief| {
                object([
                    ("who", text(&belief.who)),
                    ("seen_seconds_ago", number(belief.since)),
                    ("moods", named(&belief.moods)),
                    ("needs", named(&belief.needs)),
                ])
            })
            .collect();
        let episodes = self
            .episodes
            .iter()
            .map(|episode| {
                object([
                    ("what", text(&episode.what)),
                    ("place", text(&episode.place)),
                    ("who", optional(episode.who.as_deref())),
                    ("felt", number(f64::from(episode.felt))),
                    ("intensity", number(f64::from(episode.intensity))),
                ])
            })
            .collect();
        let choices = self
            .choices
            .iter()
            .map(|choice| {
                let likeliest = choice
                    .likeliest
                    .iter()
                    .map(|(name, chance)| {
                        object([
                            ("choice", text(name)),
                            ("chance", number(f64::from(*chance))),
                        ])
                    })
                    .collect();
                object([
                    ("when", number(choice.when)),
                    ("chose", text(&choice.chose)),
                    ("chance", number(f64::from(choice.chance))),
                    ("candidates", number(choice.candidates as f64)),
                    ("likeliest", Json::Array(likeliest)),
                ])
            })
            .collect();
        object([
            ("entity", text(&self.entity.to_string())),
            ("name", text(&self.name)),
            ("region", optional(self.region.as_deref())),
            ("tier", optional(self.tier.map(tier_name))),
            ("asleep", Json::Bool(self.asleep)),
            ("now", number(self.now)),
            (
                "pace",
                self.pace.map_or(Json::Null, |pace| {
                    object([
                        ("drives", number(f64::from(pace.drives()))),
                        ("moods", number(f64::from(pace.moods()))),
                        ("places", number(f64::from(pace.places()))),
                        ("memories", number(f64::from(pace.memories()))),
                    ])
                }),
            ),
            (
                "temperament",
                self.temperament
                    .as_ref()
                    .map_or(Json::Null, |(name, group)| {
                        object([("trait", text(name)), ("group", text(group))])
                    }),
            ),
            ("doing", optional(self.doing.as_deref())),
            ("outcome", optional(self.outcome.map(outcome_name))),
            ("drives", named(&self.drives)),
            ("moods", named(&self.moods)),
            ("traits", named(&self.traits)),
            ("places", Json::Array(places)),
            ("relationships", Json::Array(relationships)),
            ("beliefs", Json::Array(beliefs)),
            ("episodes", Json::Array(episodes)),
            (
                "known",
                self.known.map_or(Json::Null, |(count, of)| {
                    object([("count", number(count as f64)), ("of", number(of as f64))])
                }),
            ),
            (
                "perceives",
                Json::Array(self.perceives.iter().map(|name| text(name)).collect()),
            ),
            ("choices", Json::Array(choices)),
            (
                "gatherings",
                Json::Array(self.gatherings.iter().map(|words| text(words)).collect()),
            ),
        ])
        .to_text()
    }
}

/// The village's feeling about each region: a resource [`survey_place_feelings`] fills.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VillageFeelings {
    /// For each region, the feelings about it added up, and how many NPCs have one.
    regions: Vec<(f32, u32)>,
    /// How many NPCs the survey read: every one with place feelings.
    surveyed: u32,
}

impl VillageFeelings {
    /// The mean feeling about a region over every NPC the survey read, one with no feeling
    /// about it counting as 0, so the mean deepens as a feeling spreads (the owner's choice,
    /// Nov 13). Nothing if none has a feeling about it.
    pub fn mean(&self, region: RegionId) -> Option<f32> {
        let &(sum, count) = self.regions.get(usize::from(region.0))?;
        (count > 0).then(|| sum / self.surveyed as f32)
    }

    /// How many NPCs the survey read: every one with place feelings, sleepers included.
    pub fn surveyed(&self) -> u32 {
        self.surveyed
    }

    /// How many NPCs have a feeling about a region.
    pub fn feeling(&self, region: RegionId) -> u32 {
        self.regions
            .get(usize::from(region.0))
            .map_or(0, |&(_, count)| count)
    }
}

/// Works out the village's mean feeling about each region, as of now, over every NPC that has
/// place feelings, sleepers included; one with no feeling about a region counts as 0 there.
///
/// A dev system: a game adds it only while a heatmap wants it,
/// `survey_place_feelings.in_set(INSPECTOR_SET)`, never with tick rates. It reads every region of
/// every NPC's place feelings each step. It needs the [`GameTime`], [`Geography`] and
/// [`VillageFeelings`] resources.
pub fn survey_place_feelings(
    time: Res<GameTime>,
    geography: Res<Geography>,
    mut village: ResMut<VillageFeelings>,
    // Naming `Asleep` is what lets the query reach sleepers.
    mut npcs: Query<(&PlaceFeelings, Has<Asleep>)>,
) {
    let regions = geography.regions().len();
    let at = geography.at(time.seconds);
    village.regions.clear();
    village.regions.resize(regions, (0.0, 0));
    let mut surveyed = 0;
    let totals = &mut village.regions;
    npcs.for_each(|(places, _asleep)| {
        surveyed += 1;
        for (index, total) in totals.iter_mut().enumerate() {
            let feeling = places.feeling(RegionId(index as u8), at);
            if feeling != 0.0 {
                total.0 += feeling;
                total.1 += 1;
            }
        }
    });
    village.surveyed = surveyed;
}
