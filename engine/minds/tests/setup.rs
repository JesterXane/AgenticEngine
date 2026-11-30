//! Living Minds Phase 1 step 2a: a world from a game's documents. `setup` reads the eleven
//! documents together, builds a world that holds them with everything the start document names,
//! and lists the systems that run it (`DECISIONS.md`, "Living Minds Phase 1 step 2").

use engine_ecs::query::Query;
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;
use engine_minds::affordances::Affordances;
use engine_minds::beliefs::Beliefs;
use engine_minds::catalogue::{Catalogue, TraitTally};
use engine_minds::chance::ChanceEvents;
use engine_minds::data::FeelingsSchema;
use engine_minds::decisions::{DecisionSettings, Intent};
use engine_minds::entropy::{Entropy, EntropyError, EntropySource, FixedEntropy, NpcStream};
use engine_minds::episodes::{EpisodeSettings, Episodes};
use engine_minds::events::EventKinds;
use engine_minds::feelings::{Drives, GameTime, Moods, Traits};
use engine_minds::geography::Geography;
use engine_minds::gossip::{ChattedAt, GossipSettings, GossipTally};
use engine_minds::inspect::VillageFeelings;
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts};
use engine_minds::setup::{
    Built, Documents, Loaded, SYSTEMS, SetupError, WorldSettings, add_chance_events, add_systems,
};
use engine_minds::temperament::Temperament;
use engine_minds::tiers::{MindTier, TierSettings, TierTable};
use engine_minds::trace::ChoiceTrace;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A hamlet: six villagers in three regions, with a stall, a hearth, a field and a wolf.
fn hamlet() -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [
            { "name": "villager", "max": 6 },
            { "name": "stall", "max": 2 },
            { "name": "hearth", "max": 2 },
            { "name": "field", "max": 2 },
            { "name": "beast", "max": 2 }
        ] }"#,
        geography: r#"{
            "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "farm" } ],
            "links": [
                { "between": ["farm", "mill"], "cost": 1 },
                { "between": ["mill", "market"], "cost": 1 }
            ],
            "place_feelings": { "half_life_seconds": 900 }
        }"#,
        feelings: r#"{
            "drives": [
                { "name": "fed", "half_life_seconds": 180 },
                { "name": "rested", "half_life_seconds": 240 },
                { "name": "busy", "half_life_seconds": 200 },
                { "name": "company", "half_life_seconds": 150 }
            ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 } ],
            "traits": ["bold", "sociable"]
        }"#,
        personalities: r#"{ "classes": [ {
            "name": "villager",
            "traits": { "bold": [0.1, 0.9], "sociable": [0.2, 0.9] },
            "drives": { "fed": [0.3, 0.9], "rested": [0.3, 0.9], "busy": [0.3, 0.9],
                        "company": [0.3, 0.9] }
        } ] }"#,
        affordances: r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 20, "drives": { "fed": 0.7 } },
            { "action": "rest", "offered_by": "hearth", "seconds": 25, "drives": { "rested": 0.7 } },
            { "action": "work", "offered_by": "field", "seconds": 30, "drives": { "busy": 0.7 } },
            { "action": "talk", "offered_by": "villager", "seconds": 6,
              "drives": { "company": 0.4 } }
        ] }"#,
        events: r#"{ "events": [
            { "name": "wolf_attack", "place_feeling": -0.9, "moods": { "afraid": 0.9 },
              "makes_known": true, "wakes": true, "salience": 0.9,
              "chance": { "every_seconds": 5, "where": ["mill"], "about": "wolf" } }
        ] }"#,
        gossip: r#"{ "chats_per_hour": 120, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{
            "entities": {
                "villager": ["alice", "agnes", "anne", "barnaby", "bess", "clement"],
                "stall": ["bakery"],
                "hearth": ["farmhouse"],
                "field": ["barley_field", "fallow"],
                "beast": ["wolf"]
            },
            "homes": {
                "alice": "farm", "agnes": "farm", "anne": "farm",
                "barnaby": "market", "bess": "market", "clement": "market",
                "bakery": "market", "farmhouse": "farm", "barley_field": "farm"
            },
            "knows": { "villager": ["market", "mill", "farm", "bakery", "farmhouse", "barley_field"] },
            "relationships": [
                { "between": ["alice", "agnes"], "trust": 0.7, "affection": 0.7 },
                { "of": "anne", "toward": "barnaby", "trust": 0.2 }
            ]
        }"#,
    }
}

