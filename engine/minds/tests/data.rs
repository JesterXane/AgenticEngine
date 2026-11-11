//! Living Minds Phase 0 step 3: the data contract's first documents, read from JSON, with every
//! problem in a document reported at once.

use engine_minds::data::{
    DataError, FeelingsSchema, MAX_DRIVES, MAX_MOODS, MAX_TRAITS, Personalities, WorldSchema,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WORLD: &str = r#"{
    "kinds": [
        { "name": "npc", "max": 1000 },
        { "name": "item", "max": 200 }
    ]
}"#;

const FEELINGS: &str = r#"{
    "drives": [
        { "name": "fed", "half_life_seconds": 21600 },
        { "name": "rested", "rate_per_second": 0.00002 },
        { "name": "safe", "rate_per_second": 0 }
    ],
    "moods": [
        { "name": "irritated", "half_life_seconds": 600 },
        { "name": "cheerful", "half_life_seconds": 3600 }
    ],
    "traits": ["patient", "fussy"]
}"#;

const PERSONALITIES: &str = r#"{
    "classes": [
        {
            "name": "villager",
            "traits": { "patient": [0.2, 0.9], "fussy": [0.0, 0.5] },
            "drives": { "fed": [0.1, 0.4], "rested": [0.5, 1], "safe": [1, 1] }
        },
        {
            "name": "elder",
            "traits": { "patient": [0.8, 0.8], "fussy": [0.1, 0.3] },
            "drives": { "fed": [1, 1], "rested": [1, 1], "safe": [1, 1] }
        }
    ]
}"#;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
}

/// Each error as `path: message`, for comparing a whole report.
fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

// --- world schema ---

#[test]
fn a_world_schema_lists_kinds_with_the_most_each_can_hold() {
    let world = WorldSchema::parse(WORLD).unwrap();
    assert_eq!(world.kinds().len(), 2);
    assert_eq!(world.kinds()[0].name, "npc");
    assert_eq!(world.kinds()[0].max, 1000);
    assert_eq!(world.kind("item").unwrap().max, 200);
    assert!(world.kind("dragon").is_none());
}

/// Each kind has room for its `max`. Regions aren't a kind here: they come from the geography
/// document, and `EntityNumbers` puts the two together (`tests/known.rs`).
#[test]
fn the_entity_count_is_every_kinds_most_added_up() {
    let world = WorldSchema::parse(WORLD).unwrap();
    assert_eq!(world.entity_count(), 1200);
}

#[test]
fn every_problem_in_a_world_schema_is_reported_at_once() {
    let errors = WorldSchema::parse(
        r#"{
            "kinds": [
                { "name": "npc", "max": 0 },
                { "name": "", "max": 4 },
                { "name": "npc", "max": 2.5 },
                { "name": "item", "most": 10 }
            ],
            "regions": 256
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "kinds[0].max", "at least 1"), "{errors:?}");
    assert!(has(&errors, "kinds[1].name", "empty"), "{errors:?}");
    assert!(has(&errors, "kinds[2].name", "already"), "{errors:?}");
    assert!(has(&errors, "kinds[2].max", "whole number"), "{errors:?}");
    assert!(has(&errors, "kinds[3].most", "unknown"), "{errors:?}");
    assert!(has(&errors, "kinds[3].max", "missing"), "{errors:?}");
    assert!(has(&errors, "regions", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 7, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "world"));
}

#[test]
fn a_world_schema_needs_at_least_one_kind() {
    let errors = WorldSchema::parse(r#"{ "kinds": [] }"#).unwrap_err();
    assert!(has(&errors, "kinds", "at least one"), "{errors:?}");
    let errors = WorldSchema::parse("{}").unwrap_err();
    assert!(has(&errors, "kinds", "missing"), "{errors:?}");
}

#[test]
fn text_that_is_not_json_says_where() {
    let errors = WorldSchema::parse("{ \"kinds\": [ }").unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].document, "world");
    assert!(
        errors[0].message.contains("line 1"),
        "{}",
        errors[0].message
    );
}

