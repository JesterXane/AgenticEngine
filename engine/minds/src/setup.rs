//! A world from a game's documents (`DECISIONS.md`, "Living Minds Phase 1 step 2"): the eleven
//! documents read together, a world that holds them with everything the start document names,
//! and the systems that run it, in order.
//!
//! This is what the Phase 0 showcase did for itself, moved here so the showcase and the
//! divergence harness share it. A game that wants only some parts still builds its own world
//! and schedule from the parts' own modules.
//!
//! - **Which kinds have minds:** a kind with a personality class of its own name. A mind is
//!   spawned for each of its named entities, at its home, so each needs one.
//! - **Everything else** the start document names is spawned where its home is, and not at all
//!   if it has none.
//! - **No player is spawned.** A game spawns its own.

use std::fmt;

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};

use crate::Part;
use crate::affordances::Affordances;
use crate::beliefs::{Beliefs, believe, share_beliefs};
use crate::catalogue::{Catalogue, TraitTally, give_temperament, tally_traits};
use crate::catching::{Crowding, MoodsCaught, catch_moods, crowd};
use crate::chance::{ChanceEvents, chance_events};
use crate::data::{DataError, FeelingsSchema, KindId, Personalities, WorldSchema};
use crate::decisions::{
    DecisionSettings, Holding, Intent, TurnedAway, act, decide, finish_on_time, hold, land_acts,
    onlook, show_doings,
};
use crate::entropy::{Entropy, EntropyError, EntropySettings, EntropySource, advance_entropy};
use crate::episodes::{EpisodeSettings, Episodes, remember, remember_acts};
use crate::events::{EventKinds, hear, witness};
use crate::feelings::{Drives, GameTime, Moods, Traits, newborn, settle_feelings, shelter};
use crate::gatherings::{
    Gatherings, KnownGatherings, attend_gatherings, keep_gatherings, lead_parades, plan_gatherings,
    settle_contests, tell_gatherings,
};
use crate::geography::{Geography, RegionId};
use crate::gossip::{ChattedAt, GossipSettings, GossipTally, socialize, tell_news};
use crate::habits::{Habits, keep_habits};
use crate::homes::Home;
use crate::inspect::{INSPECTOR_SET, VillageFeelings, survey_place_feelings};
use crate::known::{EntityNumbers, WorldNumber};
use crate::places::{PlaceFeelings, Whereabouts};
use crate::player::move_player;
use crate::relationships::{Regard, Relationships, forget_the_despawned};
use crate::senses::{Census, Kind, Percepts, SENSES_SET, perceive, show_minds, take_census};
use crate::sleep::{Sleep, sleep};
use crate::standing::{Eyes, Ground, Link, Standing, link_maps, spawn_doors};
use crate::start::StartState;
use crate::temperament::{Rate, Temperament};
use crate::tiers::{MindTier, TierSettings, TierTable, install_tiers, mind_rates, tier};
use crate::trace::ChoiceTrace;
use crate::walking::{Walking, walk};
use engine_map::Map;

/// The documents a game supplies, each as its text.
#[derive(Clone, Copy, Debug)]
pub struct Documents<'a> {
    pub world: &'a str,
    pub geography: &'a str,
    pub feelings: &'a str,
    pub personalities: &'a str,
    pub affordances: &'a str,
    pub events: &'a str,
    pub gossip: &'a str,
    pub decisions: &'a str,
    pub tiers: &'a str,
    pub episodes: &'a str,
    pub start: &'a str,
}

/// The documents as read, and the world's entity numbers worked out from them. Read once, it
/// builds any number of worlds.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub world: WorldSchema,
    pub geography: Geography,
    pub feelings: FeelingsSchema,
    pub personalities: Personalities,
    pub affordances: Affordances,
    pub events: EventKinds,
    pub gossip: GossipSettings,
    pub decisions: DecisionSettings,
    pub tiers: TierSettings,
    pub episodes: EpisodeSettings,
    pub start: StartState,
    pub numbers: EntityNumbers,
    /// The event kinds that happen by chance, with their places and subjects found.
    pub chance: ChanceEvents,
    /// The world's gatherings: their kinds and calendar, their places found (routines build 8a).
    pub gatherings: Gatherings,
    /// The map a world is built on, if [`on_map`](Loaded::on_map) gave one: the ground as the
    /// minds read it, and where each named entity stands at the start.
    pub map: Option<OnMap>,
}

