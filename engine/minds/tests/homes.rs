//! Living Minds routines build 3: a start state for each NPC, and houses (`DECISIONS.md`, Nov 15,
//! "routines build 3: start states, an NPC editor, built regions, households and housemates";
//! Nov 18, "routines build 3: what a house is, who lives where, housemates' fondness, and what a
//! start state sets"). A house is a thing in the world; a villager's start state names its house
//! or none, and may set any starting value; housemates begin fond of each other.

use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::{Drives, Moods, Traits};
use engine_minds::homes::Home;
use engine_minds::places::{PlaceFeelings, PlaceTime, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::Kind;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const START: &str = r#"{
    "entities": {
        "villager": ["alice", "agnes", "anne", "barnaby", "bess", "clement"],
        "stall": ["bakery"],
        "hearth": ["farmhouse"],
        "field": ["barley_field"],
        "house": ["cottage", "hut"]
    },
    "homes": {
        "alice": "farm", "agnes": "farm", "anne": "farm",
        "barnaby": "market", "bess": "market", "clement": "market",
        "bakery": "market", "farmhouse": "farm", "barley_field": "farm",
        "cottage": "farm", "hut": "market"
    },
    "knows": { "villager": ["market", "mill", "farm", "bakery", "farmhouse", "barley_field"] },
    "relationships": [
        { "between": ["alice", "agnes"], "trust": 0.9, "affection": 0.8 }
    ],
    "housemates": { "trust": [0.5, 0.7], "affection": [0.5, 0.7] },
    "people": {
        "alice": { "house": "cottage" },
        "agnes": { "house": "cottage" },
        "anne": { "house": null },
        "barnaby": { "house": "hut" },
        "bess": { "house": "hut" },
        "clement": {
            "house": "hut",
            "drives": { "fed": 0.95 },
            "moods": { "afraid": 0.4 },
            "traits": { "bold": 0.8 },
            "places": { "mill": -0.5 }
        }
    }
}"#;

/// A hamlet of six villagers in three regions, with two houses, and `start` as its start
/// document.
fn hamlet(start: &'static str) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [
            { "name": "villager", "max": 6 },
            { "name": "stall", "max": 2 },
            { "name": "hearth", "max": 2 },
            { "name": "field", "max": 2 },
            { "name": "house", "max": 4 }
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
                { "name": "fed", "half_life_seconds": 1440 },
                { "name": "rested", "half_life_seconds": 1920 },
                { "name": "busy", "half_life_seconds": 1600 },
                { "name": "company", "half_life_seconds": 1200 }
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
            { "action": "eat", "offered_by": "stall", "seconds": 60, "drives": { "fed": 0.7 } },
            { "action": "rest", "offered_by": "hearth", "seconds": 120, "drives": { "rested": 0.7 } },
            { "action": "work", "offered_by": "field", "seconds": 450, "drives": { "busy": 0.7 } },
            { "action": "talk", "offered_by": "villager", "seconds": 30,
              "drives": { "company": 0.4 } }
        ] }"#,
        events: r#"{ "events": [] }"#,
        gossip: r#"{ "chats_per_hour": 120, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start,
    }
}

fn built(seed: u64) -> Built {
    Loaded::parse(&hamlet(START))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(seed), &WorldSettings::default())
        .unwrap()
}

