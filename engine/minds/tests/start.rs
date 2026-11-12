//! Living Minds Phase 0 step 17: a village's starting state as data. The start document's
//! `knows` and `relationships` parts, in the format the owner approved (`DECISIONS.md`, "Living
//! Minds showcase, step 17").

use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::data::{DataError, WorldSchema};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::Whereabouts;
use engine_minds::relationships::SLOTS;
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const FORD: RegionId = RegionId(2);

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "ford" } ],
            "links": [],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn world() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 40 }, { "name": "stall", "max": 4 },
                        { "name": "beast", "max": 2 } ] }"#,
    )
    .unwrap()
}

/// The owner's example, with a third villager so `between` has two to name.
const START: &str = r#"{
    "entities": { "villager": ["ada", "bo", "cal"], "stall": ["bakery"], "beast": ["wolf"] },
    "homes": { "ada": "mill", "bo": "market", "bakery": "market" },
    "knows": {
        "villager": ["market", "mill", "bakery"],
        "ada": ["ford"]
    },
    "relationships": [
        { "of": "ada", "toward": "bo", "trust": 0.6, "affection": 0.5 },
        { "between": ["bo", "cal"], "trust": 0.4, "affection": 0.7, "fear": 0 }
    ]
}"#;

fn start() -> StartState {
    StartState::parse(START, &world(), &geography()).unwrap()
}

fn errors_of(text: &str) -> Vec<DataError> {
    StartState::parse(text, &world(), &geography()).unwrap_err()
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

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

// --- what an entity knows at the start ---

/// A villager knows what its kind knows, what it is given by name, its home region, and everyone
/// it has a relationship with.
#[test]
fn an_entity_knows_its_kinds_list_its_own_its_home_and_its_relations() {
    let start = start();
    let ada = start.knows("ada");
    assert_eq!(ada.regions, [MARKET, MILL, FORD], "in region order");
    assert_eq!(
        ada.entities,
        ["bakery", "bo"],
        "the kind's stall, then whom she regards"
    );

    let cal = start.knows("cal");
    assert_eq!(cal.regions, [MARKET, MILL], "no home, and not the ford");
    assert_eq!(cal.entities, ["bakery", "bo"]);

    // Bo is regarded by Ada, which doesn't make him know her; he and Cal know each other.
    assert_eq!(start.knows("bo").entities, ["bakery", "cal"]);
}

/// An entity whose kind has no list knows its home and nothing else.
#[test]
fn an_entity_with_nothing_listed_knows_only_its_home() {
    let start = start();
    let bakery = start.knows("bakery");
    assert_eq!(bakery.regions, [MARKET]);
    assert!(bakery.entities.is_empty());
    let wolf = start.knows("wolf");
    assert!(wolf.regions.is_empty() && wolf.entities.is_empty());
    let nobody = start.knows("nobody");
    assert!(nobody.regions.is_empty() && nobody.entities.is_empty());
}

/// What an entity knows, as the component a game gives it.
#[test]
fn what_an_entity_knows_becomes_its_known_entities() {
    let start = start();
    let numbers = EntityNumbers::new(&geography(), &world(), &start);
    let known = start.known_entities("ada", &numbers);
    for region in [MARKET, MILL, FORD] {
        assert!(known.knows(numbers.of_region(region).unwrap()));
    }
    assert!(known.knows(numbers.named("bakery").unwrap()));
    assert!(known.knows(numbers.named("bo").unwrap()));
    assert!(!known.knows(numbers.named("cal").unwrap()));
    assert!(!known.knows(numbers.named("wolf").unwrap()));
    assert_eq!(known.count(), 5);
}

// --- relationships ---

#[test]
fn of_and_toward_is_one_way_and_between_is_both() {
    let start = start();
    let ada = start.relationships_of("ada");
    assert_eq!(ada.len(), 1);
    assert_eq!(ada[0].0, "bo");
    assert!(close(ada[0].1.trust, 0.6) && close(ada[0].1.affection, 0.5));
    assert_eq!(ada[0].1.fear, 0.0, "left out, so 0");

    let bo = start.relationships_of("bo");
    assert_eq!(bo.len(), 1, "Ada's regard for him isn't his for her");
    assert_eq!(bo[0].0, "cal");
    let cal = start.relationships_of("cal");
    assert_eq!(cal.len(), 1);
    assert_eq!(cal[0].0, "bo");
    assert!(close(cal[0].1.trust, 0.4) && close(cal[0].1.affection, 0.7));
    assert!(start.relationships_of("wolf").is_empty());
}

/// Relationships are kept by entity handle, which a game has only once it has spawned everyone.
#[test]
fn relationships_become_the_component_once_everyone_is_spawned() {
    let start = start();
    let mut world = World::new();
    let names = ["ada", "bo", "cal"];
    let spawned: Vec<Entity> = names
        .iter()
        .map(|_| world.spawn(Whereabouts(MARKET)))
        .collect();
    let entity_of = |name: &str| {
        names
            .iter()
            .position(|known| *known == name)
            .map(|at| spawned[at])
    };
    let ada = start.relationships("ada", entity_of);
    assert_eq!(ada.len(), 1);
    assert!(close(ada.toward(spawned[1]).unwrap().trust, 0.6));
    let cal = start.relationships("cal", entity_of);
    assert!(close(cal.toward(spawned[1]).unwrap().affection, 0.7));
    // Someone the game didn't spawn is left out, not a panic.
    let alone = start.relationships("ada", |_| None);
    assert!(alone.is_empty());
}

// --- the parts are optional ---

#[test]
fn a_start_document_needs_neither_part() {
    let start = StartState::parse(
        r#"{ "entities": { "villager": ["ada"] }, "homes": { "ada": "mill" } }"#,
        &world(),
        &geography(),
    )
    .unwrap();
    assert_eq!(start.knows("ada").regions, [MILL], "its home, as ever");
    assert!(start.relationships_of("ada").is_empty());
}

// --- errors ---

#[test]
fn every_problem_in_knows_is_reported() {
    let errors = errors_of(
        r#"{
            "entities": { "villager": ["ada", "bo"], "stall": ["stall"] },
            "knows": {
                "villager": ["market", "dragon", 7],
                "ada": "mill",
                "nobody": ["mill"],
                "stall": ["mill"]
            }
        }"#,
    );
    assert!(
        has(
            &errors,
            "knows.villager[1]",
            "isn't a region or a named entity"
        ),
        "{:#?}",
        report(&errors)
    );
    assert!(
        has(&errors, "knows.villager[2]", "name"),
        "{:#?}",
        report(&errors)
    );
    assert!(has(&errors, "knows.ada", "array"), "{:#?}", report(&errors));
    assert!(
        has(&errors, "knows.nobody", "isn't a kind or a named entity"),
        "{:#?}",
        report(&errors)
    );
    assert!(
        has(&errors, "knows.stall", "both a kind and an entity"),
        "{:#?}",
        report(&errors)
    );
    assert_eq!(errors.len(), 5, "{:#?}", report(&errors));
}