/// A world's map, as [`Loaded::on_map`] worked it out: the ground, and a spot for every named
/// entity with a home, by name.
#[derive(Clone, Debug, PartialEq)]
pub struct OnMap {
    /// Each map's ground, in the order the maps were given (map build 5).
    pub grounds: Vec<Ground>,
    /// The doors between the maps.
    pub links: Vec<Link>,
    /// Where each named entity stands at the start: its name, its map's place among the maps,
    /// and its spot.
    pub spots: Vec<(String, u8, (f32, f32))>,
}

impl OnMap {
    /// Where the entity of this name stands at the start: its map's place among the maps, and
    /// its spot.
    pub fn spot(&self, name: &str) -> Option<(u8, (f32, f32))> {
        self.spots
            .iter()
            .find(|(held, ..)| held == name)
            .map(|&(_, map, spot)| (map, spot))
    }
}

/// What a world is built with besides the documents.
#[derive(Clone, Debug)]
pub struct WorldSettings {
    /// The world's fixed steps a second.
    pub step_hz: u32,
    /// How many threads the world's systems may use.
    pub threads: Threads,
    /// How the world's entropy is refreshed.
    pub entropy: EntropySettings,
    /// The catalogue each mind draws its personality trait from.
    pub catalogue: Catalogue,
}

impl Default for WorldSettings {
    /// 60 steps a second on one thread, the default entropy settings, and the engine's own
    /// catalogue of traits.
    fn default() -> Self {
        WorldSettings {
            step_hz: 60,
            threads: Threads::Exactly(1),
            entropy: EntropySettings::default(),
            catalogue: Catalogue::standard(),
        }
    }
}

/// One NPC with a mind, as built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mind {
    /// Its name in the start document.
    pub name: String,
    /// Its kind.
    pub kind: KindId,
    /// Its entity in the world.
    pub entity: Entity,
}

/// A world as built, and its minds: kind by kind in the world document's order, each kind's in
/// the start document's.
pub struct Built {
    pub world: World,
    pub minds: Vec<Mind>,
}

