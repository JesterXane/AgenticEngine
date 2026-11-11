//! Living Minds Phase 0 step 10, the data: an affordance's appeal, the decisions document, and the
//! homes that say where a named entity is usually found.

use engine_minds::affordances::{AffordanceId, Affordances, Appeal};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::DecisionSettings;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WORLD: &str =
    r#"{ "kinds": [ { "name": "npc", "max": 10 }, { "name": "stall", "max": 4 } ] }"#;

const FEELINGS: &str = r#"{
    "drives": [ { "name": "fed", "rate_per_second": 0 } ],
    "moods": [
        { "name": "irritated", "rate_per_second": 0 },
        { "name": "cheerful", "rate_per_second": 0 }
    ],
    "traits": ["patient", "fussy"]
}"#;

const GEOGRAPHY: &str = r#"{
    "regions": [ { "name": "home" }, { "name": "market" } ],
    "links": [ { "between": ["home", "market"], "cost": 2 } ],
    "place_feelings": { "rate_per_second": 0 }
}"#;

const DECISIONS: &str = r#"{
    "need": 1,
    "idle_score": 0.2,
    "idle_seconds": 60,
    "intent_temperature": 0.5,
    "target_temperature": 0.8,
    "place": 1,
    "travel": 0.1,
    "fear_detour": 3,
    "seconds_per_cost": 120
}"#;

fn world() -> WorldSchema {
    WorldSchema::parse(WORLD).unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
}

fn geography() -> Geography {
    Geography::parse(GEOGRAPHY).unwrap()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

// --- an affordance's appeal ---

#[test]
fn an_affordance_may_say_what_pulls_an_npc_toward_it() {
    let affordances = Affordances::parse(
        r#"{ "affordances": [
            { "action": "complain", "offered_by": "stall", "seconds": 30,
              "appeal": {
                  "base": -0.5,
                  "moods": { "irritated": 0.8 },
                  "traits": { "patient": -0.6, "fussy": 0.4 },
                  "trust": 0.1, "affection": -0.2, "fear": -1.5
              } }
        ] }"#,
        &world(),
        &feelings(),
    )
    .unwrap();
    let appeal = affordances.get(AffordanceId(0)).unwrap().appeal;
    assert_eq!(appeal.base, -0.5);
    // In the feelings document's order: irritated, cheerful; patient, fussy.
    assert_eq!(appeal.moods[..2], [0.8, 0.0]);
    assert_eq!(appeal.traits[..2], [-0.6, 0.4]);
    assert_eq!(
        (appeal.trust, appeal.affection, appeal.fear),
        (0.1, -0.2, -1.5)
    );
}

#[test]
fn an_affordance_with_no_appeal_pulls_neither_way() {
    let affordances = Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300 },
            { "action": "greet", "offered_by": "npc", "seconds": 5, "appeal": { "affection": 1 } }
        ] }"#,
        &world(),
        &feelings(),
    )
    .unwrap();
    assert_eq!(
        affordances.get(AffordanceId(0)).unwrap().appeal,
        Appeal::default()
    );
    let greet = affordances.get(AffordanceId(1)).unwrap().appeal;
    assert_eq!(greet.affection, 1.0);
    assert_eq!((greet.base, greet.trust, greet.fear), (0.0, 0.0, 0.0));
}

/// A weight isn't held to a range: a game may make fear outweigh everything.
#[test]
fn every_problem_in_an_appeal_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300,
              "appeal": {
                  "base": "high",
                  "moods": { "fed": 1, "cheerful": 40 },
                  "traits": { "bold": 1 },
                  "fear": [1],
                  "greed": 2
              } }
        ] }"#,
        &world(),
        &feelings(),
    )
    .unwrap_err();
    assert!(
        has(&errors, "affordances[0].appeal.base", "number"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.moods.fed", "isn't a mood"),
        "{errors:?}"
    );
    assert!(
        has(
            &errors,
            "affordances[0].appeal.traits.bold",
            "isn't a trait"
        ),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.fear", "number"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.greed", "unknown"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 5, "{:#?}", report(&errors));
}

// --- the decisions document ---

#[test]
fn the_decisions_document_gives_nine_values() {
    let decisions = DecisionSettings::parse(DECISIONS).unwrap();
    assert_eq!(decisions.need, 1.0);
    assert_eq!(decisions.idle_score, 0.2);
    assert_eq!(decisions.idle_seconds, 60.0);
    assert_eq!(decisions.intent_temperature, 0.5);
    assert_eq!(decisions.target_temperature, 0.8);
    assert_eq!(decisions.place, 1.0);
    assert_eq!(decisions.travel, 0.1);
    assert_eq!(decisions.fear_detour, 3.0);
    assert_eq!(decisions.seconds_per_cost, 120.0);
}

