//! JSON for reflected values and entities (`docs/design/ecs.md`, "Reflection, schema and
//! serialization"; `DECISIONS.md`, "ECS Phase 3 plan" step 4 and "ECS formats, step 4").

use engine_ecs::entity::Entity;
use engine_ecs::json::{self, JsonError};
use engine_ecs::reflect::{Reflect, StableId};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use std::collections::{BTreeMap, HashMap};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Health {
    current: u16,
    max: u16,
}

#[derive(Reflect, Clone, Debug, PartialEq)]
enum Mood {
    Calm,
    Angry(u8),
    Torn(u8, bool),
    Lost { since: u32 },
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Mesh(u32);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pair(i8, bool);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Hero;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Bag {
    name: String,
    items: Vec<String>,
    counts: HashMap<String, u32>,
    by_slot: BTreeMap<u8, String>,
    owner: Option<Entity>,
    mood: Mood,
    at: [f32; 2],
    weight: f64,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Wide {
    big: u64,
    low: i64,
    f: f32,
    d: f64,
}

#[derive(Component, Clone, Debug)]
#[component(opaque)]
struct Secret;

fn write<T: Reflect>(value: &T) -> String {
    json::write(value)
}

fn round_trip<T: Reflect + PartialEq + std::fmt::Debug>(value: T) {
    let text = write(&value);
    assert_eq!(json::read::<T>(&text).unwrap(), value, "{text}");
}

#[test]
fn a_struct_is_an_object_with_its_fields_in_declared_order() {
    assert_eq!(
        write(&Health { current: 3, max: 9 }),
        r#"{"current":3,"max":9}"#
    );
}

#[test]
fn enums_options_maps_and_tuple_structs_take_serdes_usual_forms() {
    assert_eq!(write(&Mood::Calm), r#""Calm""#);
    assert_eq!(write(&Mood::Angry(3)), r#"{"Angry":3}"#);
    assert_eq!(write(&Mood::Torn(3, true)), r#"{"Torn":[3,true]}"#);
    assert_eq!(write(&Mood::Lost { since: 12 }), r#"{"Lost":{"since":12}}"#);
    assert_eq!(write(&Some(5u8)), "5");
    assert_eq!(write(&None::<u8>), "null");
    assert_eq!(
        write(&HashMap::from([("b".to_owned(), 2u8), ("a".to_owned(), 1)])),
        r#"{"a":1,"b":2}"#
    );
    assert_eq!(
        write(&BTreeMap::from([
            (2u8, "two".to_owned()),
            (1, "one".to_owned())
        ])),
        r#"[[1,"one"],[2,"two"]]"#
    );
    assert_eq!(write(&Mesh(7)), "7", "a newtype is its inner value");
    assert_eq!(write(&Pair(-1, true)), "[-1,true]");
    assert_eq!(write(&Hero), "null");
    assert_eq!(write(&(1u8, "x".to_owned())), r#"[1,"x"]"#);
}

#[test]
fn every_shape_round_trips_through_json() {
    let mut world = World::new();
    let owner = world.spawn((Hero,));
    round_trip(Bag {
        name: "pack \"one\"\n\tline two \u{1F600} é".into(),
        items: vec!["rope".into(), String::new()],
        counts: HashMap::from([("rope".into(), 2), ("lamp".into(), 0)]),
        by_slot: BTreeMap::from([(3, "boots".into())]),
        owner: Some(owner),
        mood: Mood::Torn(1, false),
        at: [0.1, -2.5],
        weight: 1e300,
    });
    round_trip(Mood::Lost { since: 0 });
    round_trip(Mesh(u32::MAX));
    round_trip(Pair(i8::MIN, false));
    round_trip(Hero);
}

#[test]
fn an_entity_is_written_as_its_handle() {
    let mut world = World::new();
    world.spawn((Hero,));
    let e = world.spawn((Hero,));
    assert_eq!(write(&e), r#""1v0""#);
    assert_eq!(json::read::<Entity>(r#""1v0""#).unwrap(), e);
}

#[test]
fn floats_are_written_shortest_and_the_odd_ones_as_strings() {
    let wide = Wide {
        big: 1 << 53,
        low: -(1 << 53),
        f: 0.1,
        d: 0.1,
    };
    assert_eq!(
        write(&wide),
        r#"{"big":9007199254740992,"low":-9007199254740992,"f":0.1,"d":0.1}"#,
        "an f32 is written as the f32 it is"
    );
    let beyond = Wide {
        big: (1 << 53) + 1,
        low: -(1 << 53) - 1,
        f: f32::NAN,
        d: f64::NEG_INFINITY,
    };
    let text = write(&beyond);
    assert_eq!(
        text,
        r#"{"big":"9007199254740993","low":"-9007199254740993","f":"NaN","d":"-inf"}"#
    );
    let back = json::read::<Wide>(&text).unwrap();
    assert_eq!(back.big, (1 << 53) + 1);
    assert_eq!(back.low, -(1 << 53) - 1);
    assert!(back.f.is_nan());
    assert_eq!(back.d, f64::NEG_INFINITY);
    assert_eq!(
        json::read::<Wide>(r#"{"big":"5","low":5,"f":"inf","d":2}"#).unwrap(),
        Wide {
            big: 5,
            low: 5,
            f: f32::INFINITY,
            d: 2.0
        },
        "both forms are read"
    );
}

#[test]
fn very_large_and_very_small_floats_use_an_exponent() {
    assert_eq!(write(&1e300f64), "1e300");
    assert_eq!(write(&-2.5e-9f64), "-2.5e-9");
    assert_eq!(write(&1e16f64), "1e16");
    assert_eq!(write(&123456.5f64), "123456.5");
    assert_eq!(write(&0.001f64), "0.001");
    assert_eq!(write(&3.4e38f32), "3.4e38", "an f32 too");
    assert_eq!(json::read::<f64>("1e300").unwrap(), 1e300);
}

#[test]
fn reading_accepts_any_field_order_and_whitespace() {
    let text = "{ \"max\" : 9 ,\n \"current\": 3 }";
    assert_eq!(
        json::read::<Health>(text).unwrap(),
        Health { current: 3, max: 9 }
    );
}

#[test]
fn bad_json_says_where_and_what() {
    let error = json::read::<Health>("{\"current\": 3,\n \"max\": }").unwrap_err();
    let JsonError::Syntax { line, column, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!((*line, *column), (2, 9));
    assert!(json::read::<Health>(r#"{"current": 3, "max": 9} extra"#).is_err());
    let wrong = json::read::<Health>(r#"{"current": "three", "max": 9}"#).unwrap_err();
    assert_eq!(
        wrong.to_string(),
        "current: expected an unsigned integer, found a string"
    );
    let unknown = json::read::<Health>(r#"{"current": 1, "max": 2, "mana": 3}"#).unwrap_err();
    assert!(unknown.to_string().contains("mana"), "{unknown}");
    let missing = json::read::<Health>(r#"{"current": 1}"#).unwrap_err();
    assert_eq!(missing.to_string(), "max: missing");
    let variant = json::read::<Mood>(r#"{"Glad": 1}"#).unwrap_err();
    assert!(variant.to_string().contains("Glad"), "{variant}");
    assert!(json::read::<u8>("300").is_err(), "too big for a u8");
}

#[test]
fn an_entitys_json_has_its_handle_stable_id_components_and_opaque_names() {
    let mut world = World::new();
    let e = world.spawn((Health { current: 3, max: 9 }, Mesh(2), Secret));
    assert_eq!(
        world.entity_json(e).unwrap(),
        r#"{"entity":"0v0","components":{"Health":{"current":3,"max":9},"Mesh":2},"opaque":["Secret"]}"#
    );
    world.insert(e, StableId(0xab));
    let text = world.entity_json(e).unwrap();
    assert!(
        text.starts_with(
            r#"{"entity":"0v0","stable_id":"000000000000000000000000000000ab","components":"#
        ),
        "{text}"
    );
    assert!(
        !text.contains("StableId"),
        "the stable id isn't listed twice"
    );
    world.despawn(e);
    assert_eq!(world.entity_json(e), None);
}

#[test]
fn an_entitys_json_sets_its_components_back() {
    let mut world = World::new();
    let e = world.spawn((Health { current: 3, max: 9 }, Mesh(2)));
    world
        .set_entity_json(
            e,
            r#"{"components": {"Health": {"current": 5, "max": 9}, "Mesh": 4}}"#,
        )
        .unwrap();
    assert_eq!(world.get::<Health>(e), Some(&Health { current: 5, max: 9 }));
    assert_eq!(world.get::<Mesh>(e), Some(&Mesh(4)));
    let error = world
        .set_entity_json(
            e,
            r#"{"components": {"Health": {"current": "x", "max": 9}, "Mesh": 6}}"#,
        )
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Health.current: expected an unsigned integer, found a string"
    );
    assert_eq!(
        world.get::<Mesh>(e),
        Some(&Mesh(4)),
        "a bad entity changes nothing"
    );
}

#[test]
fn parsed_json_reads_by_key_and_writes_back_as_text() {
    let parsed = json::parse(r#"{"op": "world.query", "page": 100, "big": "18446744073709551615", "on": true, "fields": ["Pos.x", "Purse"], "note": "a \"quote\""}"#).unwrap();
    assert_eq!(
        parsed.get("op").and_then(json::Json::as_str),
        Some("world.query")
    );
    assert_eq!(parsed.get("page").and_then(json::Json::as_u64), Some(100));
    assert_eq!(
        parsed.get("big").and_then(json::Json::as_u64),
        Some(u64::MAX)
    );
    assert_eq!(parsed.get("on").and_then(json::Json::as_bool), Some(true));
    let fields: Vec<&str> = parsed
        .get("fields")
        .and_then(json::Json::as_array)
        .unwrap()
        .iter()
        .filter_map(json::Json::as_str)
        .collect();
    assert_eq!(fields, ["Pos.x", "Purse"]);
    assert!(parsed.get("missing").is_none());
    assert_eq!(parsed.kind(), "an object");
    assert_eq!(
        parsed.to_text(),
        r#"{"op":"world.query","page":100,"big":"18446744073709551615","on":true,"fields":["Pos.x","Purse"],"note":"a \"quote\""}"#
    );
    assert_eq!(json::quote("a\nb"), r#""a\nb""#);
}