#[test]
fn a_document_that_is_not_an_object_is_refused() {
    let errors = WorldSchema::parse("[1, 2]").unwrap_err();
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].message.contains("object"),
        "{}",
        errors[0].message
    );
}

#[test]
fn an_error_reads_as_document_path_and_message() {
    let errors = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 0 } ] }"#).unwrap_err();
    let text = errors[0].to_string();
    assert!(text.starts_with("world: kinds[0].max: "), "{text}");
}

// --- feelings: drives, moods and traits, named by the game ---

#[test]
fn the_game_names_its_drives_moods_and_traits() {
    let feelings = feelings();
    let names = |list: &[engine_minds::data::Fading]| -> Vec<String> {
        list.iter().map(|entry| entry.name.clone()).collect()
    };
    assert_eq!(names(feelings.drives()), ["fed", "rested", "safe"]);
    assert_eq!(names(feelings.moods()), ["irritated", "cheerful"]);
    assert_eq!(feelings.traits(), ["patient", "fussy"]);
    assert_eq!(feelings.drive("rested"), Some(1));
    assert_eq!(feelings.mood("cheerful"), Some(1));
    assert_eq!(feelings.trait_index("fussy"), Some(1));
    assert_eq!(feelings.drive("cheerful"), None);
}

#[test]
fn the_mind_block_has_room_for_eight_eight_and_sixteen() {
    assert_eq!((MAX_DRIVES, MAX_MOODS, MAX_TRAITS), (8, 8, 16));
}

/// A half-life becomes the formula's rate: lambda = ln 2 / half-life.
#[test]
fn a_rate_can_be_a_half_life_or_the_formulas_own_rate() {
    let feelings = feelings();
    let fed = feelings.drives()[0].rate_per_second;
    assert!(
        (fed - std::f64::consts::LN_2 / 21600.0).abs() < 1e-18,
        "{fed}"
    );
    assert_eq!(feelings.drives()[1].rate_per_second, 0.00002);
    assert_eq!(
        feelings.drives()[2].rate_per_second,
        0.0,
        "a rate of 0 never fades"
    );
}

#[test]
fn giving_a_rate_both_ways_or_neither_is_an_error() {
    let errors = FeelingsSchema::parse(
        r#"{
            "drives": [
                { "name": "fed", "half_life_seconds": 60, "rate_per_second": 0.1 },
                { "name": "rested" }
            ],
            "moods": [],
            "traits": []
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "drives[0]", "both"), "{errors:?}");
    assert!(
        has(&errors, "drives[1]", "half_life_seconds or rate_per_second"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 2, "{:#?}", report(&errors));
}

#[test]
fn a_rate_has_to_be_a_usable_number() {
    let errors = FeelingsSchema::parse(
        r#"{
            "drives": [
                { "name": "a", "half_life_seconds": 0 },
                { "name": "b", "half_life_seconds": -5 },
                { "name": "c", "rate_per_second": -0.1 },
                { "name": "d", "rate_per_second": "fast" }
            ],
            "moods": [],
            "traits": []
        }"#,
    )
    .unwrap_err();
    assert!(
        has(&errors, "drives[0].half_life_seconds", "above 0"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "drives[1].half_life_seconds", "above 0"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "drives[2].rate_per_second", "0 or more"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "drives[3].rate_per_second", "number"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 4, "{:#?}", report(&errors));
}