fn loaded() -> Loaded {
    Loaded::parse(&hamlet()).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn built(seed: u64) -> Built {
    loaded()
        .build(FixedEntropy::new(seed), &WorldSettings::default())
        .unwrap()
}

/// A source that never gives a byte.
struct Dry;

impl EntropySource for Dry {
    fn fill(&mut self, _: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError::Source("the test source is dry".into()))
    }
}

/// Each placed thing's kind, region and world number.
#[derive(Default)]
struct Placed(Vec<(u16, u8, u32)>);

fn note_placed(mut placed: ResMut<Placed>, mut things: Query<(&Whereabouts, &Kind, &WorldNumber)>) {
    things.for_each(|(at, kind, number)| placed.0.push((kind.0.0, at.0.0, number.0.0)));
}

/// Runs the schedule for `steps` steps of a sixtieth of a second.
fn run(world: &mut World, schedule: &mut Schedule, steps: u32) {
    for step in 1..=steps {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 60.0;
        schedule.run(world);
    }
}

#[test]
fn the_documents_load_together() {
    let loaded = loaded();
    assert_eq!(loaded.geography.regions().len(), 3);
    assert_eq!(loaded.start.entities("villager").len(), 6);
    assert!(loaded.numbers.named("wolf").is_some());
    assert!(loaded.events.kind("wolf_attack").is_some());
    assert_eq!(loaded.minded_kinds(), ["villager"]);
}

#[test]
fn every_problem_in_every_document_is_reported_at_once() {
    let mut documents = hamlet();
    documents.gossip = r#"{ "chats_per_hour": -1 }"#;
    documents.tiers = "not json";
    documents.episodes = r#"{ "half_life_seconds": 900 }"#;
    let errors = Loaded::parse(&documents).unwrap_err();
    for document in ["gossip", "tiers", "episodes"] {
        assert!(
            errors.iter().any(|error| error.document == document),
            "nothing about {document} in {errors:#?}"
        );
    }
    // The documents that were right are not complained of.
    for document in ["world", "geography", "feelings", "start", "affordances"] {
        assert!(
            errors.iter().all(|error| error.document != document),
            "{document} was right: {errors:#?}"
        );
    }
}

#[test]
fn a_document_that_rests_on_a_broken_one_waits_for_it() {
    // The start document is read against the world's kinds, so with no world document only the
    // world's problems are reported, not a guess at the start's.
    let mut documents = hamlet();
    documents.world = "{}";
    let errors = Loaded::parse(&documents).unwrap_err();
    assert!(errors.iter().any(|error| error.document == "world"));
    assert!(errors.iter().all(|error| error.document != "start"));
    // What rests on nothing broken is still read.
    documents.gossip = "{}";
    let errors = Loaded::parse(&documents).unwrap_err();
    assert!(errors.iter().any(|error| error.document == "gossip"));
}

#[test]
fn a_mind_needs_a_home() {
    let mut documents = hamlet();
    let start = documents.start.replace(r#""clement": "market","#, "");
    documents.start = &start;
    let errors = Loaded::parse(&documents).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].document, "start");
    assert!(errors[0].path.contains("clement"), "{:?}", errors[0]);
    assert!(errors[0].message.contains("home"), "{:?}", errors[0]);
}

#[test]
fn a_world_holds_what_the_documents_say() {
    let Built { world, .. } = built(1);
    assert_eq!(world.resource::<GameTime>().unwrap().seconds, 0.0);
    assert_eq!(world.resource::<Geography>().unwrap().regions().len(), 3);
    assert!(
        world
            .resource::<EntityNumbers>()
            .unwrap()
            .named("wolf")
            .is_some()
    );
    assert_eq!(
        world.resource::<FeelingsSchema>().unwrap().drives().len(),
        4
    );
    assert!(world.resource::<Affordances>().is_some());
    assert!(
        world
            .resource::<EventKinds>()
            .unwrap()
            .kind("wolf_attack")
            .is_some()
    );
    assert_eq!(
        world.resource::<GossipSettings>().unwrap(),
        &loaded().gossip
    );
    assert_eq!(
        world.resource::<DecisionSettings>().unwrap(),
        &loaded().decisions
    );
    assert_eq!(world.resource::<TierSettings>().unwrap(), &loaded().tiers);
    assert_eq!(
        world.resource::<EpisodeSettings>().unwrap(),
        &loaded().episodes
    );
    // And what the systems keep for themselves.
    assert!(world.resource::<Census>().is_some());
    assert!(world.resource::<TierTable>().is_some());
    assert!(world.resource::<GossipTally>().is_some());
    assert!(world.resource::<VillageFeelings>().is_some());
    assert!(world.resource::<Entropy>().is_some());
    assert!(world.resource::<Catalogue>().is_some());
    assert!(world.resource::<TraitTally>().is_some());
}

