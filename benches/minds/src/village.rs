//! The benchmark's village: every Living Minds part built in Phase 0, in one world and one
//! schedule, so each system's cost is measured doing its real work.
//!
//! The data is the benchmark's own, written to keep a village busy, not a game's: villagers who
//! eat at stalls, walk to a well to rest and talk to each other, with brisk timings, a chat every half
//! minute each, and a wolf attack or a fair somewhere every two seconds. One player stands in the
//! first region, so the spec's tiers form around it.
//!
//! The world runs on one thread, so a system's time is main-thread time, which is how the owner
//! reads R12's 1 ms (`DECISIONS.md`, "Living Minds Phase 0 plan").

use engine_ecs::entity::Entity;
use engine_ecs::profile::Profile;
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
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::pace::{Pace, set_pace};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::{Relationships, forget_the_despawned};
use engine_minds::senses::{Census, Kind, Percepts, Player, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::Temperament;
use engine_minds::tiers::{
    MindTier, Tier, TierSettings, TierTable, install_tiers, mind_rates, tier,
};
use engine_minds::trace::ChoiceTrace;

/// Steps a second: the engine's fixed step.
pub const STEP_HZ: u32 = 60;

/// Steps between events: one every two game seconds.
const EVENT_EVERY: u64 = 120;

/// Every villager whose place in the list divides by this has a pace of its own.
const PACED_EVERY: usize = 5;
/// That pace: moods, feelings about places and memories fade at half the documents' rates.
fn slow() -> Pace {
    Pace::new(1.0, 0.5, 0.5, 0.5)
}

/// The village's systems, in the order they run.
pub const SYSTEMS: [&str; 13] = [
    "advance_entropy",
    "tally_traits",
    "finish_on_time",
    "settle_feelings",
    "take_census",
    "tier",
    "witness",
    "remember",
    "perceive",
    "socialize",
    "act",
    "decide",
    "forget_the_despawned",
];

/// How many regions a village of `npcs` has: one for every 25 villagers, from a row of 8 to 40.
pub fn regions_for(npcs: usize) -> usize {
    (npcs / 25).clamp(8, 40)
}

/// Regions lie in rows of this many, each linked to its neighbours.
const ROW: usize = 8;

const FEELINGS: &str = r#"{
    "drives": [
        { "name": "fed", "half_life_seconds": 600 },
        { "name": "rested", "half_life_seconds": 900 },
        { "name": "company", "half_life_seconds": 300 }
    ],
    "moods": [
        { "name": "afraid", "half_life_seconds": 120 },
        { "name": "cheerful", "half_life_seconds": 240 }
    ],
    "traits": ["bold", "sociable"]
}"#;

const PERSONALITIES: &str = r#"{
    "classes": [
        {
            "name": "villager",
            "traits": { "bold": [0.1, 0.9], "sociable": [0.2, 0.9] },
            "drives": { "fed": [0.2, 0.8], "rested": [0.3, 0.9], "company": [0.2, 0.8] }
        }
    ]
}"#;

const AFFORDANCES: &str = r#"{
    "affordances": [
        { "action": "eat", "offered_by": "stall", "seconds": 20,
          "drives": { "fed": 0.6 }, "moods": { "cheerful": 0.1 } },
        { "action": "rest", "offered_by": "well", "seconds": 15, "drives": { "rested": 0.5 } },
        { "action": "talk", "offered_by": "villager", "seconds": 6,
          "drives": { "company": 0.4 }, "moods": { "cheerful": 0.1 } }
    ]
}"#;

const EVENTS: &str = r#"{
    "events": [
        { "name": "wolf_attack", "place_feeling": -0.8, "moods": { "afraid": 0.9 },
          "makes_known": true, "wakes": true, "salience": 0.9 },
        { "name": "fair", "place_feeling": 0.4, "moods": { "cheerful": 0.3 }, "salience": 0.3 }
    ]
}"#;