#[test]
fn too_many_of_a_kind_is_an_error() {
    let entries = |count: usize, prefix: &str| -> String {
        (0..count)
            .map(|i| format!(r#"{{ "name": "{prefix}{i}", "rate_per_second": 0 }}"#))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let traits = (0..17)
        .map(|i| format!(r#""t{i}""#))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        r#"{{ "drives": [{}], "moods": [{}], "traits": [{traits}] }}"#,
        entries(9, "d"),
        entries(9, "m")
    );
    let errors = FeelingsSchema::parse(&text).unwrap_err();
    assert!(has(&errors, "drives", "at most 8"), "{errors:?}");
    assert!(has(&errors, "moods", "at most 8"), "{errors:?}");
    assert!(has(&errors, "traits", "at most 16"), "{errors:?}");
    assert_eq!(errors.len(), 3, "{:#?}", report(&errors));
}

/// Later documents name a drive, mood or trait by its name alone, so no two may share one.
#[test]
fn a_name_is_used_once_across_drives_moods_and_traits() {
    let errors = FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "calm", "rate_per_second": 0 } ],
            "moods": [ { "name": "calm", "rate_per_second": 0 } ],
            "traits": ["calm", "calm", ""]
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "moods[0].name", "already"), "{errors:?}");
    assert!(has(&errors, "traits[0]", "already"), "{errors:?}");
    assert!(has(&errors, "traits[1]", "already"), "{errors:?}");
    assert!(has(&errors, "traits[2]", "empty"), "{errors:?}");
    assert_eq!(errors.len(), 4, "{:#?}", report(&errors));
}

#[test]
fn a_game_may_leave_a_list_empty_but_not_out() {
    let feelings = FeelingsSchema::parse(r#"{ "drives": [], "moods": [], "traits": [] }"#).unwrap();
    assert!(feelings.drives().is_empty());
    let errors = FeelingsSchema::parse(r#"{ "drives": [] }"#).unwrap_err();
    assert!(has(&errors, "moods", "missing"), "{errors:?}");
    assert!(has(&errors, "traits", "missing"), "{errors:?}");
}

// --- personalities: a uniform range per trait and per starting drive, per class ---

/// Every drive at one starting level, for classes whose drives a test doesn't care about.
const FULL: &str = r#""drives": { "fed": [1, 1], "rested": [1, 1], "safe": [1, 1] }"#;

#[test]
fn a_class_gives_every_trait_and_every_drive_a_range() {
    let personalities = Personalities::parse(PERSONALITIES, &feelings()).unwrap();
    assert_eq!(personalities.classes().len(), 2);
    let villager = personalities.class("villager").unwrap();
    assert_eq!(villager.name, "villager");
    // In the feelings document's order, whatever order the class wrote them in.
    assert_eq!(villager.traits, [(0.2, 0.9), (0.0, 0.5)]);
    assert_eq!(villager.drives, [(0.1, 0.4), (0.5, 1.0), (1.0, 1.0)]);
    assert!(personalities.class("dragon").is_none());
}

/// Nobody is authored: a named NPC that has to be reliably one way gets a class with narrow
/// ranges, down to a single value.
#[test]
fn a_range_may_be_a_single_value() {
    let personalities = Personalities::parse(PERSONALITIES, &feelings()).unwrap();
    assert_eq!(personalities.class("elder").unwrap().traits[0], (0.8, 0.8));
}

#[test]
fn ranges_follow_the_feelings_documents_order() {
    let swapped = r#"{ "classes": [ {
        "name": "villager",
        "drives": { "safe": [1, 1], "rested": [0.5, 1], "fed": [0.1, 0.4] },
        "traits": { "fussy": [0.0, 0.5], "patient": [0.2, 0.9] }
    } ] }"#;
    let personalities = Personalities::parse(swapped, &feelings()).unwrap();
    let villager = personalities.class("villager").unwrap();
    assert_eq!(villager.traits, [(0.2, 0.9), (0.0, 0.5)]);
    assert_eq!(villager.drives, [(0.1, 0.4), (0.5, 1.0), (1.0, 1.0)]);
}

#[test]
fn every_problem_in_the_personalities_is_reported_at_once() {
    let text = format!(
        r#"{{
            "classes": [
                {{ "name": "villager", "traits": {{ "patient": [0.9, 0.2] }}, {FULL} }},
                {{ "name": "villager", "traits": {{ "patient": [0.0, 1.5], "fussy": [0.1], "bold": [0, 1] }}, {FULL} }},
                {{ "name": "elder", "traits": {{ "patient": [0.1, 0.2], "fussy": "very" }}, {FULL} }}
            ]
        }}"#
    );
    let errors = Personalities::parse(&text, &feelings()).unwrap_err();
    assert!(
        has(&errors, "classes[0].traits.patient", "above its highest"),
        "{errors:?}"
    );
    assert!(has(&errors, "classes[0].traits", "fussy"), "{errors:?}");
    assert!(has(&errors, "classes[1].name", "already"), "{errors:?}");
    assert!(
        has(&errors, "classes[1].traits.patient", "0 to 1"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "classes[1].traits.fussy", "two numbers"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "classes[1].traits.bold", "isn't a trait"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "classes[2].traits.fussy", "two numbers"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 7, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "personalities"));
}