#[test]
fn a_kind_with_a_personality_class_gets_minds() {
    let loaded = loaded();
    let Built { world, minds } = built(1);
    let names: Vec<&str> = minds.iter().map(|mind| mind.name.as_str()).collect();
    assert_eq!(
        names,
        ["alice", "agnes", "anne", "barnaby", "bess", "clement"]
    );
    let villager = loaded.world.kind_id("villager").unwrap();
    for mind in &minds {
        let entity = mind.entity;
        let name = &mind.name;
        assert_eq!(mind.kind, villager);
        assert_eq!(world.get::<Kind>(entity), Some(&Kind(villager)), "{name}");
        assert_eq!(
            world.get::<Whereabouts>(entity).map(|at| at.0),
            loaded.start.home(name),
            "{name} starts at home"
        );
        assert_eq!(
            world.get::<WorldNumber>(entity).map(|number| number.0),
            loaded.numbers.named(name),
            "{name}"
        );
        assert_eq!(
            world.get::<KnownEntities>(entity),
            Some(&loaded.start.known_entities(name, &loaded.numbers)),
            "{name} knows what the start document says"
        );
        assert!(world.get::<NpcStream>(entity).is_some(), "{name}");
        assert!(world.get::<Traits>(entity).is_some(), "{name}");
        assert!(world.get::<Drives>(entity).is_some(), "{name}");
        assert!(world.get::<Moods>(entity).is_some(), "{name}");
        assert!(world.get::<Intent>(entity).is_some(), "{name}");
        assert!(world.get::<Percepts>(entity).is_some(), "{name}");
        assert!(world.get::<PlaceFeelings>(entity).is_some(), "{name}");
        assert_eq!(
            world.get::<ChattedAt>(entity),
            Some(&ChattedAt(0.0)),
            "{name}"
        );
        assert!(world.get::<MindTier>(entity).is_some(), "{name}");
        assert!(world.get::<Episodes>(entity).is_some(), "{name}");
        assert!(world.get::<ChoiceTrace>(entity).is_some(), "{name}");
        assert!(world.get::<Relationships>(entity).is_some(), "{name}");
        assert!(
            world.get::<Temperament>(entity).is_some(),
            "{name} drew a trait from the catalogue"
        );
    }
}

#[test]
fn everything_else_with_a_home_is_spawned_where_it_lives() {
    let loaded = loaded();
    let Built { mut world, minds } = built(1);
    // Everything placed in the world, read by a system, less the minds.
    world.insert_resource(Placed::default());
    let mut schedule = Schedule::new();
    schedule.add(note_placed);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    let mut things = world.resource::<Placed>().unwrap().0.clone();
    things.retain(|&(_, _, number)| {
        minds
            .iter()
            .all(|mind| loaded.numbers.named(&mind.name).unwrap().0 != number)
    });
    things.sort_unstable();
    let thing = |kind: &str, name: &str| {
        (
            loaded.world.kind_id(kind).unwrap().0,
            loaded.start.home(name).unwrap().0,
            loaded.numbers.named(name).unwrap().0,
        )
    };
    let mut expected = vec![
        thing("stall", "bakery"),
        thing("hearth", "farmhouse"),
        thing("field", "barley_field"),
    ];
    expected.sort_unstable();
    // The fallow field and the wolf have no home, so they are named but not placed.
    assert_eq!(things, expected);
}

