//! Migrations (`docs/design/ecs.md`, "Reflection, schema and serialization"; `DECISIONS.md`, "ECS
//! Phase 3 plan" step 5 and "ECS migrations, step 5").

use engine_ecs::binary::{Reader, Writer};
use engine_ecs::error::EcsError;
use engine_ecs::reflect::{Field, Reflect, ReflectError, Schema, Shape, Value, migrate};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Version 1 was `{ hp: u8 }`; version 2 renamed it `current` and made it `u16`; version 3 added `max`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(
    version = 3,
    id = "game::Health",
    migrate(from = 1, with = health_v1),
    migrate(from = 2, with = health_v2)
)]
struct Health {
    current: u16,
    max: u16,
}

fn health_v1(mut value: Value) -> Result<Value, ReflectError> {
    value.rename_field("hp", "current")?;
    Ok(value)
}

fn health_v2(mut value: Value) -> Result<Value, ReflectError> {
    let current = value.field::<u16>("current")?;
    value.add_field("max", Value::UInt(u64::from(current.max(10))))?;
    Ok(value)
}

fn v1(hp: u64) -> Value {
    Value::Struct(vec![("hp".into(), Value::UInt(hp))])
}

#[test]
fn steps_chain_from_an_old_version_to_the_current_one() {
    let current = migrate::<Health>(v1(7), 1).unwrap();
    assert_eq!(
        Health::from_value(&current).unwrap(),
        Health {
            current: 7,
            max: 10
        }
    );
    let from_two =
        migrate::<Health>(Value::Struct(vec![("current".into(), Value::UInt(40))]), 2).unwrap();
    assert_eq!(
        Health::from_value(&from_two).unwrap(),
        Health {
            current: 40,
            max: 40
        }
    );
}

#[test]
fn the_current_version_needs_no_step_and_a_newer_one_is_refused() {
    let value = Health { current: 1, max: 2 }.to_value();
    assert_eq!(migrate::<Health>(value.clone(), 3).unwrap(), value);
    let error = migrate::<Health>(value, 4).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Health was saved at version 4, newer than this build's 3"
    );
}

#[test]
fn a_failing_step_says_which_step_failed() {
    let error = migrate::<Health>(Value::Struct(vec![]), 1).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Health, migrating from version 1: hp: missing"
    );
}

/// At version 2 with no step from 1.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(version = 2)]
struct Mana(u16);

fn mana_v2(value: Value) -> Result<Value, ReflectError> {
    Ok(value)
}

/// A step from a version it never had.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(version = 2, migrate(from = 1, with = mana_v2), migrate(from = 2, with = mana_v2))]
struct Stray(u16);

#[test]
fn registering_without_every_step_is_refused() {
    let mut world = World::new();
    let error = world.register::<Mana>().unwrap_err();
    assert!(
        matches!(error, EcsError::MissingMigration { from: 1, .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("Mana"), "{error}");
    assert!(error.to_string().contains("from version 1"), "{error}");
    let error = world.register::<Stray>().unwrap_err();
    assert!(
        matches!(error, EcsError::StrayMigration { from: 2, .. }),
        "{error:?}"
    );
    assert!(world.register::<Health>().is_ok());
}

#[test]
fn the_world_migrates_a_component_by_name() {
    let mut world = World::new();
    world.register::<Health>().unwrap();
    let value = world.migrate("Health", v1(3), 1).unwrap();
    assert_eq!(
        Health::from_value(&value).unwrap(),
        Health {
            current: 3,
            max: 10
        }
    );
}

#[test]
fn old_binary_data_decodes_and_migrates_to_the_current_type() {
    let old = Schema {
        name: "Health",
        path: "game::Health",
        docs: "",
        version: 1,
        shape: Shape::Struct {
            name: "Health",
            fields: vec![Field::new("hp", Shape::UInt { bits: 8 })],
        },
    };
    let mut writer = Writer::new();
    writer.schema(&old);
    writer.column(&[v1(5), v1(250)], &old.shape);
    let bytes = writer.into_bytes();

    let mut reader = Reader::new(&bytes);
    let record = reader.schema().unwrap();
    assert_eq!(
        record.stable_id,
        Health::schema().stable_id(),
        "same id across versions"
    );
    let healths: Vec<Health> = reader
        .column(&record.shape)
        .unwrap()
        .into_iter()
        .map(|v| Health::from_value(&migrate::<Health>(v, record.version).unwrap()).unwrap())
        .collect();
    assert_eq!(
        healths,
        [
            Health {
                current: 5,
                max: 10
            },
            Health {
                current: 250,
                max: 250
            }
        ]
    );
}

#[test]
fn the_helpers_edit_a_struct_value_and_name_what_went_wrong() {
    let mut value = Value::Struct(vec![
        ("a".into(), Value::UInt(1)),
        ("b".into(), Value::Bool(true)),
    ]);
    value.rename_field("a", "z").unwrap();
    value.add_field("c", Value::Str("x".into())).unwrap();
    assert_eq!(value.remove_field("b").unwrap(), Value::Bool(true));
    value
        .map_field("z", |v| match v {
            Value::UInt(n) => Ok(Value::UInt(n * 10)),
            other => Ok(other),
        })
        .unwrap();
    assert_eq!(
        value,
        Value::Struct(vec![
            ("z".into(), Value::UInt(10)),
            ("c".into(), Value::Str("x".into()))
        ])
    );
    assert_eq!(
        value.rename_field("nope", "y").unwrap_err().to_string(),
        "nope: missing"
    );
    assert_eq!(
        value
            .add_field("z", Value::Bool(false))
            .unwrap_err()
            .to_string(),
        "z: already there"
    );
    assert_eq!(
        value.remove_field("nope").unwrap_err().to_string(),
        "nope: missing"
    );
    assert!(
        Value::Bool(true).rename_field("a", "b").is_err(),
        "not a struct"
    );
}