#[test]
fn a_class_that_leaves_a_trait_out_names_the_class_and_the_trait() {
    let text = format!(
        r#"{{ "classes": [ {{ "name": "villager", "traits": {{ "patient": [0.2, 0.9] }}, {FULL} }} ] }}"#
    );
    let errors = Personalities::parse(&text, &feelings()).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].path, "classes[0].traits");
    assert!(
        errors[0].message.contains("villager"),
        "{}",
        errors[0].message
    );
    assert!(errors[0].message.contains("fussy"), "{}", errors[0].message);
}

/// Starting drives follow the traits' rules: every class lists every drive, as a range in 0 to 1.
#[test]
fn every_problem_in_a_classs_starting_drives_is_reported() {
    let errors = Personalities::parse(
        r#"{ "classes": [ {
            "name": "villager",
            "traits": { "patient": [0.2, 0.9], "fussy": [0.0, 0.5] },
            "drives": { "fed": [0.4, 0.1], "safe": [0, 2], "irritated": [0, 1] }
        } ] }"#,
        &feelings(),
    )
    .unwrap_err();
    assert!(
        has(&errors, "classes[0].drives.fed", "above its highest"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "classes[0].drives.safe", "0 to 1"),
        "{errors:?}"
    );
    // A mood's name isn't a drive's.
    assert!(
        has(&errors, "classes[0].drives.irritated", "isn't a drive"),
        "{errors:?}"
    );
    assert!(has(&errors, "classes[0].drives", "rested"), "{errors:?}");
    assert_eq!(errors.len(), 4, "{:#?}", report(&errors));
}

#[test]
fn a_class_has_to_have_both_sections() {
    let errors = Personalities::parse(
        r#"{ "classes": [ { "name": "villager", "traits": { "patient": [0.2, 0.9], "fussy": [0, 1] } } ] }"#,
        &feelings(),
    )
    .unwrap_err();
    assert!(has(&errors, "classes[0].drives", "missing"), "{errors:?}");
    assert_eq!(errors.len(), 1, "{:#?}", report(&errors));
}

#[test]
fn personalities_need_at_least_one_class() {
    let errors = Personalities::parse(r#"{ "classes": [] }"#, &feelings()).unwrap_err();
    assert!(has(&errors, "classes", "at least one"), "{errors:?}");
}

#[test]
fn a_game_with_no_traits_or_drives_has_classes_with_no_ranges() {
    let nothing = FeelingsSchema::parse(r#"{ "drives": [], "moods": [], "traits": [] }"#).unwrap();
    let personalities = Personalities::parse(
        r#"{ "classes": [ { "name": "villager", "traits": {}, "drives": {} } ] }"#,
        &nothing,
    )
    .unwrap();
    assert!(personalities.class("villager").unwrap().traits.is_empty());
    assert!(personalities.class("villager").unwrap().drives.is_empty());
}

#[test]
fn a_key_written_twice_is_an_error() {
    let errors = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 1, "max": 2 } ] }"#)
        .unwrap_err();
    assert!(has(&errors, "kinds[0].max", "twice"), "{errors:?}");
}

/// An entity's number is 32 bits, shared with up to 256 regions.
#[test]
fn kinds_can_not_hold_more_than_entity_numbers_can_count() {
    let errors = WorldSchema::parse(
        r#"{ "kinds": [ { "name": "a", "max": 4294967295 }, { "name": "b", "max": 1 } ] }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "kinds", "numbers run out"), "{errors:?}");
    assert_eq!(errors.len(), 1, "{:#?}", report(&errors));
}
