//! "Fear at the mill", the village itself, with no drawing (`DECISIONS.md`, "Living Minds
//! showcase, step 17"; the spec's Phase 0 showcase).
//!
//! Fifty named villagers in nine regions, all of it authored as data in `data/`: the world, the
//! geography, feelings, personalities, affordances, events, gossip, decisions, tiers, episodes
//! and the start document, which says where each villager lives, what it knows and whom it is
//! close to. The people document is the showcase's own: which figure each villager is, and the
//! pace the elders and the children start with. This file only loads the documents, spawns what they name, and schedules Living
//! Minds' systems.
//!
//! - **The day:** farm folk eat at the market's stalls and market folk work the farm's fields,
//!   and the short way between them is through the mill. The long way is round by the ford.
//! - **The wolf attack** is one event at the mill ([`Village::wolf_attack`]). Those there fear the
//!   mill at once; the rest hear of it as villagers talk; a route's cost rises with fear of the
//!   regions it enters, so the frightened go round by the ford.
//! - **Fast-forward** ([`Village::set_speed`]) makes each step more game time. Feelings fade with
//!   game time, so the fear is gone in a few game hours.
//!
//! The data is the showcase's own, written to make these things happen within a few minutes.

use engine_core::json::Json;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::{Threads, World, WorldConfig};
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::catalogue::{Catalogue, TraitTally, give_temperament, tally_traits};
use engine_minds::data::{FeelingsSchema, Personalities, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, act, decide, finish_on_time};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy, advance_entropy};
use engine_minds::episodes::{EpisodeSettings, Episodes, remember};
use engine_minds::events::{EventKindId, EventKinds, Happened, witness};
use engine_minds::feelings::{GameTime, newborn, settle_feelings};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::gossip::{ChattedAt, GossipSettings, GossipTally, socialize};
use engine_minds::inspect::{INSPECTOR_SET, VillageFeelings, survey_place_feelings};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::pace::{Pace, set_pace};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::forget_the_despawned;
use engine_minds::senses::{Census, Kind, Percepts, Player, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::Temperament;
use engine_minds::tiers::{
    MindTier, Tier, TierSettings, TierTable, install_tiers, mind_rates, tier,
};
use engine_minds::trace::ChoiceTrace;

/// Steps a second: the engine's fixed step.
pub const STEP_HZ: u32 = 60;

/// The kind villagers are, in the world document.
const VILLAGER: &str = "villager";

/// A document parsed, or a panic listing what is wrong with it: the data is the showcase's own.
fn parsed<T, E: std::fmt::Debug>(what: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|errors| panic!("the village's {what} document is wrong: {errors:#?}"))
}

/// Which figure a villager is drawn as, from the people document. It is also what gives the
/// elders and the children a pace of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Man,
    Woman,
    Child,
    Elder,
}

impl Figure {
    pub const ALL: [Figure; 4] = [Figure::Man, Figure::Woman, Figure::Child, Figure::Elder];

    /// Its name in the people document.
    pub fn name(self) -> &'static str {
        match self {
            Figure::Man => "man",
            Figure::Woman => "woman",
            Figure::Child => "child",
            Figure::Elder => "elder",
        }
    }
}

/// The people document, the showcase's own: which figure each villager is, the pace each kind
/// of figure starts with (`DECISIONS.md`, "Living Minds showcase, its art and its pace"), and
/// what falling ill multiplies a pace by.
struct People {
    /// Each named villager's figure.
    figures: Vec<(String, Figure)>,
    /// The pace a figure starts with, for the figures that have one.
    paces: Vec<(Figure, Pace)>,
    ill: f32,
}

impl People {
    /// Reads the document, or panics saying what is wrong with it: the data is the showcase's own.
    fn parse(text: &str) -> People {
        let document = engine_core::json::parse(text)
            .unwrap_or_else(|error| panic!("the village's people document is wrong: {error:?}"));
        let number = |value: Option<&Json>, what: &str| -> f32 {
            match value {
                Some(Json::Number(text)) => text
                    .parse()
                    .unwrap_or_else(|_| panic!("the people document's {what} isn't a number")),
                _ => panic!("the people document has no number for {what}"),
            }
        };
        let mut people = People {
            figures: Vec::new(),
            paces: Vec::new(),
            ill: number(document.get("ill"), "ill"),
        };
        for figure in Figure::ALL {
            let names = document
                .get("figures")
                .and_then(|figures| figures.get(figure.name()))
                .and_then(Json::as_array)
                .unwrap_or_else(|| panic!("the people document lists no {}", figure.name()));
            for name in names {
                let name = name.as_str().expect("a villager's name");
                people.figures.push((name.to_owned(), figure));
            }
            if let Some(pace) = document
                .get("pace")
                .and_then(|paces| paces.get(figure.name()))
            {
                let of = |key: &str| number(pace.get(key), key);
                people.paces.push((
                    figure,
                    Pace::new(of("drives"), of("moods"), of("places"), of("memories")),
                ));
            }
        }
        people
    }