#[test]
fn relationships_come_from_the_start_document() {
    let Built { world, minds } = built(1);
    let entity = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let held = |name: &str| world.get::<Relationships>(entity(name)).unwrap();
    let toward = |of: &str, toward: &str| {
        held(of)
            .iter()
            .find(|&(other, _)| other == entity(toward))
            .map(|(_, regard)| regard)
    };
    assert!((toward("alice", "agnes").unwrap().trust - 0.7).abs() < 0.001);
    assert!((toward("agnes", "alice").unwrap().affection - 0.7).abs() < 0.001);
    assert!((toward("anne", "barnaby").unwrap().trust - 0.2).abs() < 0.001);
    assert!(toward("barnaby", "anne").is_none(), "one way only");
    assert_eq!(held("clement").len(), 0);
}

#[test]
fn a_seed_decides_who_the_villagers_are() {
    let traits = |seed: u64| {
        let Built { world, minds } = built(seed);
        minds
            .iter()
            .map(|mind| {
                (
                    world.get::<Traits>(mind.entity).unwrap().clone(),
                    world.get::<Drives>(mind.entity).unwrap().clone(),
                    *world.get::<Temperament>(mind.entity).unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(traits(7), traits(7));
    assert_ne!(traits(7), traits(8));
}

#[test]
fn one_loaded_set_builds_any_number_of_worlds() {
    let loaded = loaded();
    let settings = WorldSettings::default();
    let first = loaded.build(FixedEntropy::new(1), &settings).unwrap();
    let second = loaded.build(FixedEntropy::new(2), &settings).unwrap();
    assert_eq!(first.minds.len(), second.minds.len());
}

#[test]
fn a_dry_source_builds_no_world() {
    let refused = loaded().build(Dry, &WorldSettings::default());
    assert!(
        matches!(refused, Err(SetupError::Entropy(EntropyError::Source(_)))),
        "a dry source built a world"
    );
    let no_steps = WorldSettings {
        step_hz: 0,
        ..WorldSettings::default()
    };
    let refused = loaded().build(FixedEntropy::new(1), &no_steps);
    assert!(matches!(refused, Err(SetupError::World(_))));
    assert!(SetupError::World("x".into()).to_string().contains("world"));
}

#[test]
fn the_systems_build_and_run_the_world() {
    let Built { mut world, minds } = built(3);
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    // A game minute. Villagers leave home for what they need, so someone is elsewhere by then.
    run(&mut world, &mut schedule, 3600);
    let loaded = loaded();
    let moved = minds
        .iter()
        .filter(|mind| {
            world.get::<Whereabouts>(mind.entity).map(|at| at.0) != loaded.start.home(&mind.name)
        })
        .count();
    assert!(moved > 0, "nobody went anywhere in a game minute");
    assert!(
        world.resource::<GossipTally>().unwrap().chats > 0,
        "nobody talked"
    );
}

#[test]
fn the_same_seed_plays_the_same_minute() {
    let play = |seed: u64| {
        let Built { mut world, minds } = built(seed);
        let mut schedule = Schedule::new();
        add_systems(&mut schedule);
        schedule.build(&mut world).unwrap();
        run(&mut world, &mut schedule, 3600);
        minds
            .iter()
            .map(|mind| {
                (
                    *world.get::<Whereabouts>(mind.entity).unwrap(),
                    world.get::<Drives>(mind.entity).unwrap().clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(5), play(5));
    assert_ne!(play(5), play(6));
}

/// The hamlet, with minds that hold beliefs of each other.
fn believing_hamlet() -> Documents<'static> {
    Documents {
        feelings: r#"{
            "drives": [
                { "name": "fed", "half_life_seconds": 180 },
                { "name": "rested", "half_life_seconds": 240 },
                { "name": "busy", "half_life_seconds": 200 },
                { "name": "company", "half_life_seconds": 150 }
            ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 } ],
            "traits": ["bold", "sociable"],
            "beliefs": { "linger_half_seconds": 30 }
        }"#,
        ..hamlet()
    }
}

#[test]
fn minds_hold_beliefs_only_where_the_feelings_document_says_so() {
    let Built { world, minds } = built(3);
    assert!(
        minds
            .iter()
            .all(|mind| world.get::<Beliefs>(mind.entity).is_none())
    );
    let Built { world, minds } = Loaded::parse(&believing_hamlet())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(3), &WorldSettings::default())
        .unwrap();
    assert_eq!(minds.len(), 6);
    assert!(minds.iter().all(|mind| {
        world
            .get::<Beliefs>(mind.entity)
            .is_some_and(Beliefs::is_empty)
    }));
}

#[test]
fn villagers_who_start_together_come_to_hold_beliefs_of_each_other() {
    let loaded = Loaded::parse(&believing_hamlet()).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let Built { mut world, minds } = loaded
        .build(FixedEntropy::new(3), &WorldSettings::default())
        .unwrap();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    // A game second: every mind has looked round its home, where two others live.
    run(&mut world, &mut schedule, 60);
    let rates = loaded.feelings.belief_rates().unwrap();
    assert_eq!(world.resource::<Census>().unwrap().belief_rates(), rates);
    let alice = minds.iter().find(|mind| mind.name == "alice").unwrap();
    let beliefs = world.get::<Beliefs>(alice.entity).unwrap();
    for housemate in ["agnes", "anne"] {
        let number = loaded.numbers.named(housemate).unwrap();
        assert!(beliefs.of(number, 1.0, &rates).is_some(), "{housemate}");
    }
    // And of nobody she has not seen.
    let barnaby = loaded.numbers.named("barnaby").unwrap();
    assert_eq!(beliefs.of(barnaby, 1.0, &rates), None);
}

#[test]
fn the_systems_are_listed_in_the_order_they_run() {
    // Twenty-four since Nov 15, when `hold` came before `finish_on_time`; twenty-five the same
    // day, when `walk` came between them. Every system after each is one place later.
    // Twenty-six the same day, when `hear` came after `witness`.
    // Twenty-seven since Nov 16, when `move_player` came after `walk`; twenty-eight with `shelter`
    // after it.
    // Twenty-nine with `crowd` after `perceive`.
    // Thirty since Nov 18, with `sleep` after `finish_on_time` (routines build 4); thirty-one
    // with `keep_habits` after `act` (routines build 6).
    // Thirty-two since Nov 19, with `keep_gatherings` after `keep_habits` (routines build 8a);
    // thirty-three with `tell_gatherings` after `share_beliefs`; thirty-four with
    // `plan_gatherings` after `keep_habits`; thirty-five with `attend_gatherings` after
    // `keep_gatherings`; thirty-six with `settle_contests` after `plan_gatherings` (8c);
    // thirty-seven with `lead_parades` after `keep_gatherings` (8d).
    // Thirty-eight since Nov 30, with `hold_lacks` after `show_doings` ("The class says what it
    // has").
    // Thirty-nine with `take_stocks` after `keep_habits` ("A stock that regrows").
    assert_eq!(SYSTEMS.len(), 39);
    assert_eq!(SYSTEMS[0], "advance_entropy");
    assert_eq!(SYSTEMS[2], "hold");
    assert_eq!(SYSTEMS[3], "walk");
    assert_eq!(SYSTEMS[4], "move_player");
    assert_eq!(SYSTEMS[5], "shelter");
    assert_eq!(SYSTEMS[6], "finish_on_time");
    assert_eq!(SYSTEMS[7], "sleep");
    assert_eq!(SYSTEMS[9], "catch_moods");
    assert_eq!(SYSTEMS[11], "show_minds");
    assert_eq!(SYSTEMS[13], "witness");
    assert_eq!(SYSTEMS[14], "hear");
    assert_eq!(SYSTEMS[18], "believe");
    assert_eq!(SYSTEMS[20], "share_beliefs");
    assert_eq!(SYSTEMS[21], "tell_gatherings");
    assert_eq!(SYSTEMS[22], "tell_news");
    assert_eq!(SYSTEMS[24], "keep_habits");
    assert_eq!(SYSTEMS[25], "take_stocks");
    assert_eq!(SYSTEMS[26], "plan_gatherings");
    assert_eq!(SYSTEMS[27], "settle_contests");
    assert_eq!(SYSTEMS[28], "keep_gatherings");
    assert_eq!(SYSTEMS[29], "lead_parades");
    assert_eq!(SYSTEMS[30], "attend_gatherings");
    assert_eq!(SYSTEMS[31], "land_acts");
    assert_eq!(SYSTEMS[32], "onlook");
    assert_eq!(SYSTEMS[33], "remember_acts");
    assert_eq!(SYSTEMS[34], "show_doings");
    assert_eq!(SYSTEMS[35], "hold_lacks");
    assert_eq!(SYSTEMS[36], "decide");
    assert_eq!(SYSTEMS[38], "survey_place_feelings");
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    let Built { mut world, .. } = built(1);
    schedule.build(&mut world).unwrap();
}

#[test]
fn chance_events_are_found_with_the_documents() {
    let loaded = loaded();
    assert_eq!(loaded.chance.kinds().len(), 1);
    let wolf = &loaded.chance.kinds()[0];
    assert_eq!(wolf.kind, loaded.events.kind("wolf_attack").unwrap());
    assert_eq!(wolf.regions, [loaded.geography.region("mill").unwrap()]);
    assert_eq!(wolf.about, loaded.numbers.named("wolf"));
    // A place nobody can find is a problem in the events document.
    let mut documents = hamlet();
    let events = documents.events.replace(r#"["mill"]"#, r#"["swamp"]"#);
    documents.events = &events;
    let errors = Loaded::parse(&documents).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].document, "events");
    assert!(errors[0].message.contains("swamp"));
}

#[test]
fn chance_events_happen_only_if_the_game_adds_them() {
    let total = |with_chance: bool| {
        let Built { mut world, .. } = built(3);
        let mut schedule = Schedule::new();
        add_systems(&mut schedule);
        if with_chance {
            add_chance_events(&mut schedule);
        }
        schedule
            .build(&mut world)
            .unwrap_or_else(|problems| panic!("{problems:?}"));
        run(&mut world, &mut schedule, 3600);
        world.resource::<ChanceEvents>().unwrap().total()
    };
    assert_eq!(total(false), 0, "a wolf came with nobody asking for chance");
    // One every five seconds for a minute.
    assert!(total(true) > 3, "no wolf came in a game minute");
}

#[test]
fn a_chance_event_is_witnessed() {
    let Built { mut world, minds } = built(3);
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    add_chance_events(&mut schedule);
    schedule.build(&mut world).unwrap();
    run(&mut world, &mut schedule, 3600);
    // Whoever was at the mill when a wolf came remembers it.
    let remembering = minds
        .iter()
        .filter(|mind| !world.get::<Episodes>(mind.entity).unwrap().is_empty())
        .count();
    assert!(
        remembering > 0,
        "wolves came to the mill and nobody remembers"
    );
}

#[test]
fn acts_are_linked_to_the_event_kinds_they_name() {
    // The hamlet's talk, remembered by the one talked to as the events document's one kind.
    let talk = r#""drives": { "company": 0.4 } }"#;
    let mut documents = hamlet();
    assert!(documents.affordances.contains(talk));
    let remembered = documents.affordances.replace(
        talk,
        r#""drives": { "company": 0.4 }, "remember": { "theirs": "wolf_attack" } }"#,
    );
    documents.affordances = &remembered;
    let loaded = Loaded::parse(&documents).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let linked = loaded
        .affordances
        .get(engine_minds::affordances::AffordanceId(3))
        .unwrap();
    assert_eq!(linked.action, "talk");
    assert_eq!(
        linked.remember_theirs.as_ref().unwrap().kind,
        loaded.events.kind("wolf_attack")
    );
    // A memory no event kind has is a problem in the affordances document.
    let unknown = remembered.replace("wolf_attack", "small_talk");
    documents.affordances = &unknown;
    let errors = Loaded::parse(&documents).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert_eq!(errors[0].document, "affordances");
    assert!(errors[0].message.contains("small_talk"), "{:?}", errors[0]);
}

/// A world document may say what a day is (routines, build 1), and a world built from one that
/// does has the day as a resource, for whatever reads the light. One that doesn't has none.
#[test]
fn a_world_whose_document_has_a_day_gets_it_as_a_resource() {
    use engine_minds::day::Day;
    let Built { world, .. } = built(1);
    assert!(
        world.resource::<Day>().is_none(),
        "the hamlet's document has no day"
    );
    let mut documents = hamlet();
    let with_a_day = format!(
        r#"{}, "day": {{ "seconds": 3600, "year_days": 365,
             "light": {{ "midsummer": 0.6667, "midwinter": 0.3333 }} }} }}"#,
        documents.world.trim_end().strip_suffix('}').unwrap()
    );
    documents.world = &with_a_day;
    let Built { world, .. } = Loaded::parse(&documents)
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let day = world.resource::<Day>().expect("the document has a day");
    assert_eq!((day.seconds, day.year_days), (3600.0, 365.0));
    // Noon on the first day, a quarter of a game hour in, and midnight.
    assert!(day.at(900.0).light > 0.99);
    assert_eq!(day.at(2700.0).light, 0.0);
}