/// Why a world wasn't built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    /// The settings don't make a world. The text says why.
    World(String),
    /// The source gave no entropy.
    Entropy(EntropyError),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetupError::World(why) => write!(f, "the settings don't make a world: {why}"),
            SetupError::Entropy(error) => write!(f, "no entropy for the world: {error}"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Keeps a document that read, or its problems.
fn take<T>(result: Result<T, Vec<DataError>>, errors: &mut Vec<DataError>) -> Option<T> {
    match result {
        Ok(read) => Some(read),
        Err(problems) => {
            errors.extend(problems);
            None
        }
    }
}

impl Loaded {
    /// Reads the eleven documents, or returns every problem in every one that could be read. A
    /// document read against another (the start against the world and the geography, say) waits
    /// until that one is right.
    pub fn parse(documents: &Documents<'_>) -> Result<Loaded, Vec<DataError>> {
        let mut errors = Vec::new();
        let world = take(WorldSchema::parse(documents.world), &mut errors);
        let geography = take(Geography::parse(documents.geography), &mut errors);
        let feelings = take(FeelingsSchema::parse(documents.feelings), &mut errors);
        let personalities = feelings.as_ref().and_then(|feelings| {
            take(
                Personalities::parse(documents.personalities, feelings),
                &mut errors,
            )
        });
        let affordances = match (&world, &feelings) {
            (Some(world), Some(feelings)) => take(
                Affordances::parse(documents.affordances, world, feelings),
                &mut errors,
            ),
            _ => None,
        };
        let events = feelings
            .as_ref()
            .and_then(|feelings| take(EventKinds::parse(documents.events, feelings), &mut errors));
        let gossip = take(GossipSettings::parse(documents.gossip), &mut errors);
        // How leaving is joined can name traits, which the feelings document holds.
        let decisions = take(
            match &feelings {
                Some(feelings) => DecisionSettings::parse_knowing(documents.decisions, feelings),
                None => DecisionSettings::parse(documents.decisions),
            },
            &mut errors,
        );
        let tiers = take(TierSettings::parse(documents.tiers), &mut errors);
        let episodes = take(EpisodeSettings::parse(documents.episodes), &mut errors);
        let start = match (&world, &geography) {
            (Some(world), Some(geography)) => take(
                StartState::parse(documents.start, world, geography),
                &mut errors,
            ),
            _ => None,
        };
        // A start state's drives, moods and traits are named in the feelings document (routines
        // build 3).
        if let (Some(feelings), Some(start)) = (&feelings, &start) {
            for (name, person) in start.people() {
                let sections: [(&str, &[(String, f32)], &dyn Fn(&str) -> bool); 3] = [
                    ("drives", &person.drives, &|item| {
                        feelings.drive(item).is_some()
                    }),
                    ("moods", &person.moods, &|item| {
                        feelings.mood(item).is_some()
                    }),
                    ("traits", &person.traits, &|item| {
                        feelings.trait_index(item).is_some()
                    }),
                ];
                for (section, values, known) in sections {
                    for (item, _) in values {
                        if !known(item) {
                            errors.push(DataError {
                                document: "start",
                                path: format!("people.{name}.{section}.{item}"),
                                message: format!("isn't one of the feelings document's {section}"),
                            });
                        }
                    }
                }
            }
        }
        // A home is a house, or a thing some act of sleeping is offered by, such as a den (Nov
        // 30, "A den in the wood"); never a mind.
        if let (Some(world), Some(personalities), Some(start), Some(affordances)) =
            (&world, &personalities, &start, &affordances)
        {
            let minds = minded(world, personalities);
            for (name, person) in start.people() {
                let Some(Some(house)) = &person.house else {
                    continue;
                };
                let kind = world
                    .kinds()
                    .iter()
                    .find(|kind| start.entities(&kind.name).iter().any(|held| held == house));
                let Some(kind) = kind else {
                    continue;
                };
                let problem = if minds.contains(&kind.name.as_str()) {
                    Some(format!("{house} is a mind, and a home has to be a thing"))
                } else if kind.name != crate::start::HOUSE_KIND
                    && !affordances.all().iter().any(|act| {
                        act.sleep.is_some() && world.kind_id(&kind.name) == Some(act.offered_by)
                    })
                {
                    Some(format!(
                        "{house} is a {}, and a home has to be a house or something slept in",
                        kind.name
                    ))
                } else {
                    None
                };
                if let Some(message) = problem {
                    errors.push(DataError {
                        document: "start",
                        path: format!("people.{name}.house"),
                        message,
                    });
                }
            }
        }
        // A mind is spawned at its home, so each needs one.
        if let (Some(world), Some(personalities), Some(start)) = (&world, &personalities, &start) {
            for kind in minded(world, personalities) {
                for name in start.entities(kind) {
                    if start.home(name).is_none() {
                        errors.push(DataError {
                            document: "start",
                            path: format!("homes.{name}"),
                            message: format!(
                                "{name} is a {kind}, a kind with minds, and has no home"
                            ),
                        });
                    }
                }
            }
        }
        let (
            Some(world),
            Some(geography),
            Some(feelings),
            Some(personalities),
            Some(affordances),
            Some(events),
            Some(gossip),
            Some(decisions),
            Some(tiers),
            Some(episodes),
            Some(start),
        ) = (
            world,
            geography,
            feelings,
            personalities,
            affordances,
            events,
            gossip,
            decisions,
            tiers,
            episodes,
            start,
        )
        else {
            return Err(errors);
        };
        // What an act is remembered as, and what it clears, are event kinds.
        let mut affordances = affordances;
        if let Err(problems) = affordances.link(&events) {
            errors.extend(problems);
        }
        // Where and about whom each chance event is rests on the geography and the start.
        let numbers = EntityNumbers::new(&geography, &world, &start);
        let chance = match ChanceEvents::resolve(&events, &geography, &numbers) {
            Ok(chance) => Some(chance),
            Err(problems) => {
                errors.extend(problems);
                None
            }
        };
        // Where each kind of gathering and calendar entry is held rests on the geography.
        let gatherings = match Gatherings::resolve(&events, &geography, world.day(), &affordances) {
            Ok(gatherings) => Some(gatherings),
            Err(problems) => {
                errors.extend(problems);
                None
            }
        };
        let (Some(chance), Some(gatherings)) = (chance.filter(|_| errors.is_empty()), gatherings)
        else {
            return Err(errors);
        };
        Ok(Loaded {
            map: None,
            world,
            geography,
            feelings,
            personalities,
            affordances,
            events,
            gossip,
            decisions,
            tiers,
            episodes,
            start,
            numbers,
            chance,
            gatherings,
        })
    }

    /// The kinds that have minds: those with a personality class of their own name, in the
    /// world document's order.
    pub fn minded_kinds(&self) -> Vec<&str> {
        minded(&self.world, &self.personalities)
    }

    /// Puts the worlds this builds on a map (the walkable village, map build 3; `DECISIONS.md`,
    /// 2026-11-15, "map build 3, where a mind stands"): the map's named places are matched to
    /// the geography's regions by name, and every named entity with a home is given a spot to
    /// stand at the start, in its home's named place. A named thing the map has stands in the
    /// middle of it. Everything else is spread over the open cells of its home, in the start
    /// document's order, one to a cell. Refused if the map marks a place the geography lacks,
    /// a thing stands outside its home, or a home has fewer open cells than those who start in
    /// it.
    pub fn on_map(&mut self, map: &Map, eyes: Eyes, tiles_per_second: f32) -> Result<(), String> {
        self.on_maps(&[("map", map)], eyes, tiles_per_second)
    }

    /// Puts the worlds this builds on several maps, given by name in order (map build 5;
    /// `DECISIONS.md`, Nov 15, an inside on "a map document of its own"), joined by the doors of
    /// buildings whose inside is another of them ([`link_maps`]). Each named entity is placed
    /// as [`on_map`](Loaded::on_map) places it, on the map that has the thing of its name, or
    /// else the first map that has its home. Refused as `on_map` is, and where a building's
    /// inside names a map not given or one without an entrance.
    pub fn on_maps(
        &mut self,
        maps: &[(&str, &Map)],
        eyes: Eyes,
        tiles_per_second: f32,
    ) -> Result<(), String> {
        let (mut grounds, links) = link_maps(maps, &self.geography, eyes)?;
        for ground in &mut grounds {
            ground.set_speed(tiles_per_second)?;
        }
        let region_name = |region: RegionId| {
            self.geography.get(region).map_or_else(
                || format!("region {}", region.0),
                |region| region.name.clone(),
            )
        };
        let mut spots = Vec::new();
        // Those who are spread over their home, by home, in the start document's order.
        let mut spread: Vec<(RegionId, Vec<String>)> = Vec::new();
        for kind in self.world.kinds() {
            for name in self.start.entities(&kind.name) {
                let Some(home) = self.start.home(name) else {
                    continue;
                };
                let named = maps
                    .iter()
                    .enumerate()
                    .find_map(|(at, (_, map))| map.thing_named(name).map(|index| (at, map, index)));
                match named {
                    Some((on, map, index)) => {
                        let ground = &grounds[on];
                        let thing = &map.things()[index];
                        let middle = (
                            thing.at.0 as f32 + thing.size.0 as f32 / 2.0,
                            thing.at.1 as f32 + thing.size.1 as f32 / 2.0,
                        );
                        if ground.place_at(middle) != Some(home) {
                            return Err(format!(
                                "{name} stands on the map outside its home, the {}",
                                region_name(home)
                            ));
                        }
                        spots.push((name.clone(), on as u8, middle));
                    }
                    None => match spread.iter_mut().find(|(region, _)| *region == home) {
                        Some((_, names)) => names.push(name.clone()),
                        None => spread.push((home, vec![name.clone()])),
                    },
                }
            }
        }
        for (home, names) in spread {
            let on = grounds
                .iter()
                .position(|ground| ground.has_place(home))
                .unwrap_or(0);
            let ground = &grounds[on];
            // Nothing starts on the cell by a door between maps, which it would block (a bug
            // found Nov 18: a hearth spread over the almshouse's hall stood in its doorway).
            let doorway = |cell: (u32, u32)| {
                links
                    .iter()
                    .any(|link| link.outside == (on as u8, cell) || link.inside == (on as u8, cell))
            };
            let mut cells = Vec::new();
            for y in 0..ground.rows() {
                for x in 0..ground.cols() {
                    let middle = (x as f32 + 0.5, y as f32 + 0.5);
                    if ground.walkable(x, y)
                        && ground.place_at(middle) == Some(home)
                        && !doorway((x, y))
                    {
                        cells.push(middle);
                    }
                }
            }
            if cells.len() < names.len() {
                return Err(format!(
                    "the {} has {} open cells on the map, and {} start there",
                    region_name(home),
                    cells.len(),
                    names.len()
                ));
            }
            // Evenly over the place's open cells: the k-th of n takes the middle of its share.
            let (count, share) = (names.len(), cells.len());
            for (k, name) in names.into_iter().enumerate() {
                spots.push((name, on as u8, cells[(2 * k + 1) * share / (2 * count)]));
            }
        }
        self.map = Some(OnMap {
            grounds,
            links,
            spots,
        });
        Ok(())
    }

    /// Builds a world at game time 0: the documents' settings as resources, everything the start
    /// document names that has a home, and a mind for every entity of a kind that has them,
    /// each with its own stream, a personality drawn from its class and a trait drawn from the
    /// catalogue. `source` is the world's entropy.
    pub fn build(
        &self,
        source: impl EntropySource,
        settings: &WorldSettings,
    ) -> Result<Built, SetupError> {
        let mut world = World::with_config(WorldConfig {
            threads: settings.threads,
            step_hz: settings.step_hz,
            ..WorldConfig::default()
        })
        .map_err(|error| SetupError::World(format!("{error:?}")))?;
        let entropy = Entropy::new(source, settings.entropy).map_err(SetupError::Entropy)?;
        world.insert_resource(GameTime { seconds: 0.0 });
        world.insert_resource(self.affordances.clone());
        world.insert_resource(self.gossip);
        world.insert_resource(self.decisions);
        world.insert_resource(self.tiers);
        // The day and its light, where the world document says what a day is.
        if let Some(day) = self.world.day() {
            world.insert_resource(day);
        }
        world.insert_resource(self.episodes);
        world.insert_resource(self.events.clone());
        world.insert_resource(self.gatherings.clone());
        world.insert_resource(MoodsCaught::default());
        world.insert_resource(Crowding::default());
        world.insert_resource(Holding::default());
        world.insert_resource(TierTable::default());
        world.insert_resource(GossipTally::default());
        world.insert_resource(VillageFeelings::default());
        world.insert_resource(entropy);
        world.insert_resource(self.geography.clone());
        world.insert_resource(self.numbers.clone());
        world.insert_resource(self.feelings.clone());
        install_tiers(&mut world);
        // The census, which in a world built on a map carries the ground, for perceiving.
        world.insert_resource(match &self.map {
            Some(on_map) => Census::with_maps(on_map.grounds.clone(), on_map.links.clone()),
            None => Census::default(),
        });
        // A door at each doorway, where the world document has a kind called `door` (map build 5).
        if self.map.is_some()
            && let Some(door) = self.world.kind_id("door")
        {
            spawn_doors(&mut world, door);
        }
        // Where an entity of this name stands at the start, facing south.
        let standing = |name: &str| {
            self.map
                .as_ref()
                .and_then(|on_map| on_map.spot(name))
                .map(|(map, spot)| Standing::on(map, spot, (0.0, 1.0)))
        };

        let minded = self.minded_kinds();
        // Each named thing's entity, for the houses NPCs live in.
        let mut things: Vec<(String, Entity)> = Vec::new();
        // Everything named that has no mind, where its home is.
        for kind in self.world.kinds() {
            if minded.contains(&kind.name.as_str()) {
                continue;
            }
            let Some(kind_id) = self.world.kind_id(&kind.name) else {
                continue;
            };
            for name in self.start.entities(&kind.name) {
                if let (Some(number), Some(home)) =
                    (self.numbers.named(name), self.start.home(name))
                {
                    let entity =
                        world.spawn((Whereabouts(home), Kind(kind_id), WorldNumber(number)));
                    if let Some(standing) = standing(name) {
                        world.insert(entity, standing);
                    }
                    // Its stock, full (Nov 30, "A stock that regrows").
                    if let Some((most, regrows)) = kind.stock {
                        world.insert(
                            entity,
                            crate::stocks::Stock::full(most, f64::from(regrows), 0.0),
                        );
                    }
                    things.push((name.clone(), entity));
                }
            }
        }

        let mut minds = Vec::new();
        for kind in minded {
            let (Some(class), Some(kind_id)) =
                (self.personalities.class(kind), self.world.kind_id(kind))
            else {
                continue;
            };
            for name in self.start.entities(kind) {
                // `parse` checked both.
                let (Some(home), Some(number)) = (self.start.home(name), self.numbers.named(name))
                else {
                    continue;
                };
                let (stream, traits, drives, moods, settled) = {
                    let entropy = world.resource_mut::<Entropy>().expect("just inserted");
                    newborn(class, entropy, 0.0)
                };
                let entity = world.spawn((
                    stream,
                    traits,
                    drives,
                    moods,
                    settled,
                    Whereabouts(home),
                    Kind(kind_id),
                    WorldNumber(number),
                    Intent::default(),
                    Percepts::default(),
                    self.start.known_entities(name, &self.numbers),
                ));
                // A spawn takes twelve parts at most; the rest are added one by one.
                world.insert(entity, PlaceFeelings::default());
                // What its class lacks (Nov 30, "The class says what it has"); without chatting
                // it gets no chat clock.
                let lacks = class.has.as_ref().map(crate::kinds::Lacks::of);
                if let Some(lacks) = lacks {
                    world.insert(entity, lacks);
                }
                if !lacks.is_some_and(|lacks| lacks.chats) {
                    world.insert(entity, ChattedAt(0.0));
                }
                world.insert(entity, MindTier::default());
                world.insert(entity, Episodes::default());
                world.insert(entity, ChoiceTrace::default());
                if let Some(standing) = standing(name) {
                    world.insert(entity, standing);
                    // A mind on a map walks its journeys.
                    world.insert(entity, Walking::default());
                }
                // What it believes of the others, where the feelings document has beliefs.
                if self.feelings.belief_rates().is_some() {
                    world.insert(entity, Beliefs::default());
                }
                // What it was last turned away from, where the decisions document turns minds
                // away (decided Nov 18, "Turn away a while").
                if self.decisions.turn_away_seconds > 0.0 {
                    world.insert(entity, TurnedAway::default());
                }
                // Its habits, where the feelings document keeps them (routines build 6).
                if self.feelings.habits().is_some() {
                    world.insert(entity, Habits::default());
                }
                // The gatherings it knows of, where the world has gatherings (routines build 8a).
                if self.events.gatherings().is_some()
                    && !lacks.is_some_and(|lacks| lacks.gatherings)
                {
                    world.insert(entity, KnownGatherings::default());
                }
                minds.push(Mind {
                    name: name.clone(),
                    kind: kind_id,
                    entity,
                });
            }
        }
        // Relationships are kept by entity handle, so they wait until everyone is spawned.
        for mind in &minds {
            let held = self.start.relationships(&mind.name, |name| {
                minds
                    .iter()
                    .find(|other| other.name == name)
                    .map(|other| other.entity)
            });
            world.insert(mind.entity, held);
        }
        // Each start state: its home, and the starting values it sets in place of drawn ones
        // (routines build 3).
        let at = self.geography.at(0.0);
        let mut households: Vec<(Entity, Vec<Entity>)> = Vec::new();
        for mind in &minds {
            let Some(person) = self.start.person(&mind.name) else {
                continue;
            };
            if let Some(house) = &person.house {
                let house = house.as_ref().and_then(|house| {
                    things
                        .iter()
                        .find(|(name, _)| name == house)
                        .map(|&(_, entity)| entity)
                });
                world.insert(mind.entity, Home(house));
                if let Some(house) = house {
                    match households.iter_mut().find(|(held, _)| *held == house) {
                        Some((_, residents)) => residents.push(mind.entity),
                        None => households.push((house, vec![mind.entity])),
                    }
                }
            }
            if let Some(drives) = world.get_mut::<Drives>(mind.entity) {
                for (name, value) in &person.drives {
                    if let Some(index) = self.feelings.drive(name) {
                        drives.set(index, *value);
                    }
                }
            }
            if let Some(moods) = world.get_mut::<Moods>(mind.entity) {
                for (name, value) in &person.moods {
                    if let Some(index) = self.feelings.mood(name) {
                        moods.set(index, *value);
                    }
                }
            }
            if let Some(traits) = world.get_mut::<Traits>(mind.entity) {
                for (name, value) in &person.traits {
                    if let Some(index) = self.feelings.trait_index(name) {
                        traits.set(index, *value);
                    }
                }
            }
            if let Some(places) = world.get_mut::<PlaceFeelings>(mind.entity) {
                for &(region, feeling) in &person.places {
                    places.set(region, feeling, at);
                }
            }
        }
        // Every mind's sleep, where the feelings document has a `sleep` section (routines build
        // 4): rested, unless its start state says otherwise ("All rested, 0"), and one with no
        // home sleeps out at the place it is found in at the start ("Their usual place").
        if self.feelings.sleep().is_some() {
            for mind in &minds {
                let person = self.start.person(&mind.name);
                let pressure = person.and_then(|person| person.sleep).unwrap_or(0.0);
                let homeless = matches!(world.get::<Home>(mind.entity), Some(Home(None)));
                let out_at = homeless
                    .then(|| world.get::<Whereabouts>(mind.entity).map(|at| at.0))
                    .flatten();
                world.insert(mind.entity, Sleep::new(pressure, out_at));
            }
        }
        // Housemates begin fond of each other, both ways, from a stream of their own so no NPC's
        // draws move; a relationship the start document gives wins (decided Nov 15, "option one
        // but starting state can override this").
        if let Some(fondness) = self.start.housemates()
            && households.iter().any(|(_, residents)| residents.len() > 1)
        {
            let mut stream = world
                .resource_mut::<Entropy>()
                .expect("inserted above")
                .new_stream();
            for (_, residents) in &households {
                for &of in residents {
                    for &toward in residents {
                        if of == toward {
                            continue;
                        }
                        let given = world
                            .get::<Relationships>(of)
                            .is_some_and(|held| held.toward(toward).is_some());
                        if given {
                            continue;
                        }
                        let (trust, affection) = {
                            let entropy = world.resource::<Entropy>().expect("inserted above");
                            let mut rng = entropy.rng(&mut stream);
                            let mut draw =
                                |(low, high): (f32, f32)| low + (high - low) * rng.unit_f32();
                            (draw(fondness.trust), draw(fondness.affection))
                        };
                        if let Some(held) = world.get_mut::<Relationships>(of) {
                            held.set(
                                toward,
                                Regard {
                                    trust,
                                    affection,
                                    fear: 0.0,
                                },
                            );
                        }
                    }
                }
            }
        }
        // Each mind draws a personality trait from the catalogue, from its own stream. A
        // catalogue with nothing to draw leaves a mind without one.
        world.insert_resource(settings.catalogue.clone());
        world.insert_resource(TraitTally::default());
        for mind in &minds {
            give_temperament(&mut world, mind.entity);
        }
        // Each mind's sleep as its trait has it: how fast its pressure builds and drains, and its
        // lean (routines build 5).
        let day_seconds = self.world.day().map_or(3600.0, |day| day.seconds);
        for mind in &minds {
            let temperament = world.get::<Temperament>(mind.entity).cloned();
            if let Some(sleep) = world.get_mut::<Sleep>(mind.entity) {
                let of = |rate| crate::temperament::of(temperament.as_ref(), rate);
                *sleep = sleep.tempered(
                    of(Rate::SleepBuild),
                    of(Rate::SleepDrain),
                    of(Rate::Lateness),
                    day_seconds,
                );
            }
        }
        // Chance events draw from a stream of their own, taken after every mind's, so they move
        // no NPC's draws. They happen only if the game adds `chance_events` to its schedule.
        let mut chance = self.chance.clone();
        if !chance.is_empty() {
            let entropy = world.resource_mut::<Entropy>().expect("inserted above");
            chance.draw_from(entropy.new_stream());
        }
        world.insert_resource(chance);
        Ok(Built { world, minds })
    }
}

/// The kinds with a personality class of their own name, in the world document's order.
fn minded<'a>(world: &'a WorldSchema, personalities: &Personalities) -> Vec<&'a str> {
    world
        .kinds()
        .iter()
        .map(|kind| kind.name.as_str())
        .filter(|name| personalities.class(name).is_some())
        .collect()
}

