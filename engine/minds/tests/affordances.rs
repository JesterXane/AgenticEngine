//! Living Minds Phase 0 step 9: the affordances document. What each kind of entity offers, how long
//! it takes, and what it does to the doer's drives and moods.

use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::feelings::{Drives, Moods};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WORLD: &str = r#"{ "kinds": [
    { "name": "npc", "max": 50 },
    { "name": "stall", "max": 10 },
    { "name": "bed", "max": 20 }
] }"#;

const FEELINGS: &str = r#"{
    "drives": [
        { "name": "fed", "rate_per_second": 0 },
        { "name": "rested", "rate_per_second": 0 }
    ],
    "moods": [
        { "name": "cheerful", "rate_per_second": 0 },
        { "name": "irritated", "rate_per_second": 0 }
    ],
    "traits": []
}"#;

const AFFORDANCES: &str = r#"{
    "affordances": [
        { "action": "eat", "offered_by": "stall", "seconds": 300,
          "drives": { "fed": 0.6 }, "moods": { "cheerful": 0.1 } },
        { "action": "haggle", "offered_by": "stall", "seconds": 60,
          "moods": { "irritated": 0.2, "cheerful": -0.1 } },
        { "action": "sleep", "offered_by": "bed", "seconds": 28800,
          "drives": { "rested": 1, "fed": -0.3 } },
        { "action": "greet", "offered_by": "npc", "seconds": 5 }
    ]
}"#;

fn world() -> WorldSchema {
    WorldSchema::parse(WORLD).unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
}

