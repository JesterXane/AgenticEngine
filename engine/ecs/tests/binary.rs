//! The self-describing columnar binary format (`docs/design/ecs.md`, "Reflection, schema and
//! serialization"; `DECISIONS.md`, "ECS formats, step 4").

use engine_ecs::binary::{DecodeError, Reader, StoredShape, Writer};
use engine_ecs::entity::Entity;
use engine_ecs::reflect::{Reflect, Schema, Shape, Value};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use std::collections::{BTreeMap, HashMap};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Version 1 had the same fields, so its step changes nothing.
fn same_as_v1(
    value: engine_ecs::reflect::Value,
) -> Result<engine_ecs::reflect::Value, engine_ecs::reflect::ReflectError> {
    Ok(value)
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(version = 2, migrate(from = 1, with = same_as_v1))]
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
struct Bag {
    name: String,
    items: Vec<String>,
    counts: HashMap<String, u32>,
    by_slot: BTreeMap<u8, String>,
    owner: Option<Entity>,
    moods: Vec<Mood>,
    at: [f32; 2],
    pair: (i64, bool),
    weight: f64,
    big: u64,
    small: i8,
}

fn round_trip<T: Reflect + PartialEq + std::fmt::Debug>(value: T) {
    let shape = T::schema().shape;
    let mut writer = Writer::new();
    writer.value(&value.to_value(), &shape);
    let bytes = writer.into_bytes();
    let mut reader = Reader::new(&bytes);
    let decoded = reader.value(&StoredShape::from(&shape)).unwrap();
    assert!(reader.is_done(), "every byte read");
    assert_eq!(T::from_value(&decoded).unwrap(), value);
}

#[test]
fn values_are_little_endian_in_declared_order() {
    let mut writer = Writer::new();
    writer.value(
        &Health {
            current: 0x0102,
            max: 9,
        }
        .to_value(),
        &Health::schema().shape,
    );
    assert_eq!(writer.into_bytes(), [0x02, 0x01, 9, 0]);
}

#[test]
fn every_shape_round_trips() {
    let mut world = World::new();
    let owner = world.spawn((Health { current: 1, max: 1 },));
    round_trip(Bag {
        name: "pack é \u{1F600}".into(),
        items: vec!["rope".into(), String::new()],
        counts: HashMap::from([("rope".into(), 2), ("lamp".into(), 0)]),
        by_slot: BTreeMap::from([(3, "boots".into()), (1, "hat".into())]),
        owner: Some(owner),
        moods: vec![
            Mood::Calm,
            Mood::Angry(3),
            Mood::Torn(1, true),
            Mood::Lost { since: 400 },
        ],
        at: [0.1, -2.5],
        pair: (i64::MIN, false),
        weight: -1e300,
        big: u64::MAX,
        small: i8::MIN,
    });
    round_trip(None::<u8>);
    round_trip(Some(f64::INFINITY));
}

#[test]
fn a_shape_reads_back_as_its_stored_form() {
    for shape in [
        Bag::schema().shape,
        Mood::schema().shape,
        Health::schema().shape,
    ] {
        let mut writer = Writer::new();
        writer.shape(&shape);
        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.shape().unwrap(), StoredShape::from(&shape));
        assert!(reader.is_done());
    }
}

#[test]
fn a_schema_record_carries_the_stable_id_version_path_and_shape() {
    let schema = Health::schema();
    let mut writer = Writer::new();
    writer.schema(&schema);
    let bytes = writer.into_bytes();
    let record = Reader::new(&bytes).schema().unwrap();
    assert_eq!(record.stable_id, schema.stable_id());
    assert_eq!(record.version, 2);
    assert_eq!(record.path, schema.path);
    assert_eq!(record.shape, StoredShape::from(&schema.shape));
}

#[test]
fn a_column_holds_a_chunks_values_one_after_another() {
    let values: Vec<Value> = (0..5u16)
        .map(|i| {
            Health {
                current: i,
                max: 10,
            }
            .to_value()
        })
        .collect();
    let shape = Health::schema().shape;
    let mut writer = Writer::new();
    writer.column(&values, &shape);
    let bytes = writer.into_bytes();
    assert_eq!(
        bytes.len(),
        4 + 5 * 4,
        "a count, then five values of four bytes"
    );
    let read = Reader::new(&bytes)
        .column(&StoredShape::from(&shape))
        .unwrap();
    assert_eq!(read, values);
}

/// Health as an older build wrote it: one field, version 1.
fn old_health_bytes() -> Vec<u8> {
    let old = Schema {
        name: "Health",
        path: "binary::Health",
        docs: "",
        version: 1,
        shape: Shape::Struct {
            name: "Health",
            fields: vec![engine_ecs::reflect::Field::new(
                "hp",
                Shape::UInt { bits: 8 },
            )],
        },
    };
    let mut writer = Writer::new();
    writer.schema(&old);
    writer.column(
        &[Value::Struct(vec![("hp".into(), Value::UInt(7))])],
        &old.shape,
    );
    writer.into_bytes()
}

#[test]
fn old_data_decodes_by_its_stored_schema_without_the_old_type() {
    let bytes = old_health_bytes();
    let mut reader = Reader::new(&bytes);
    let record = reader.schema().unwrap();
    assert_eq!(record.version, 1);
    assert_ne!(record.shape, StoredShape::from(&Health::schema().shape));
    let column = reader.column(&record.shape).unwrap();
    assert_eq!(
        column,
        [Value::Struct(vec![("hp".into(), Value::UInt(7))])],
        "a migration can take it from here"
    );
}

#[test]
fn damaged_bytes_are_an_error_never_a_panic() {
    let bytes = old_health_bytes();
    for cut in 0..bytes.len() {
        let mut reader = Reader::new(&bytes[..cut]);
        let result = reader.schema().and_then(|r| reader.column(&r.shape));
        assert!(result.is_err(), "cut at {cut} of {}", bytes.len());
    }
    // A count far beyond what's left is refused before anything is allocated for it.
    let shape = StoredShape::from(&Vec::<u8>::schema().shape);
    let huge = [0xff, 0xff, 0xff, 0x7f];
    let error = Reader::new(&huge).value(&shape).unwrap_err();
    assert!(matches!(error, DecodeError { .. }), "{error:?}");
    assert!(error.to_string().contains("byte 0"), "{error}");
    // An unknown shape tag, and a string that isn't UTF-8.
    assert!(Reader::new(&[200]).shape().is_err());
    let string = StoredShape::from(&String::schema().shape);
    assert!(
        Reader::new(&[2, 0, 0, 0, 0xff, 0xfe])
            .value(&string)
            .is_err()
    );
    // An enum's variant beyond its list.
    let mood = StoredShape::from(&Mood::schema().shape);
    assert!(Reader::new(&[9, 0, 0, 0]).value(&mood).is_err());
}

#[test]
fn random_bytes_never_panic_the_reader() {
    let mut rng = engine_core::rng::Pcg32::new(0xb17e5, 3);
    let shapes = [
        StoredShape::from(&Bag::schema().shape),
        StoredShape::from(&Mood::schema().shape),
    ];
    for round in 0..3000 {
        let len = rng.below(64) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
        let _ = Reader::new(&bytes).shape();
        let _ = Reader::new(&bytes).schema();
        let _ = Reader::new(&bytes).column(&shapes[round % 2]);
        let _ = Reader::new(&bytes).value(&shapes[round % 2]);
    }
}