    fn figure(&self, name: &str) -> Figure {
        let mut found = self.figures.iter().filter(|(named, _)| named == name);
        match (found.next(), found.next()) {
            (Some(&(_, figure)), None) => figure,
            (None, _) => panic!("the people document doesn't say which figure {name} is"),
            (Some(_), Some(_)) => panic!("the people document lists {name} twice"),
        }
    }

    /// The pace a figure starts with: steady unless the document gives it one.
    fn pace(&self, figure: Figure) -> Pace {
        self.paces
            .iter()
            .find(|(of, _)| *of == figure)
            .map_or(Pace::STEADY, |&(_, pace)| pace)
    }
}

/// One villager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Villager {
    pub name: String,
    pub entity: Entity,
    pub figure: Figure,
}

/// Where a villager is, for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The region it is in.
    pub region: RegionId,
    /// If it is walking: the region it is walking to next, and how far along it is, from 0 to 1.
    pub toward: Option<(RegionId, f32)>,
}

/// What the village is doing, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub near: usize,
    pub mid: usize,
    pub far: usize,
    pub asleep: usize,
    pub undecided: usize,
    pub idle: usize,
    pub acting: usize,
    pub going: usize,
    /// Chats since the village began.
    pub chats: u64,
    /// Episodes held, over every villager.
    pub episodes: usize,
}

/// The village and the schedule that runs it.
pub struct Village {
    world: World,
    schedule: Schedule,
    villagers: Vec<Villager>,
    regions: Vec<String>,
    /// The region each villager was in after the last step, to count arrivals.
    last_regions: Vec<RegionId>,
    arrivals: Vec<u64>,
    wolf_attack: EventKindId,
    wolf: EntityNumber,
    mill: RegionId,
    attacks: u32,
    /// Game time, in sixtieths of a second, so it is exact however long the village runs.
    sixtieths: u64,
    /// How many sixtieths of a game second each step is: 1 is real time.
    speed: u32,
    steps: u64,
    /// Each villager's own pace when well, from the people document.
    own_pace: Vec<Pace>,
    /// Which villagers are ill.
    ill: Vec<bool>,
    /// What falling ill multiplies each of a pace's multipliers by.
    ill_pace: f32,
}