const GOSSIP: &str = r#"{
    "chats_per_hour": 120,
    "stranger_affection": 0.5,
    "stranger_trust": 0.3,
    "strength": 0.5,
    "noise": 0.1,
    "share_chance": 0.5,
    "calming": 0.2
}"#;

const DECISIONS: &str = r#"{
    "need": 1,
    "idle_score": 0.2,
    "idle_seconds": 10,
    "intent_temperature": 0.5,
    "target_temperature": 0.8,
    "place": 1,
    "travel": 0.1,
    "fear_detour": 3,
    "seconds_per_cost": 20
}"#;

/// The spec's tier sizes: at most 50 Near and 200 Mid.
const TIERS: &str = r#"{
    "near_within": 1,
    "mid_within": 3,
    "near_max": 50,
    "mid_max": 200,
    "without_a_player": "far"
}"#;

const EPISODES: &str = r#"{ "half_life_seconds": 600, "consolidation": 0.5 }"#;

/// A document parsed, or a panic listing what is wrong with it: the data is the benchmark's own.
fn parsed<T, E: std::fmt::Debug>(what: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|errors| panic!("the benchmark's {what} document is wrong: {errors:?}"))
}

fn world_document(npcs: usize, regions: usize) -> String {
    format!(
        r#"{{ "kinds": [
            {{ "name": "villager", "max": {npcs} }},
            {{ "name": "stall", "max": {regions} }},
            {{ "name": "well", "max": {regions} }}
        ] }}"#
    )
}