/// No engine defaults, as with gossip: the spec's temperatures are starting values to tune.
#[test]
fn every_decisions_value_is_required() {
    let errors = DecisionSettings::parse("{}").unwrap_err();
    for key in [
        "need",
        "idle_score",
        "idle_seconds",
        "intent_temperature",
        "target_temperature",
        "place",
        "travel",
        "fear_detour",
        "seconds_per_cost",
    ] {
        assert!(has(&errors, key, "missing"), "{key}: {errors:?}");
    }
    assert_eq!(errors.len(), 9, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "decisions"));
}

#[test]
fn every_decisions_value_has_to_be_usable() {
    let errors = DecisionSettings::parse(
        r#"{
            "need": "lots",
            "idle_score": 0,
            "idle_seconds": 0,
            "intent_temperature": 0,
            "target_temperature": -1,
            "place": 0,
            "travel": -0.1,
            "fear_detour": -2,
            "seconds_per_cost": -5,
            "mood": 3
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "need", "a number"), "{errors:?}");
    assert!(has(&errors, "idle_seconds", "above 0"), "{errors:?}");
    assert!(has(&errors, "intent_temperature", "above 0"), "{errors:?}");
    assert!(has(&errors, "target_temperature", "above 0"), "{errors:?}");
    assert!(has(&errors, "travel", "0 or more"), "{errors:?}");
    assert!(has(&errors, "fear_detour", "0 or more"), "{errors:?}");
    assert!(has(&errors, "seconds_per_cost", "0 or more"), "{errors:?}");
    assert!(has(&errors, "mood", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 8, "{:#?}", report(&errors));
}

// --- homes ---

const START: &str = r#"{
    "entities": { "npc": ["ada", "bob"], "stall": ["bakery"] },
    "homes": { "bakery": "market", "ada": "home" }
}"#;

#[test]
fn a_named_entity_may_have_a_home() {
    let start = StartState::parse(START, &world(), &geography()).unwrap();
    assert_eq!(start.home("bakery"), Some(RegionId(1)));
    assert_eq!(start.home("ada"), Some(RegionId(0)));
    assert_eq!(start.home("bob"), None, "bob has none");
    assert_eq!(start.home("nobody"), None);
}

#[test]
fn homes_may_be_left_out() {
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada"] } }"#,
        &world(),
        &geography(),
    )
    .unwrap();
    assert_eq!(start.home("ada"), None);
}

#[test]
fn every_problem_in_the_homes_is_reported() {
    let errors = StartState::parse(
        r#"{
            "entities": { "npc": ["ada", "bob"] },
            "homes": { "ada": "castle", "cyd": "home", "bob": 3, "bob": "home" }
        }"#,
        &world(),
        &geography(),
    )
    .unwrap_err();
    assert!(has(&errors, "homes.ada", "isn't a region"), "{errors:?}");
    assert!(
        has(&errors, "homes.cyd", "isn't a named entity"),
        "{errors:?}"
    );
    assert!(has(&errors, "homes.bob", "isn't a region"), "{errors:?}");
    assert!(has(&errors, "homes.bob", "twice"), "{errors:?}");
    assert_eq!(errors.len(), 4, "{:#?}", report(&errors));
}

/// Regions are numbers 0 and 1, npcs 2 to 11 (ada 2, bob 3), stalls 12 to 15 (bakery 12).
#[test]
fn a_number_gives_its_home_and_its_kinds_id() {
    let start = StartState::parse(START, &world(), &geography()).unwrap();
    let numbers = EntityNumbers::new(&geography(), &world(), &start);
    assert_eq!(numbers.home(EntityNumber(12)), Some(RegionId(1)));
    assert_eq!(numbers.home(EntityNumber(2)), Some(RegionId(0)));
    assert_eq!(numbers.home(EntityNumber(3)), None, "bob has no home");
    assert_eq!(numbers.home(EntityNumber(5)), None, "a spare number");
    assert_eq!(numbers.home(EntityNumber(0)), None, "a region has none");
    assert_eq!(numbers.home(EntityNumber(99)), None);

    assert_eq!(numbers.kind_id(EntityNumber(12)), Some(KindId(1)));
    assert_eq!(numbers.kind_id(EntityNumber(3)), Some(KindId(0)));
    assert_eq!(
        numbers.kind_id(EntityNumber(1)),
        None,
        "a region has no kind id"
    );
    assert_eq!(numbers.kind_id(EntityNumber(99)), None);
}