#[test]
fn every_problem_in_relationships_is_reported() {
    let errors = errors_of(
        r#"{
            "entities": { "villager": ["ada", "bo", "cal"] },
            "relationships": [
                { "of": "ada", "toward": "bo", "trust": 0.5 },
                { "of": "ada", "toward": "bo", "trust": 0.9 },
                { "between": ["bo", "ada"] },
                { "of": "ada", "toward": "ada" },
                { "of": "ada", "toward": "dragon" },
                { "of": "cal" },
                { "between": ["cal"] },
                { "of": "cal", "toward": "bo", "trust": 1.5, "fear": "lots", "liking": 1 },
                7
            ]
        }"#,
    );
    let listed = report(&errors);
    assert!(
        has(
            &errors,
            "relationships[1]",
            "already given by relationships[0]"
        ),
        "{listed:#?}"
    );
    // `between` gives Bo toward Ada, which is new, and Ada toward Bo, which isn't.
    assert!(
        has(
            &errors,
            "relationships[2]",
            "already given by relationships[0]"
        ),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[3]", "toward itself"),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[4].toward", "isn't a named entity"),
        "{listed:#?}"
    );
    assert!(
        has(
            &errors,
            "relationships[5]",
            "`of` and `toward`, or `between`"
        ),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[6].between", "two names"),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[7].trust", "0 to 1"),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[7].fear", "0 to 1"),
        "{listed:#?}"
    );
    assert!(
        has(&errors, "relationships[7].liking", "unknown"),
        "{listed:#?}"
    );
    assert!(has(&errors, "relationships[8]", "object"), "{listed:#?}");
    assert_eq!(errors.len(), 10, "{listed:#?}");
}

/// An entity has 32 relationship slots, so a 33rd in the document is a mistake to say, not a
/// relationship to drop quietly.
#[test]
fn a_thirty_third_relationship_is_an_error() {
    let names: Vec<String> = (0..=SLOTS + 1).map(|at| format!("v{at}")).collect();
    let listed: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
    let relationships: Vec<String> = names[1..]
        .iter()
        .map(|other| format!(r#"{{ "of": "v0", "toward": "{other}", "trust": 0.5 }}"#))
        .collect();
    let text = format!(
        r#"{{ "entities": {{ "villager": [{}] }}, "relationships": [{}] }}"#,
        listed.join(", "),
        relationships.join(", ")
    );
    let errors = errors_of(&text);
    assert_eq!(errors.len(), 1, "{:#?}", report(&errors));
    assert!(
        has(&errors, "relationships[32]", "33rd"),
        "{:#?}",
        report(&errors)
    );
    assert!(errors[0].message.contains("v0") && errors[0].message.contains("32"));
}