fn affordances() -> Affordances {
    Affordances::parse(AFFORDANCES, &world(), &feelings()).unwrap()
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

#[test]
fn a_kind_has_an_id_from_its_place_in_the_world_document() {
    let world = world();
    assert_eq!(world.kind_id("npc"), Some(KindId(0)));
    assert_eq!(world.kind_id("bed"), Some(KindId(2)));
    assert_eq!(world.kind_id("dragon"), None);
}

#[test]
fn an_affordance_names_who_offers_it_and_what_it_does() {
    let affordances = affordances();
    assert_eq!(affordances.all().len(), 4);
    let eat = affordances.get(AffordanceId(0)).unwrap();
    assert_eq!(eat.action, "eat");
    assert_eq!(eat.offered_by, KindId(1));
    assert_eq!(eat.seconds, 300.0);
    // In the feelings document's order: fed, rested; cheerful, irritated.
    assert_eq!(eat.drives[..2], [0.6, 0.0]);
    assert_eq!(eat.moods[..2], [0.1, 0.0]);
    assert!(affordances.get(AffordanceId(4)).is_none());
}

#[test]
fn an_affordance_may_change_nothing() {
    let affordances = affordances();
    let greet = affordances.get(AffordanceId(3)).unwrap();
    assert_eq!(greet.drives, [0.0; 8]);
    assert_eq!(greet.moods, [0.0; 8]);
}

#[test]
fn a_kinds_affordances_are_listed_in_document_order() {
    let affordances = affordances();
    let stall: Vec<(AffordanceId, &str)> = affordances
        .offered_by(KindId(1))
        .map(|(id, affordance)| (id, affordance.action.as_str()))
        .collect();
    assert_eq!(
        stall,
        [(AffordanceId(0), "eat"), (AffordanceId(1), "haggle")]
    );
    assert_eq!(affordances.offered_by(KindId(9)).count(), 0);
}

#[test]
fn an_affordance_is_found_by_its_kind_and_action() {
    let affordances = affordances();
    assert_eq!(affordances.find(KindId(2), "sleep"), Some(AffordanceId(2)));
    assert_eq!(affordances.find(KindId(1), "sleep"), None);
}

/// The spec's drives data says which affordances satisfy a drive. That follows from the effects.
#[test]
fn the_affordances_that_satisfy_a_drive_are_those_that_raise_it() {
    let affordances = affordances();
    let fed = feelings().drive("fed").unwrap();
    let rested = feelings().drive("rested").unwrap();
    let raising = |drive: usize| -> Vec<AffordanceId> {
        affordances.satisfying(drive).map(|(id, _)| id).collect()
    };
    assert_eq!(
        raising(fed),
        [AffordanceId(0)],
        "sleeping lowers fed, so it doesn't count"
    );
    assert_eq!(raising(rested), [AffordanceId(2)]);
}

#[test]
fn doing_an_affordance_changes_the_doers_drives_and_moods() {
    let affordances = affordances();
    let mut drives = Drives::default();
    let mut moods = Moods::default();
    drives.set(0, 0.2);
    drives.set(1, 0.5);
    moods.set(0, 0.3);

    let eat = affordances.get(AffordanceId(0)).unwrap();
    eat.apply(Some(&mut drives), Some(&mut moods));
    assert_eq!(drives.get(0), 0.2 + 0.6);
    assert_eq!(drives.get(1), 0.5);
    assert_eq!(moods.get(0), 0.3 + 0.1);

    let sleep = affordances.get(AffordanceId(2)).unwrap();
    sleep.apply(Some(&mut drives), None);
    assert_eq!(drives.get(1), 1.0, "kept from 0 to 1");
    assert!((drives.get(0) - 0.5).abs() < 1e-6);
}

#[test]
fn an_npc_without_drives_or_moods_takes_the_rest() {
    let affordances = affordances();
    let mut moods = Moods::default();
    affordances
        .get(AffordanceId(0))
        .unwrap()
        .apply(None, Some(&mut moods));
    assert_eq!(moods.get(0), 0.1);
}

#[test]
fn every_problem_in_an_affordances_document_is_reported_at_once() {
    let errors = Affordances::parse(
        r#"{
            "affordances": [
                { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } },
                { "action": "eat", "offered_by": "stall", "seconds": 10 },
                { "action": "", "offered_by": "dragon", "seconds": -1 },
                { "action": "nap", "offered_by": "bed", "seconds": 60,
                  "drives": { "cheerful": 0.5, "rested": 2 }, "moods": { "bold": 0.1 }, "cost": 3 },
                { "action": "eat", "offered_by": "bed", "seconds": 1 }
            ]
        }"#,
        &world(),
        &feelings(),
    )
    .unwrap_err();
    assert!(
        has(&errors, "affordances[1]", "affordances[0] already"),
        "{errors:?}"
    );
    assert!(has(&errors, "affordances[2].action", "empty"), "{errors:?}");
    assert!(
        has(&errors, "affordances[2].offered_by", "isn't a kind"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[2].seconds", "0 or more"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[3].drives.cheerful", "isn't a drive"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[3].drives.rested", "-1 to 1"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "affordances[3].moods.bold", "isn't a mood"),
        "{errors:?}"
    );
    assert!(has(&errors, "affordances[3].cost", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 8, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "affordances"));
}

/// The same action may be offered by two kinds, with different effects.
#[test]
fn two_kinds_may_offer_an_action_of_the_same_name() {
    let affordances = Affordances::parse(
        r#"{ "affordances": [
            { "action": "rest", "offered_by": "bed", "seconds": 600, "drives": { "rested": 0.5 } },
            { "action": "rest", "offered_by": "stall", "seconds": 60, "drives": { "rested": 0.05 } }
        ] }"#,
        &world(),
        &feelings(),
    )
    .unwrap();
    assert_eq!(affordances.find(KindId(2), "rest"), Some(AffordanceId(0)));
    assert_eq!(affordances.find(KindId(1), "rest"), Some(AffordanceId(1)));
}

#[test]
fn an_affordances_document_needs_its_list_and_may_have_none() {
    let errors = Affordances::parse("{}", &world(), &feelings()).unwrap_err();
    assert!(has(&errors, "affordances", "missing"), "{errors:?}");
    let none = Affordances::parse(r#"{ "affordances": [] }"#, &world(), &feelings()).unwrap();
    assert!(none.all().is_empty());
}
