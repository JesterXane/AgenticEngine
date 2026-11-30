//! Different kinds of mind in one engine (`DECISIONS.md`, Nov 30, "The class says what it has"):
//! a personality class may list the drives, moods and parts it has; a lacked drive stays met and
//! a lacked mood stays at nothing, neither shown; an act may name the kinds that do it, and one
//! naming none is open to every kind that has the drives it serves; a mind without chatting
//! never chats, and one without gatherings neither knows of nor plans one.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::affordances::Affordances;
use engine_minds::decisions::{Doing, Intent};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::{Drives, GameTime, Moods};
use engine_minds::gatherings::KnownGatherings;
use engine_minds::gossip::{ChattedAt, GossipTally};
use engine_minds::inspect::inspect;
use engine_minds::kinds::Lacks;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PERSONALITIES: &str = r#"{ "classes": [
    { "name": "villager", "traits": { "bold": [0.5, 0.5] },
      "drives": { "fed": [0.9, 0.9], "company": [0.3, 0.3] } },
    { "name": "beast",
      "has": { "drives": ["fed"], "moods": ["afraid", "angry"], "parts": [] },
      "traits": { "bold": [0.8, 0.8] }, "drives": { "fed": [0.2, 0.2] } }
] }"#;

fn documents(personalities: &'static str) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "beast", "max": 2 },
                { "name": "stall", "max": 2 } ] }"#,
        geography: r#"{ "regions": [ { "name": "green" } ], "links": [],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1440 },
                        { "name": "company", "half_life_seconds": 300 } ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 },
                       { "name": "cheerful", "half_life_seconds": 240 },
                       { "name": "angry", "half_life_seconds": 240 } ],
            "traits": ["bold"]
        }"#,
        personalities,
        affordances: r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 20, "by": ["villager"],
              "drives": { "fed": 0.5 }, "moods": { "cheerful": 0.3 } },
            { "action": "gnaw", "offered_by": "stall", "seconds": 20, "by": ["beast"],
              "drives": { "fed": 0.5 }, "moods": { "cheerful": 0.3 } },
            { "action": "talk", "offered_by": "villager", "seconds": 10,
              "drives": { "company": 0.5 } }
        ] }"#,
        events: r#"{ "events": [] }"#,
        gossip: r#"{ "chats_per_hour": 600, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{ "entities": { "villager": ["alice", "agnes"], "beast": ["wolf"],
                "stall": ["bones"] },
            "homes": { "alice": "green", "agnes": "green", "wolf": "green", "bones": "green" },
            "knows": { "villager": ["green", "bones"], "beast": ["green", "bones"] } }"#,
    }
}

