//! Living Minds Phase 0 step 7: the known entities part. The start document's list of named
//! entities, every knowable entity's fixed number, and one bit per number in each NPC.

use engine_ecs::component::{Component, Storage};
use engine_ecs::world::World;
use engine_minds::data::{DataError, WorldSchema};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GEOGRAPHY: &str = r#"{
    "regions": [ { "name": "mill" }, { "name": "market" }, { "name": "forest_road" }, { "name": "ford" } ],
    "links": [],
    "place_feelings": { "rate_per_second": 0 }
}"#;

const WORLD: &str = r#"{ "kinds": [ { "name": "npc", "max": 5 }, { "name": "item", "max": 3 } ] }"#;

const START: &str = r#"{ "entities": { "npc": ["ada", "bob"], "item": ["old_sword"] } }"#;

fn geography() -> Geography {
    Geography::parse(GEOGRAPHY).unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(WORLD).unwrap()
}

fn start() -> StartState {
    StartState::parse(START, &world_schema(), &geography()).unwrap()
}

fn numbers() -> EntityNumbers {
    EntityNumbers::new(&geography(), &world_schema(), &start())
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

// --- the start document's entity list ---

#[test]
fn the_start_document_lists_named_entities_by_kind() {
    let start = start();
    assert_eq!(start.entities("npc"), ["ada", "bob"]);
    assert_eq!(start.entities("item"), ["old_sword"]);
    assert!(start.entities("dragon").is_empty());
}

#[test]
fn a_kind_may_have_no_named_entities() {
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada"] } }"#,
        &world_schema(),
        &geography(),
    )
    .unwrap();
    assert!(start.entities("item").is_empty());
    let empty = StartState::parse(r#"{ "entities": {} }"#, &world_schema(), &geography()).unwrap();
    assert!(empty.entities("npc").is_empty());
}

#[test]
fn every_problem_in_a_start_document_is_reported_at_once() {
    let errors = StartState::parse(
        r#"{
            "entities": {
                "npc": ["ada", "", "ada", 7, "mill", "f", "g", "h"],
                "dragon": ["smaug"],
                "item": ["old_sword"],
                "item": ["ring"]
            },
            "weather": []
        }"#,
        &world_schema(),
        &geography(),
    )
    .unwrap_err();
    assert!(has(&errors, "entities.npc[1]", "empty"), "{errors:?}");
    assert!(has(&errors, "entities.npc[2]", "already"), "{errors:?}");
    assert!(has(&errors, "entities.npc[3]", "string"), "{errors:?}");
    assert!(has(&errors, "entities.npc[4]", "region"), "{errors:?}");
    assert!(has(&errors, "entities.npc", "at most 5"), "{errors:?}");
    assert!(
        has(&errors, "entities.dragon", "isn't a kind"),
        "{errors:?}"
    );
    assert!(has(&errors, "entities.item", "twice"), "{errors:?}");
    // `relationships` was the unknown key here until the start document gained it (Nov 12).
    assert!(has(&errors, "weather", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 8, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "start"));
}

/// Dialogue and data refer to an entity by its name alone, so no two share one, across kinds.
#[test]
fn a_name_is_used_once_across_every_kind() {
    let errors = StartState::parse(
        r#"{ "entities": { "npc": ["ada"], "item": ["ada"] } }"#,
        &world_schema(),
        &geography(),
    )
    .unwrap_err();
    assert!(
        has(
            &errors,
            "entities.item[0]",
            "already used by entities.npc[0]"
        ),
        "{errors:?}"
    );
}