impl Village {
    /// The village at the start of its day. `seed` is its entropy's, so the same seed and the
    /// same actions give the same village.
    pub fn new(seed: u64) -> Village {
        let schema = parsed(
            "world",
            WorldSchema::parse(include_str!("../data/world.json")),
        );
        let geography = parsed(
            "geography",
            Geography::parse(include_str!("../data/geography.json")),
        );
        let feelings = parsed(
            "feelings",
            FeelingsSchema::parse(include_str!("../data/feelings.json")),
        );
        let personalities = parsed(
            "personalities",
            Personalities::parse(include_str!("../data/personalities.json"), &feelings),
        );
        let start = parsed(
            "start",
            StartState::parse(include_str!("../data/start.json"), &schema, &geography),
        );
        let numbers = EntityNumbers::new(&geography, &schema, &start);
        let kinds = parsed(
            "events",
            EventKinds::parse(include_str!("../data/events.json"), &feelings),
        );
        let wolf_attack = kinds.kind("wolf_attack").expect("the wolf attack's kind");
        let regions: Vec<String> = geography
            .regions()
            .iter()
            .map(|region| region.name.clone())
            .collect();
        let region = |name: &str| geography.region(name).expect("a region of the village");
        let (mill, market) = (region("mill"), region("market"));
        let wolf = numbers.named("wolf").expect("the wolf");

        // One thread: fifty minds are far too few to share out, and the stills must repeat.
        let mut world = World::with_config(WorldConfig {
            threads: Threads::Exactly(1),
            step_hz: STEP_HZ,
            ..WorldConfig::default()
        })
        .expect("a usable world configuration");
        world.insert_resource(GameTime { seconds: 0.0 });
        world.insert_resource(parsed(
            "affordances",
            Affordances::parse(include_str!("../data/affordances.json"), &schema, &feelings),
        ));
        world.insert_resource(parsed(
            "gossip",
            GossipSettings::parse(include_str!("../data/gossip.json")),
        ));
        world.insert_resource(parsed(
            "decisions",
            DecisionSettings::parse(include_str!("../data/decisions.json")),
        ));
        world.insert_resource(parsed(
            "tiers",
            TierSettings::parse(include_str!("../data/tiers.json")),
        ));
        world.insert_resource(parsed(
            "episodes",
            EpisodeSettings::parse(include_str!("../data/episodes.json")),
        ));
        world.insert_resource(kinds);
        world.insert_resource(Census::default());
        world.insert_resource(TierTable::default());
        world.insert_resource(GossipTally::default());
        world.insert_resource(VillageFeelings::default());
        world.insert_resource(
            Entropy::new(FixedEntropy::new(seed), EntropySettings::default())
                .expect("a fixed source never fails"),
        );
        install_tiers(&mut world);

        // Everything the start document names that isn't a villager: stalls, hearths, fields,
        // the forge, and the wolf, each where its home is.
        for kind in schema.kinds() {
            if kind.name == VILLAGER {
                continue;
            }
            let kind_id = schema.kind_id(&kind.name).expect("a kind of the world");
            for name in start.entities(&kind.name) {
                let number = numbers.named(name).expect("a named entity");
                if let Some(home) = start.home(name) {
                    world.spawn((Whereabouts(home), Kind(kind_id), WorldNumber(number)));
                }
            }
        }
        // The player the tiers are worked out from stands in the market.
        world.spawn((Whereabouts(market), Player));

        let people = People::parse(include_str!("../data/people.json"));
        let class = personalities.class(VILLAGER).expect("the villagers' class");
        let villager_kind = Kind(schema.kind_id(VILLAGER).expect("the villager kind"));
        let mut villagers = Vec::new();
        for name in start.entities(VILLAGER) {
            let home = start
                .home(name)
                .unwrap_or_else(|| panic!("{name} has no home in the start document"));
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
                villager_kind,
                WorldNumber(numbers.named(name).expect("a named villager")),
                Intent::default(),
                Percepts::default(),
                start.known_entities(name, &numbers),
            ));
            // A spawn takes twelve parts at most; the rest are added one by one.
            world.insert(entity, PlaceFeelings::default());
            world.insert(entity, ChattedAt(0.0));
            world.insert(entity, MindTier::default());
            world.insert(entity, Episodes::default());
            world.insert(entity, ChoiceTrace::default());
            villagers.push(Villager {
                name: name.clone(),
                entity,
                figure: people.figure(name),
            });
        }
        // Relationships are kept by entity handle, so they wait until everyone is spawned.
        for villager in &villagers {
            let held = start.relationships(&villager.name, |name| {
                villagers
                    .iter()
                    .find(|other| other.name == name)
                    .map(|other| other.entity)
            });
            world.insert(villager.entity, held);
        }
        let last_regions = villagers
            .iter()
            .map(|villager| start.home(&villager.name).expect("checked above"))
            .collect();
        let arrivals = vec![0; regions.len()];
        world.insert_resource(geography);
        world.insert_resource(numbers);
        world.insert_resource(feelings);

        // The elders and the children start with a pace of their own. It is given through
        // `set_pace`, which needs the documents above in the world.
        let own_pace: Vec<Pace> = villagers
            .iter()
            .map(|villager| people.pace(villager.figure))
            .collect();
        for (villager, &pace) in villagers.iter().zip(&own_pace) {
            if pace != Pace::STEADY {
                assert!(
                    set_pace(&mut world, villager.entity, pace),
                    "{} could not be given a pace",
                    villager.name
                );
            }
        }
        let ill = vec![false; villagers.len()];

        // Each villager draws a personality trait from the engine's catalogue, from its own
        // stream, so no two of the fifty share one.
        world.insert_resource(Catalogue::standard());
        world.insert_resource(TraitTally::default());
        for villager in &villagers {
            assert!(
                give_temperament(&mut world, villager.entity).is_some(),
                "{} could not be given a trait",
                villager.name
            );
        }

        // One system after another, in the order each part's spec asks for.
        let decisions = Part::Decisions.set_name();
        let mut schedule = Schedule::new();
        schedule.add(advance_entropy);
        // Nobody is spawned or dies in the showcase, so the tally only confirms what was drawn.
        schedule.add(tally_traits.after("advance_entropy"));
        schedule.add(
            finish_on_time
                .in_set(decisions)
                .after("advance_entropy")
                .tick_rates(mind_rates()),
        );
        schedule.add(
            settle_feelings
                .in_set(Part::Feelings.set_name())
                .after("finish_on_time")
                .tick_rates(mind_rates()),
        );
        schedule.add(take_census.in_set(SENSES_SET).after("settle_feelings"));
        schedule.add(tier.in_set(SENSES_SET).after("take_census"));
        schedule.add(witness.in_set(SENSES_SET).after("tier"));
        schedule.add(remember.in_set(Part::Episodes.set_name()).after("witness"));
        schedule.add(
            perceive
                .in_set(SENSES_SET)
                .after("remember")
                .tick_rates(mind_rates()),
        );
        schedule.add(
            socialize
                .in_set(Part::Gossip.set_name())
                .after("perceive")
                .tick_rates(mind_rates()),
        );
        schedule.add(
            act.in_set(decisions)
                .after("socialize")
                .tick_rates(mind_rates()),
        );
        schedule.add(
            decide
                .in_set(decisions)
                .after("act")
                .tick_rates(mind_rates()),
        );
        schedule.add(
            forget_the_despawned
                .in_set(Part::Relationships.set_name())
                .after("decide"),
        );
        // The village's mean feeling about each region, for the heatmap with nobody open.
        schedule.add(
            survey_place_feelings
                .in_set(INSPECTOR_SET)
                .after("forget_the_despawned"),
        );
        if let Err(problems) = schedule.build(&mut world) {
            panic!("the village's schedule doesn't build: {problems:?}");
        }

        Village {
            world,
            schedule,
            villagers,
            regions,
            last_regions,
            arrivals,
            wolf_attack,
            wolf,
            mill,
            attacks: 0,
            sixtieths: 0,
            speed: 1,
            steps: 0,
            own_pace,
            ill,
            ill_pace: people.ill,
        }
    }

    /// A villager's pace now, as the game has set it: its own, halved if it is ill. Steady for
    /// one with none. Its personality trait's multipliers are apart from this.
    pub fn pace(&self, villager: Entity) -> Pace {
        self.world
            .get::<Pace>(villager)
            .map_or(Pace::STEADY, |pace| {
                Pace::new(pace.drives(), pace.moods(), pace.places(), pace.memories())
            })
    }

    /// The name of a villager's personality trait, from the engine's catalogue.
    pub fn trait_of(&self, villager: Entity) -> Option<&str> {
        let which = self.world.get::<Temperament>(villager)?.which();
        Some(self.world.resource::<Catalogue>()?.get(which)?.name())
    }

    /// Whether a villager is ill.
    pub fn is_ill(&self, villager: Entity) -> bool {
        self.index_of(villager).is_some_and(|at| self.ill[at])
    }

    /// Makes a villager ill, or well again. An ill villager's drives, moods, fears of places and
    /// memories all fade at its own pace times the people document's `ill`. What had faded
    /// already stays as it is (`engine_minds::pace::set_pace`).
    pub fn set_ill(&mut self, villager: Entity, ill: bool) {
        let Some(at) = self.index_of(villager) else {
            return;
        };
        let own = self.own_pace[at];
        let by = if ill { self.ill_pace } else { 1.0 };
        let pace = Pace::new(
            own.drives() * by,
            own.moods() * by,
            own.places() * by,
            own.memories() * by,
        );
        if set_pace(&mut self.world, villager, pace) {
            self.ill[at] = ill;
        }
    }

    fn index_of(&self, villager: Entity) -> Option<usize> {
        self.villagers
            .iter()
            .position(|held| held.entity == villager)
    }

    /// One fixed step: game time moves on by the speed, every system runs, and arrivals are
    /// counted.
    pub fn step(&mut self) {
        self.steps += 1;
        self.sixtieths += u64::from(self.speed);
        let seconds = self.seconds();
        self.world
            .resource_mut::<GameTime>()
            .expect("the village's game time")
            .seconds = seconds;
        self.schedule.run(&mut self.world);
        for (villager, last) in self.villagers.iter().zip(&mut self.last_regions) {
            let Some(now) = self.world.get::<Whereabouts>(villager.entity) else {
                continue;
            };
            if now.0 != *last {
                *last = now.0;
                self.arrivals[usize::from(now.0.0)] += 1;
            }
        }
    }

    /// A wolf attack at the mill, witnessed on the next step.
    pub fn wolf_attack(&mut self) {
        self.attacks += 1;
        self.world
            .send_message(Happened::of_kind(self.wolf_attack, self.mill).about(self.wolf));
    }

    /// How many wolf attacks there have been.
    pub fn attacks(&self) -> u32 {
        self.attacks
    }

    /// Game time, in seconds.
    pub fn seconds(&self) -> f64 {
        self.sixtieths as f64 / f64::from(STEP_HZ)
    }

    /// How many steps the village has taken.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// How many times faster than real time game time runs.
    pub fn speed(&self) -> u32 {
        self.speed
    }

    /// Sets how fast game time runs: 1 is real time, 0 holds it still.
    pub fn set_speed(&mut self, speed: u32) {
        self.speed = speed;
    }

    /// The villagers, in the start document's order.
    pub fn villagers(&self) -> &[Villager] {
        &self.villagers
    }

    /// The regions' names, in the geography's order.
    pub fn regions(&self) -> &[String] {
        &self.regions
    }

    /// A region by name. Panics on a name the village doesn't have.
    pub fn region(&self, name: &str) -> RegionId {
        let index = self
            .regions
            .iter()
            .position(|region| region == name)
            .unwrap_or_else(|| panic!("the village has no region called {name}"));
        RegionId(index as u8)
    }

    /// The village's roads: each link of its geography once, as the two regions it joins.
    pub fn roads(&self) -> Vec<(RegionId, RegionId)> {
        let Some(geography) = self.world.resource::<Geography>() else {
            return Vec::new();
        };
        let mut roads = Vec::new();
        for index in 0..self.regions.len() {
            let from = RegionId(index as u8);
            for link in geography.links(from) {
                // A link is listed from both its ends; keep the one from the lower region.
                if from.0 < link.to.0 {
                    roads.push((from, link.to));
                }
            }
        }
        roads
    }

    /// The world, for the inspector to read.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world, for the showcase to give it what its drawing needs, such as where each region
    /// is on the map.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Where a villager is, and how far along a walk.
    pub fn place(&self, villager: Entity) -> Place {
        let region = self
            .world
            .get::<Whereabouts>(villager)
            .map_or(RegionId(0), |whereabouts| whereabouts.0);
        let toward = match self.world.get::<Intent>(villager).map(Intent::doing) {
            Some(Doing::Going {
                next,
                since,
                seconds,
                ..
            }) => {
                let along = if seconds > 0.0 {
                    ((self.seconds() - since) / seconds).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                Some((next, along as f32))
            }
            _ => None,
        };
        Place { region, toward }
    }

    /// How a villager feels about a region now, from −1, frightened, to 1.
    pub fn feeling(&self, villager: Entity, region: RegionId) -> f32 {
        let Some(geography) = self.world.resource::<Geography>() else {
            return 0.0;
        };
        self.world
            .get::<PlaceFeelings>(villager)
            .map_or(0.0, |places| {
                places.feeling(region, geography.at(self.seconds()))
            })
    }

    /// The village's mean feeling about a region as of the last step, over every villager, one
    /// with no feeling about it counting as 0. Nothing if none has one.
    pub fn village_feeling(&self, region: RegionId) -> Option<f32> {
        self.world.resource::<VillageFeelings>()?.mean(region)
    }

    /// How many times a villager has arrived in a region since the village began.
    pub fn arrivals(&self, region: RegionId) -> u64 {
        self.arrivals[usize::from(region.0)]
    }

    pub fn summary(&self) -> Summary {
        let mut summary = Summary {
            chats: self
                .world
                .resource::<GossipTally>()
                .map_or(0, |tally| tally.chats),
            ..Summary::default()
        };
        for villager in &self.villagers {
            let entity = villager.entity;
            match self.world.get::<MindTier>(entity).and_then(MindTier::tier) {
                Some(Tier::Near) => summary.near += 1,
                Some(Tier::Mid) => summary.mid += 1,
                Some(Tier::Far) => summary.far += 1,
                None => {}
            }
            if self.world.is_asleep(entity) {
                summary.asleep += 1;
            }
            match self.world.get::<Intent>(entity).map(Intent::doing) {
                Some(Doing::Undecided) | None => summary.undecided += 1,
                Some(Doing::Idle { .. }) => summary.idle += 1,
                Some(Doing::Acting { .. }) => summary.acting += 1,
                Some(Doing::Going { .. }) => summary.going += 1,
            }
            summary.episodes += self.world.get::<Episodes>(entity).map_or(0, Episodes::len);
        }
        summary
    }
}