#[test]
fn a_class_says_what_it_has() {
    let loaded =
        Loaded::parse(&documents(PERSONALITIES)).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let beast = loaded.personalities.class("beast").unwrap();
    let has = beast.has.as_ref().expect("the beast lists what it has");
    assert_eq!(has.drives, vec![true, false]);
    assert_eq!(has.moods, vec![true, false, true]);
    assert!(!has.chats && !has.gatherings && !has.planning && !has.home);
    assert!(
        loaded
            .personalities
            .class("villager")
            .unwrap()
            .has
            .is_none()
    );
    // An act naming the beast is the beast's alone.
    let gnaw = &loaded.affordances.all()[1];
    assert_eq!(gnaw.by, vec![loaded.world.kind_id("beast").unwrap()]);
    let refused = |text: String, wanted: &str| {
        let errors: Vec<String> = Loaded::parse(&documents(Box::leak(text.into_boxed_str())))
            .err()
            .unwrap_or_default()
            .iter()
            .map(|error| format!("{} {}: {}", error.document, error.path, error.message))
            .collect();
        assert!(
            errors.iter().any(|error| error.contains(wanted)),
            "{wanted} in {errors:#?}"
        );
    };
    refused(
        PERSONALITIES.replace(r#""drives": ["fed"]"#, r#""drives": ["fed", "thirst"]"#),
        "personalities classes[1].has.drives[1]: \"thirst\" isn't a drive in the feelings document",
    );
    refused(
        PERSONALITIES.replace(r#""parts": []"#, r#""parts": ["flying"]"#),
        "personalities classes[1].has.parts[0]: has to be one of chats, gatherings, planning and home",
    );
    refused(
        PERSONALITIES.replace(
            r#""fed": [0.2, 0.2] }"#,
            r#""fed": [0.2, 0.2], "company": [0.5, 0.5] }"#,
        ),
        "personalities classes[1].drives.company: class \"beast\" lacks this drive",
    );
    let affordances = documents(PERSONALITIES)
        .affordances
        .replace(r#""by": ["beast"]"#, r#""by": ["dragon"]"#);
    let mut wrong = documents(PERSONALITIES);
    wrong.affordances = Box::leak(affordances.into_boxed_str());
    let errors = Loaded::parse(&wrong).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "affordances[1].by[0]"),
        "{errors:#?}"
    );
}

fn built() -> (World, Schedule, [Entity; 3]) {
    let Built { mut world, minds } = Loaded::parse(&documents(PERSONALITIES))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let people = [named("alice"), named("agnes"), named("wolf")];
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    (world, schedule, people)
}

/// The wolf lacks company and cheer: its company stays met and its cheer at nothing, though it
/// gnaws (which cheers) and time passes; the villagers' company fades. Neither lacked one is in
/// its panel. It never eats at the stall (the villagers' act) or talks (it lacks company), and it
/// never chats.
#[test]
fn a_mind_keeps_to_what_its_class_has() {
    let (mut world, mut schedule, [alice, agnes, wolf]) = built();
    assert!(world.get::<Lacks>(wolf).is_some());
    assert!(world.get::<Lacks>(alice).is_none());
    assert!(world.get::<ChattedAt>(wolf).is_none());
    assert!(world.get::<ChattedAt>(alice).is_some());
    let affordances = world.resource::<Affordances>().unwrap().clone();
    let action = |world: &World, who: Entity| match world.get::<Intent>(who).unwrap().doing() {
        Doing::Acting { affordance, .. } => {
            Some(affordances.get(affordance).unwrap().action.clone())
        }
        _ => None,
    };
    let mut gnawed = false;
    for step in 1..=2400u32 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 4.0;
        schedule.run(&mut world);
        if step == 1 {
            // The villagers start lonely (0.3) and are not held; the wolf's company is.
            assert!(world.get::<Drives>(alice).unwrap().get(1) < 0.5);
            assert!(world.get::<Drives>(agnes).unwrap().get(1) < 0.5);
            assert_eq!(world.get::<Drives>(wolf).unwrap().get(1), 1.0);
        }
        match action(&world, wolf).as_deref() {
            Some("gnaw") => gnawed = true,
            Some(other) => panic!("the wolf does {other}"),
            None => {}
        }
        let chats = world.resource::<GossipTally>().unwrap().met().to_vec();
        assert!(
            !chats.iter().any(|(a, b)| *a == wolf || *b == wolf),
            "the wolf chats"
        );
    }
    assert!(gnawed, "the wolf gnaws");
    assert_eq!(world.get::<Drives>(wolf).unwrap().get(1), 1.0);
    assert_eq!(world.get::<Moods>(wolf).unwrap().get(1), 0.0);
    let view = inspect(&world, wolf).unwrap();
    assert!(
        view.drives.iter().all(|(name, _)| name != "company"),
        "{:?}",
        view.drives
    );
    assert!(
        view.moods.iter().all(|(name, _)| name != "cheerful"),
        "{:?}",
        view.moods
    );
    assert!(view.moods.iter().any(|(name, _)| name == "angry"));
    assert!(world.get::<KnownGatherings>(wolf).is_none());
}

/// A home may be a thing slept in, not only a house: the wolf's den (the wolf as a mind, Nov 30,
/// "A den in the wood"). A mind is no home.
#[test]
fn a_home_may_be_any_thing_but_a_mind() {
    let mut written = documents(PERSONALITIES);
    // The den is slept in.
    written.feelings = r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1440 },
                        { "name": "company", "half_life_seconds": 300 } ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 },
                       { "name": "cheerful", "half_life_seconds": 240 },
                       { "name": "angry", "half_life_seconds": 240 } ],
            "traits": ["bold"],
            "sleep": { "build_seconds": 2730, "drain_seconds": 630, "sleep_at": 0.6,
                       "wake_at": 0.17, "light_moves": 0.1, "too_tired": 0.8 }
        }"#;
    written.affordances = r#"{ "affordances": [
            { "action": "sleep", "offered_by": "den", "sleep": { "pull": 3 } } ] }"#;
    written.world = r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "beast", "max": 2 },
            { "name": "stall", "max": 2 }, { "name": "den", "max": 1 } ] }"#;
    written.start = r#"{ "entities": { "villager": ["alice", "agnes"], "beast": ["wolf"],
            "stall": ["bones"], "den": ["den"] },
        "homes": { "alice": "green", "agnes": "green", "wolf": "green", "bones": "green", "den": "green" },
        "knows": { "villager": ["green", "bones"], "beast": ["green", "bones", "den"] },
        "people": { "wolf": { "house": "den" } } }"#;
    let Built { world, minds } = Loaded::parse(&written)
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let wolf = minds
        .iter()
        .find(|mind| mind.name == "wolf")
        .unwrap()
        .entity;
    assert!(
        world
            .get::<engine_minds::homes::Home>(wolf)
            .unwrap()
            .0
            .is_some()
    );
    written.start = r#"{ "entities": { "villager": ["alice", "agnes"], "beast": ["wolf"],
            "stall": ["bones"], "den": ["den"] },
        "homes": { "alice": "green", "agnes": "green", "wolf": "green", "bones": "green", "den": "green" },
        "knows": { "villager": ["green", "bones"] },
        "people": { "agnes": { "house": "alice" } } }"#;
    let errors = Loaded::parse(&written).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "people.agnes.house" && error.message.contains("a mind")),
        "{errors:#?}"
    );
}