fn geography_document(regions: usize) -> String {
    let names: Vec<String> = (0..regions)
        .map(|region| format!(r#"{{ "name": "r{region}" }}"#))
        .collect();
    let mut links = Vec::new();
    for region in 0..regions {
        if region % ROW + 1 < ROW && region + 1 < regions {
            links.push(format!(
                r#"{{ "between": ["r{region}", "r{}"], "cost": 1 }}"#,
                region + 1
            ));
        }
        if region + ROW < regions {
            links.push(format!(
                r#"{{ "between": ["r{region}", "r{}"], "cost": 1 }}"#,
                region + ROW
            ));
        }
    }
    format!(
        r#"{{ "regions": [{}], "links": [{}], "place_feelings": {{ "half_life_seconds": 600 }} }}"#,
        names.join(", "),
        links.join(", ")
    )
}

/// How many wells a village has: one in every other region, starting with the first. Well `k` is
/// in region `2k`, so a villager elsewhere has to walk to the region before its own.
fn wells(regions: usize) -> usize {
    regions.div_ceil(2)
}

fn start_document(npcs: usize, regions: usize) -> String {
    let list = |stem: &str, count: usize| -> String {
        (0..count)
            .map(|at| format!(r#""{stem}{at}""#))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut homes: Vec<String> = (0..npcs)
        .map(|npc| format!(r#""v{npc}": "r{}""#, npc % regions))
        .collect();
    for region in 0..regions {
        homes.push(format!(r#""stall{region}": "r{region}""#));
    }
    for well in 0..wells(regions) {
        homes.push(format!(r#""well{well}": "r{}""#, 2 * well));
    }
    format!(
        r#"{{ "entities": {{ "villager": [{}], "stall": [{}], "well": [{}] }}, "homes": {{ {} }} }}"#,
        list("v", npcs),
        list("stall", regions),
        list("well", wells(regions)),
        homes.join(", ")
    )
}

/// What a village is doing, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub near: usize,
    pub mid: usize,
    pub far: usize,
    pub undecided: usize,
    pub idle: usize,
    pub acting: usize,
    pub going: usize,
    /// Chats since the village began.
    pub chats: u64,
    /// Episodes held, over every villager.
    pub episodes: usize,
    /// Villagers with a personality trait.
    pub tempered: usize,
    /// Villagers the village gave a pace of their own.
    pub paced: usize,
}

/// A village and the schedule that runs it.
pub struct Village {
    world: World,
    schedule: Schedule,
    villagers: Vec<Entity>,
    regions: usize,
    events: [EventKindId; 2],
    steps: u64,
}

impl Village {
    /// A village of `npcs` villagers, with a stall in every region, a well in every other, and one player in
    /// the first. `seed` is its entropy's.
    pub fn new(npcs: usize, seed: u64) -> Village {
        let regions = regions_for(npcs);
        let schema = parsed("world", WorldSchema::parse(&world_document(npcs, regions)));
        let geography = parsed("geography", Geography::parse(&geography_document(regions)));
        let feelings = parsed("feelings", FeelingsSchema::parse(FEELINGS));
        let personalities = parsed(
            "personalities",
            Personalities::parse(PERSONALITIES, &feelings),
        );
        let start = parsed(
            "start",
            StartState::parse(&start_document(npcs, regions), &schema, &geography),
        );
        let numbers = EntityNumbers::new(&geography, &schema, &start);
        let kinds = parsed("events", EventKinds::parse(EVENTS, &feelings));
        let events = ["wolf_attack", "fair"].map(|name| kinds.kind(name).expect("an event kind"));

        let mut world = World::with_config(WorldConfig {
            threads: Threads::Exactly(1),
            profile: true,
            step_hz: STEP_HZ,
            ..WorldConfig::default()
        })
        .expect("a usable world configuration");
        world.insert_resource(GameTime { seconds: 0.0 });
        world.insert_resource(parsed(
            "affordances",
            Affordances::parse(AFFORDANCES, &schema, &feelings),
        ));
        world.insert_resource(parsed("gossip", GossipSettings::parse(GOSSIP)));
        world.insert_resource(parsed("decisions", DecisionSettings::parse(DECISIONS)));
        world.insert_resource(parsed("tiers", TierSettings::parse(TIERS)));
        world.insert_resource(parsed("episodes", EpisodeSettings::parse(EPISODES)));
        world.insert_resource(kinds);
        world.insert_resource(Census::default());
        world.insert_resource(TierTable::default());
        world.insert_resource(GossipTally::default());
        world.insert_resource(
            Entropy::new(FixedEntropy::new(seed), EntropySettings::default())
                .expect("a fixed source never fails"),
        );
        install_tiers(&mut world);

        let kind = |name: &str| Kind(schema.kind_id(name).expect("a kind"));
        let named = |name: String| numbers.named(&name).expect("a named entity");
        for region in 0..regions {
            let here = Whereabouts(RegionId(region as u8));
            world.spawn((
                here,
                kind("stall"),
                WorldNumber(named(format!("stall{region}"))),
            ));
            if region % 2 == 0 {
                world.spawn((
                    here,
                    kind("well"),
                    WorldNumber(named(format!("well{}", region / 2))),
                ));
            }
        }
        world.spawn((Whereabouts(RegionId(0)), Player));

        let class = personalities.class("villager").expect("the class");
        let mut villagers = Vec::with_capacity(npcs);
        for npc in 0..npcs {
            let region = npc % regions;
            // A villager knows its own region and the stall there, and the nearest well: its own
            // region's, or the one in the region before.
            let mut known = KnownEntities::new(&numbers);
            known.learn(numbers.of_region(RegionId(region as u8)).expect("a region"));
            known.learn(named(format!("stall{region}")));
            let well_region = region - region % 2;
            known.learn(
                numbers
                    .of_region(RegionId(well_region as u8))
                    .expect("a region"),
            );
            known.learn(named(format!("well{}", well_region / 2)));
            let (stream, traits, drives, moods, settled) = {
                let entropy = world.resource_mut::<Entropy>().expect("just inserted");
                newborn(class, entropy, 0.0)
            };
            let villager = world.spawn((
                stream,
                traits,
                drives,
                moods,
                settled,
                Whereabouts(RegionId(region as u8)),
                kind("villager"),
                WorldNumber(named(format!("v{npc}"))),
                Intent::default(),
                Percepts::default(),
                known,
            ));
            // A spawn takes twelve parts at most; the rest are added one by one.
            world.insert(villager, Relationships::default());
            world.insert(villager, PlaceFeelings::default());
            world.insert(villager, ChattedAt(0.0));
            world.insert(villager, MindTier::default());
            world.insert(villager, Episodes::default());
            // Every NPC records its choices (`DECISIONS.md`, "Living Minds mind inspector, step 15").
            world.insert(villager, ChoiceTrace::default());
            villagers.push(villager);
        }
        world.insert_resource(geography);
        world.insert_resource(numbers);
        world.insert_resource(feelings);

        // Every villager draws a personality trait from the engine's catalogue, and every fifth
        // has a pace of its own, so the timings are of those parts in use (`DECISIONS.md`,
        // "Living Minds, the showcase's web build and the benchmark's village").
        world.insert_resource(Catalogue::standard());
        world.insert_resource(TraitTally::default());
        for (at, &villager) in villagers.iter().enumerate() {
            assert!(
                give_temperament(&mut world, villager).is_some(),
                "a villager could not be given a trait"
            );
            if at % PACED_EVERY == 0 {
                assert!(set_pace(&mut world, villager, slow()));
            }
        }

        // One system after another. On one thread nothing is lost by it, and it settles every
        // clash between systems that write the same parts.
        let decisions = Part::Decisions.set_name();
        let mut schedule = Schedule::new();
        schedule.add(advance_entropy);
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
        if let Err(problems) = schedule.build(&mut world) {
            panic!("the village's schedule doesn't build: {problems:?}");
        }

        Village {
            world,
            schedule,
            villagers,
            regions,
            events,
            steps: 0,
        }
    }

    pub fn npcs(&self) -> usize {
        self.villagers.len()
    }

    pub fn regions(&self) -> usize {
        self.regions
    }

    /// One fixed step: a sixtieth of a game second passes, an event happens somewhere if one is
    /// due, and every system runs.
    pub fn step(&mut self) {
        self.steps += 1;
        let seconds = self.steps as f64 / f64::from(STEP_HZ);
        self.world
            .resource_mut::<GameTime>()
            .expect("the village's game time")
            .seconds = seconds;
        if self.steps.is_multiple_of(EVENT_EVERY) {
            let count = self.steps / EVENT_EVERY;
            // A wolf attack and a fair in turn, moving round the regions.
            let kind = self.events[(count % 2) as usize];
            let region = RegionId((count * 7 % self.regions as u64) as u8);
            self.world.send_message(Happened::of_kind(kind, region));
        }
        self.schedule.run(&mut self.world);
    }

    /// What the schedule has measured since the village began or the last reset.
    pub fn profile(&self) -> Profile {
        self.schedule.profile(&self.world)
    }

    pub fn reset_profile(&mut self) {
        self.schedule.reset_profile(&mut self.world);
    }

    pub fn summary(&self) -> Summary {
        let mut summary = Summary {
            chats: self
                .world
                .resource::<GossipTally>()
                .expect("the tally")
                .chats,
            ..Summary::default()
        };
        for &villager in &self.villagers {
            match self
                .world
                .get::<MindTier>(villager)
                .and_then(MindTier::tier)
            {
                Some(Tier::Near) => summary.near += 1,
                Some(Tier::Mid) => summary.mid += 1,
                Some(Tier::Far) => summary.far += 1,
                None => {}
            }
            match self.world.get::<Intent>(villager).map(Intent::doing) {
                Some(Doing::Undecided) | None => summary.undecided += 1,
                Some(Doing::Idle { .. }) => summary.idle += 1,
                Some(Doing::Acting { .. }) => summary.acting += 1,
                Some(Doing::Going { .. }) => summary.going += 1,
            }
            summary.episodes += self
                .world
                .get::<Episodes>(villager)
                .map_or(0, Episodes::len);
            if self.world.get::<Temperament>(villager).is_some() {
                summary.tempered += 1;
            }
            // A villager with only a trait has a pace component too, with the game's part at 1.
            if self
                .world
                .get::<Pace>(villager)
                .is_some_and(|pace| pace.places() != 1.0)
            {
                summary.paced += 1;
            }
        }
        summary
    }
}