fn mind(built: &Built, name: &str) -> engine_ecs::entity::Entity {
    built
        .minds
        .iter()
        .find(|mind| mind.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .entity
}

/// A house is a thing in the world, in its region; each villager's start state names its house,
/// or none for the homeless, and housemates share one.
#[test]
fn a_villager_lives_in_the_house_its_start_state_names() {
    let built = built(1);
    let home = |name: &str| *built.world.get::<Home>(mind(&built, name)).unwrap();
    let cottage = home("alice").0.expect("alice has a house");
    assert_eq!(home("agnes").0, Some(cottage));
    assert_eq!(home("anne"), Home(None), "anne is homeless");
    let hut = home("barnaby").0.expect("barnaby has a house");
    assert_ne!(hut, cottage);
    for name in ["bess", "clement"] {
        assert_eq!(home(name).0, Some(hut), "{name}");
    }
    // The houses are things of their kind, standing in their regions.
    let house_kind = built.world.get::<Kind>(cottage).unwrap();
    assert_eq!(built.world.get::<Kind>(hut).unwrap(), house_kind);
    let farm = built
        .world
        .get::<Whereabouts>(mind(&built, "alice"))
        .unwrap();
    assert_eq!(built.world.get::<Whereabouts>(cottage).unwrap(), farm);
}

/// Housemates begin fond of each other, trust and affection drawn from the housemates' ranges
/// (0.5 to 0.7), both ways; a relationship the start document gives wins.
#[test]
fn housemates_begin_fond_of_each_other() {
    for seed in 1..=5 {
        let built = built(seed);
        let regard = |of: &str, toward: &str| {
            built
                .world
                .get::<Relationships>(mind(&built, of))
                .unwrap()
                .toward(mind(&built, toward))
        };
        for (of, toward) in [
            ("barnaby", "bess"),
            ("bess", "barnaby"),
            ("barnaby", "clement"),
            ("clement", "bess"),
        ] {
            let regard = regard(of, toward).unwrap_or_else(|| panic!("{of} toward {toward}"));
            assert!(
                (0.5..=0.7).contains(&regard.trust) && (0.5..=0.7).contains(&regard.affection),
                "seed {seed}: {of} toward {toward}: {regard:?}"
            );
            assert_eq!(regard.fear, 0.0);
        }
        // Given in the document, so not drawn.
        let given = regard("alice", "agnes").unwrap();
        assert!((given.trust - 0.9).abs() < 0.01 && (given.affection - 0.8).abs() < 0.01);
        // Not housemates: nothing drawn between them.
        assert_eq!(regard("anne", "alice"), None);
    }
}

/// A start state may set any starting value, which wins over what would be drawn.
#[test]
fn a_start_state_sets_any_starting_value() {
    for seed in 1..=3 {
        let built = built(seed);
        let clement = mind(&built, "clement");
        let world = &built.world;
        assert!((world.get::<Drives>(clement).unwrap().get(0) - 0.95).abs() < 1.0e-6);
        assert!((world.get::<Moods>(clement).unwrap().get(0) - 0.4).abs() < 1.0e-6);
        assert!((world.get::<Traits>(clement).unwrap().get(0) - 0.8).abs() < 1.0e-6);
        let mill = engine_minds::geography::RegionId(1);
        let felt = world.get::<PlaceFeelings>(clement).unwrap().feeling(
            mill,
            PlaceTime {
                now: 0.0,
                rate_per_second: 0.0,
            },
        );
        // Place feelings are kept in 16 bits, so a value reads back within a step of 2^-15.
        assert!((felt + 0.5).abs() < 1.0e-4, "seed {seed}: {felt}");
    }
}

/// Every problem in the new parts of the start document is named at its path.
#[test]
fn a_start_states_problems_are_named_at_their_paths() {
    let bad = |start: &'static str| -> Vec<String> {
        match Loaded::parse(&hamlet(start)) {
            Ok(_) => panic!("{start} should not read"),
            Err(errors) => errors.iter().map(|error| error.path.clone()).collect(),
        }
    };
    let with = |people: &str, housemates: &str| -> &'static str {
        let text = START
            .replace(
                r#""housemates": { "trust": [0.5, 0.7], "affection": [0.5, 0.7] }"#,
                housemates,
            )
            .replacen(r#""alice": { "house": "cottage" }"#, people, 1);
        Box::leak(text.into_boxed_str())
    };
    let housemates = r#""housemates": { "trust": [0.5, 0.7], "affection": [0.5, 0.7] }"#;
    assert!(
        bad(with(r#""alice": { "house": "palace" }"#, housemates))
            .contains(&"people.alice.house".to_owned())
    );
    assert!(
        bad(with(r#""alice": { "house": "bakery" }"#, housemates))
            .contains(&"people.alice.house".to_owned())
    );
    assert!(
        bad(with(
            r#""alice": { "drives": { "hunger": 0.5 } }"#,
            housemates
        ))
        .contains(&"people.alice.drives.hunger".to_owned())
    );
    assert!(
        bad(with(r#""alice": { "drives": { "fed": 1.5 } }"#, housemates))
            .contains(&"people.alice.drives.fed".to_owned())
    );
    assert!(
        bad(with(
            r#""alice": { "places": { "moon": 0.1 } }"#,
            housemates
        ))
        .contains(&"people.alice.places.moon".to_owned())
    );
    assert!(
        bad(with(
            r#""alice": { "house": "cottage" }, "zed": { "house": null }"#,
            housemates
        ))
        .contains(&"people.zed".to_owned())
    );
    assert!(
        bad(with(
            r#""alice": { "house": "cottage" }"#,
            r#""housemates": { "trust": [0.8, 0.2], "affection": [0.5, 0.7] }"#
        ))
        .contains(&"housemates.trust".to_owned())
    );
}