#[test]
fn a_start_document_needs_its_entities_section() {
    let errors = StartState::parse("{}", &world_schema(), &geography()).unwrap_err();
    assert!(has(&errors, "entities", "missing"), "{errors:?}");
    let errors =
        StartState::parse(r#"{ "entities": [] }"#, &world_schema(), &geography()).unwrap_err();
    assert!(has(&errors, "entities", "object"), "{errors:?}");
}

// --- numbers ---

/// Regions come first, numbered by region id. Then each kind has a block as long as its `max`.
#[test]
fn regions_come_first_and_then_each_kinds_block() {
    let numbers = numbers();
    assert_eq!(numbers.of_region(RegionId(0)), Some(EntityNumber(0)));
    assert_eq!(numbers.of_region(RegionId(3)), Some(EntityNumber(3)));
    assert_eq!(numbers.of_region(RegionId(4)), None, "no such region");
    // npc's block starts after the 4 regions, and item's after npc's 5.
    assert_eq!(numbers.named("ada"), Some(EntityNumber(4)));
    assert_eq!(numbers.named("bob"), Some(EntityNumber(5)));
    assert_eq!(numbers.named("old_sword"), Some(EntityNumber(9)));
    assert_eq!(numbers.named("nobody"), None);
    assert_eq!(numbers.count(), 12);
    assert_eq!(numbers.bytes(), 2);
}

/// The spec's own figure: 1,000 NPCs and 256 regions are 1,256 bits, 157 bytes.
#[test]
fn the_specs_example_is_157_bytes() {
    let regions = (0..256)
        .map(|i| format!(r#"{{ "name": "r{i}" }}"#))
        .collect::<Vec<_>>()
        .join(", ");
    let geography = Geography::parse(&format!(
        r#"{{ "regions": [{regions}], "links": [], "place_feelings": {{ "rate_per_second": 0 }} }}"#
    ))
    .unwrap();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 1000 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &world, &geography).unwrap();
    let numbers = EntityNumbers::new(&geography, &world, &start);
    assert_eq!(numbers.count(), 1256);
    assert_eq!(numbers.bytes(), 157);
}

#[test]
fn a_region_is_named_like_any_other_entity() {
    let numbers = numbers();
    assert_eq!(numbers.named("mill"), Some(EntityNumber(0)));
    assert_eq!(numbers.named("ford"), numbers.of_region(RegionId(3)));
}

#[test]
fn a_number_gives_back_its_name_and_kind() {
    let numbers = numbers();
    assert_eq!(numbers.name(EntityNumber(1)), Some("market"));
    assert_eq!(numbers.kind_of(EntityNumber(1)), Some("region"));
    assert_eq!(numbers.name(EntityNumber(5)), Some("bob"));
    assert_eq!(numbers.kind_of(EntityNumber(5)), Some("npc"));
    assert_eq!(numbers.kind_of(EntityNumber(9)), Some("item"));
    // A spare number in npc's block: it has a kind and no name yet.
    assert_eq!(numbers.name(EntityNumber(8)), None);
    assert_eq!(numbers.kind_of(EntityNumber(8)), Some("npc"));
    // Past the end.
    assert_eq!(numbers.name(EntityNumber(12)), None);
    assert_eq!(numbers.kind_of(EntityNumber(12)), None);
}

/// A kind's block is as long as its `max`, so naming one more NPC later moves no item's number:
/// a save and a trained dialogue model keep meaning the same entities.
#[test]
fn naming_another_entity_moves_no_other_number() {
    let more = StartState::parse(
        r#"{ "entities": { "npc": ["ada", "bob", "cyd"], "item": ["old_sword"] } }"#,
        &world_schema(),
        &geography(),
    )
    .unwrap();
    let after = EntityNumbers::new(&geography(), &world_schema(), &more);
    let before = numbers();
    for name in ["mill", "ada", "bob", "old_sword"] {
        assert_eq!(after.named(name), before.named(name), "{name}");
    }
    assert_eq!(after.named("cyd"), Some(EntityNumber(6)));
    assert_eq!(after.count(), before.count());
}

// --- one NPC's known entities ---

#[test]
fn an_npc_starts_knowing_nothing() {
    let numbers = numbers();
    let known = KnownEntities::new(&numbers);
    assert_eq!(known.count(), 0);
    assert_eq!(known.share(), 0.0);
    assert_eq!(known.size_in_bytes(), 2);
    for number in 0..12 {
        assert!(!known.knows(EntityNumber(number)));
    }
}

#[test]
fn learning_sets_a_bit_once() {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    let ada = numbers.named("ada").unwrap();
    assert!(known.learn(ada), "newly learned");
    assert!(!known.learn(ada), "already known");
    assert!(known.knows(ada));
    assert!(!known.knows(numbers.named("bob").unwrap()));
    assert_eq!(known.count(), 1);
}

#[test]
fn the_first_and_last_numbers_have_bits() {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    assert!(known.learn(EntityNumber(0)));
    assert!(known.learn(EntityNumber(11)));
    assert!(known.knows(EntityNumber(0)) && known.knows(EntityNumber(11)));
    assert_eq!(known.count(), 2);
}

/// The harness reports this over time, to decide whether minds need to forget.
#[test]
fn the_share_known_is_the_bits_set_over_all_the_bits() {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    for number in [0, 4, 9] {
        known.learn(EntityNumber(number));
    }
    assert_eq!(known.share(), 3.0 / 12.0);
}

#[test]
fn what_is_known_is_listed_in_number_order() {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    for number in [9, 0, 5, 8] {
        known.learn(EntityNumber(number));
    }
    let listed: Vec<u32> = known.iter().map(|number| number.0).collect();
    assert_eq!(listed, [0, 5, 8, 9]);
}

/// A number from another game's data, or a stale one, is simply not known and can't be learned.
#[test]
fn a_number_past_the_end_is_never_known() {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    assert!(!known.knows(EntityNumber(12)));
    assert!(!known.knows(EntityNumber(u32::MAX)));
    assert!(!known.learn(EntityNumber(12)));
    assert!(
        !known.learn(EntityNumber(15)),
        "a bit in the last byte's padding"
    );
    assert_eq!(known.count(), 0);
}

#[test]
fn the_specs_example_gives_each_npc_157_bytes() {
    let regions = (0..256)
        .map(|i| format!(r#"{{ "name": "r{i}" }}"#))
        .collect::<Vec<_>>()
        .join(", ");
    let geography = Geography::parse(&format!(
        r#"{{ "regions": [{regions}], "links": [], "place_feelings": {{ "rate_per_second": 0 }} }}"#
    ))
    .unwrap();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 1000 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &world, &geography).unwrap();
    let known = KnownEntities::new(&EntityNumbers::new(&geography, &world, &start));
    assert_eq!(known.size_in_bytes(), 157);
}

// --- in a world ---

#[test]
fn the_components_are_cold_and_small() {
    assert!(matches!(KnownEntities::STORAGE, Storage::Sparse));
    assert_eq!(size_of::<WorldNumber>(), 4);
}

/// An ECS entity carries its number, and an NPC carries what it knows.
#[test]
fn an_npc_carries_its_number_and_what_it_knows() {
    let numbers = numbers();
    let mut world = World::new();
    let ada_number = numbers.named("ada").unwrap();
    let bob_number = numbers.named("bob").unwrap();
    let ada = world.spawn((WorldNumber(ada_number), KnownEntities::new(&numbers)));
    let bob = world.spawn((WorldNumber(bob_number), KnownEntities::new(&numbers)));

    let bobs_number = world.get::<WorldNumber>(bob).unwrap().0;
    world
        .get_mut::<KnownEntities>(ada)
        .unwrap()
        .learn(bobs_number);

    assert!(world.get::<KnownEntities>(ada).unwrap().knows(bob_number));
    assert!(!world.get::<KnownEntities>(bob).unwrap().knows(ada_number));
    world.insert_resource(numbers);
    assert_eq!(
        world.resource::<EntityNumbers>().unwrap().name(bobs_number),
        Some("bob")
    );
}