/// The systems [`add_systems`] adds, in the order they run.
pub const SYSTEMS: [&str; 39] = [
    "advance_entropy",
    "tally_traits",
    "hold",
    "walk",
    "move_player",
    "shelter",
    "finish_on_time",
    "sleep",
    "settle_feelings",
    "catch_moods",
    "take_census",
    "show_minds",
    "tier",
    "witness",
    "hear",
    "remember",
    "perceive",
    "crowd",
    "believe",
    "socialize",
    "share_beliefs",
    "tell_gatherings",
    "tell_news",
    "act",
    "keep_habits",
    "take_stocks",
    "plan_gatherings",
    "settle_contests",
    "keep_gatherings",
    "lead_parades",
    "attend_gatherings",
    "land_acts",
    "onlook",
    "remember_acts",
    "show_doings",
    "hold_lacks",
    "decide",
    "forget_the_despawned",
    "survey_place_feelings",
];

/// Adds every Living Minds system built so far to a schedule, one after another in the order
/// each part's spec asks for. The game builds the schedule afterwards, and sets [`GameTime`]
/// before each step.
pub fn add_systems(schedule: &mut Schedule) {
    let decisions = Part::Decisions.set_name();
    schedule.add(advance_entropy);
    schedule.add(tally_traits.after("advance_entropy"));
    // Whoever an act is being done to is held before anyone's walk can end. Every mind, every
    // step: no tick rates.
    schedule.add(hold.in_set(decisions).after("advance_entropy"));
    // Minds on a map walk their journeys, every step: no tick rates.
    schedule.add(walk.in_set(decisions).after("hold"));
    // The player walks too, where a game gives one a control (map build 6); every step.
    schedule.add(move_player.in_set(decisions).after("walk"));
    // Who stands under a roof, for the drives that fade only out of doors (map build 8).
    schedule.add(shelter.in_set(decisions).after("move_player"));
    schedule.add(
        finish_on_time
            .in_set(decisions)
            .after("shelter")
            .tick_rates(mind_rates()),
    );
    // Sleep pressure, falling asleep at a bed and waking (routines build 4).
    schedule.add(
        sleep
            .in_set(decisions)
            .after("finish_on_time")
            .tick_rates(mind_rates()),
    );
    schedule.add(
        settle_feelings
            .in_set(Part::Feelings.set_name())
            .after("sleep")
            .tick_rates(mind_rates()),
    );
    // Moods catch between those awake together, once each has faded up to now.
    schedule.add(
        catch_moods
            .in_set(Part::Feelings.set_name())
            .after("settle_feelings"),
    );
    schedule.add(take_census.in_set(SENSES_SET).after("catch_moods"));
    // What each mind shows of itself, for villagers who act on what they see of each other.
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(tier.in_set(SENSES_SET).after("show_minds"));
    schedule.add(witness.in_set(SENSES_SET).after("tier"));
    // Loud things heard on a map (decided Nov 15), every step: no tick rates.
    schedule.add(hear.in_set(SENSES_SET).after("witness"));
    schedule.add(remember.in_set(Part::Episodes.set_name()).after("hear"));
    schedule.add(
        perceive
            .in_set(SENSES_SET)
            .after("remember")
            .tick_rates(mind_rates()),
    );
    // A crowd in sight raises the moods it raises (map build 8), every step.
    schedule.add(crowd.in_set(SENSES_SET).after("perceive"));
    // Each mind that holds beliefs looks at those in sight.
    schedule.add(
        believe
            .in_set(SENSES_SET)
            .after("crowd")
            .tick_rates(mind_rates()),
    );
    schedule.add(
        socialize
            .in_set(Part::Gossip.set_name())
            .after("believe")
            .tick_rates(mind_rates()),
    );
    // Those who chatted tell each other how others were when last seen, and news of what
    // others did.
    schedule.add(
        share_beliefs
            .in_set(Part::Gossip.set_name())
            .after("socialize"),
    );
    // And word of gatherings (routines build 8a), every step: no tick rates.
    schedule.add(
        tell_gatherings
            .in_set(Part::Gossip.set_name())
            .after("share_beliefs"),
    );
    schedule.add(
        tell_news
            .in_set(Part::Gossip.set_name())
            .after("tell_gatherings"),
    );
    schedule.add(
        act.in_set(decisions)
            .after("tell_news")
            .tick_rates(mind_rates()),
    );
    // Each part of the day closes for every mind's habits as the day moves on (routines build
    // 6), every step: no tick rates.
    schedule.add(keep_habits.in_set(decisions).after("act"));
    // Acts done to another villager land on both, whatever band either is in.
    // Gatherings ended go and the calendar's are posted ahead (routines build 8a), every step:
    // no tick rates.
    // The gatherings villagers finished planning are set (routines build 8a), every step.
    // Stocks taken from by the acts done (Nov 30, "A stock that regrows"), every step.
    schedule.add(
        crate::stocks::take_stocks
            .in_set(decisions)
            .after("keep_habits"),
    );
    schedule.add(plan_gatherings.in_set(decisions).after("take_stocks"));
    // Contests are decided as they end, before they are dropped (routines build 8c).
    schedule.add(settle_contests.in_set(decisions).after("plan_gatherings"));
    schedule.add(keep_gatherings.in_set(decisions).after("settle_contests"));
    // What being at a gathering does (routines build 8a), every step.
    // Those marching in a parade move on with it (routines build 8d).
    schedule.add(lead_parades.in_set(decisions).after("keep_gatherings"));
    schedule.add(attend_gatherings.in_set(decisions).after("lead_parades"));
    schedule.add(land_acts.in_set(decisions).after("attend_gatherings"));
    // And on those who were there to see them.
    schedule.add(onlook.in_set(decisions).after("land_acts"));
    // And are remembered by the two, before either chooses again.
    schedule.add(
        remember_acts
            .in_set(Part::Episodes.set_name())
            .after("onlook"),
    );
    // What everyone is doing, for those about to choose who may join in.
    schedule.add(show_doings.in_set(decisions).after("remember_acts"));
    // What a mind's class lacks is held where it stays (Nov 30), every step.
    schedule.add(
        crate::kinds::hold_lacks
            .in_set(decisions)
            .after("show_doings"),
    );
    schedule.add(
        decide
            .in_set(decisions)
            .after("hold_lacks")
            .tick_rates(mind_rates()),
    );
    schedule.add(
        forget_the_despawned
            .in_set(Part::Relationships.set_name())
            .after("decide"),
    );
    // The village's mean feeling about each region.
    schedule.add(
        survey_place_feelings
            .in_set(INSPECTOR_SET)
            .after("forget_the_despawned"),
    );
}

/// Adds [`chance_events`] to a schedule that [`add_systems`] has filled, just before events are
/// witnessed. A game calls it only if it wants the events document's chance events to happen.
pub fn add_chance_events(schedule: &mut Schedule) {
    schedule.add(
        chance_events
            .in_set(SENSES_SET)
            .after("tier")
            .before("witness"),
    );
}
