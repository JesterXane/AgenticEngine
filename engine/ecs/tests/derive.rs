//! `#[derive(Component, Reflect)]` (`docs/design/ecs.md`, "Reflection, schema and serialization";
//! `DECISIONS.md`, "ECS Phase 3 plan" step 2 and "ECS derive, step 2").

use engine_ecs::component::{Component, Instance, Storage, Track};
use engine_ecs::entity::Entity;
use engine_ecs::hook::HookWorld;
use engine_ecs::reflect::{
    AngleUnit, ColorSpace, Field, Hints, Reflect, Schema, Shape, Value, Variant, VariantFields,
};
use engine_ecs::relation::Prefab;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};
use std::collections::HashMap;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Version 1 had the same fields, so its step changes nothing.
fn same_as_v1(
    value: engine_ecs::reflect::Value,
) -> Result<engine_ecs::reflect::Value, engine_ecs::reflect::ReflectError> {
    Ok(value)
}

/// Hit points; the entity despawns at zero.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[component(version = 2, migrate(from = 1, with = same_as_v1))]
struct Health {
    #[schema(range = 0..=1000, unit = "hp", step = 1, slider)]
    current: u16,
    /// The most it can be.
    #[schema(read_only)]
    max: u16,
}

/// A colour and a heading.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse", track = "entity", enableable)]
struct Look {
    #[schema(color = "linear", range = 0.0..=1.0)]
    tint: [f32; 3],
    #[schema(angle = "degrees", range = -180..=180)]
    heading: f32,
    #[schema(multiline, hidden)]
    notes: String,
}

/// Read through `IsA`, never copied.
#[derive(Component, Reflect, Debug, PartialEq)]
#[component(instance = "inherit")]
struct Mesh(u32);

/// A marker.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Hero;

/// A villager's mood.
#[derive(Reflect, Clone, Debug, PartialEq)]
enum Mood {
    /// Nothing wrong.
    Calm,
    Angry(u8, bool),
    Lost {
        #[schema(unit = "steps")]
        since: u32,
    },
}

/// Something only the game can make sense of.
#[derive(Clone, Debug, Default, PartialEq)]
struct Handle(u64);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Bag {
    items: Vec<String>,
    counts: HashMap<String, u32>,
    owner: Option<Entity>,
    mood: Mood,
    #[reflect(skip)]
    handle: Handle,
}

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Pair<T> {
    a: T,
    b: T,
}

#[derive(Default)]
struct Added(Vec<&'static str>);

fn note_added(world: &mut HookWorld<'_>, _: Entity) {
    world.resource_mut::<Added>().unwrap().0.push("Lamp");
}

/// A lamp, which notes being added.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(on_add = note_added)]
struct Lamp {
    on: bool,
}

/// Not reflected.
#[derive(Component, Clone, Debug)]
#[component(opaque)]
struct Secret(#[allow(dead_code, reason = "only its being stored matters")] u8);

#[test]
fn a_derived_struct_has_the_schema_a_hand_written_one_would() {
    let expected = Schema {
        name: "Health",
        path: concat!(module_path!(), "::Health"),
        docs: "Hit points; the entity despawns at zero.",
        version: 2,
        shape: Shape::Struct {
            name: "Health",
            fields: vec![
                Field {
                    name: "current",
                    docs: "",
                    shape: Shape::UInt { bits: 16 },
                    hints: Hints {
                        unit: Some("hp"),
                        range: Some((0.0, 1000.0)),
                        step: Some(1.0),
                        slider: true,
                        ..Hints::NONE
                    },
                },
                Field {
                    name: "max",
                    docs: "The most it can be.",
                    shape: Shape::UInt { bits: 16 },
                    hints: Hints {
                        read_only: true,
                        ..Hints::NONE
                    },
                },
            ],
        },
    };
    assert_eq!(Health::schema(), expected);
}

#[test]
fn every_hint_and_a_negative_or_float_range_read_from_the_attribute() {
    let Shape::Struct { fields, .. } = Look::schema().shape else {
        panic!("a struct");
    };
    assert_eq!(fields[0].hints.color, Some(ColorSpace::Linear));
    assert_eq!(fields[0].hints.range, Some((0.0, 1.0)));
    assert_eq!(fields[1].hints.angle, Some(AngleUnit::Degrees));
    assert_eq!(fields[1].hints.range, Some((-180.0, 180.0)));
    assert!(fields[2].hints.multiline && fields[2].hints.hidden);
    assert_eq!(Look::schema().version, 1, "no version given is 1");
}

#[test]
fn the_component_attribute_sets_storage_tracking_instancing_and_enabling() {
    assert_eq!(Look::STORAGE, Storage::Sparse);
    assert_eq!(Look::TRACK, Track::Entity);
    const { assert!(Look::ENABLEABLE) };
    assert_eq!(Health::STORAGE, Storage::Chunked);
    assert_eq!(Health::TRACK, Track::Chunk);
    const { assert!(!Health::ENABLEABLE) };
    assert_eq!(Mesh::INSTANCE, Instance::Inherit);
    assert_eq!(Health::INSTANCE, Instance::Copy);
}

#[test]
fn derived_values_round_trip_for_structs_tuple_structs_unit_structs_and_enums() {
    let health = Health { current: 3, max: 9 };
    assert_eq!(Health::from_value(&health.to_value()).unwrap(), health);
    assert_eq!(Mesh::from_value(&Mesh(7).to_value()).unwrap(), Mesh(7));
    assert_eq!(
        Mesh(7).to_value(),
        Value::Struct(vec![("0".into(), Value::UInt(7))])
    );
    assert_eq!(Hero::from_value(&Hero.to_value()).unwrap(), Hero);
    for mood in [Mood::Calm, Mood::Angry(4, true), Mood::Lost { since: 12 }] {
        assert_eq!(Mood::from_value(&mood.to_value()).unwrap(), mood);
    }
    let pair = Pair { a: 1u8, b: 2u8 };
    assert_eq!(Pair::<u8>::from_value(&pair.to_value()).unwrap(), pair);
}

#[test]
fn an_enums_schema_lists_its_variants_with_their_docs_and_fields() {
    let Shape::Enum { name, variants } = Mood::schema().shape else {
        panic!("an enum");
    };
    assert_eq!(name, "Mood");
    assert_eq!(
        variants[0],
        Variant {
            name: "Calm",
            docs: "Nothing wrong.",
            fields: VariantFields::Unit
        }
    );
    assert_eq!(
        variants[1].fields,
        VariantFields::Tuple(vec![Shape::UInt { bits: 8 }, Shape::Bool])
    );
    let VariantFields::Struct(fields) = &variants[2].fields else {
        panic!("a struct variant");
    };
    assert_eq!(fields[0].hints.unit, Some("steps"));
}

#[test]
fn a_skipped_field_is_left_out_and_read_back_as_its_default() {
    let bag = Bag {
        items: vec!["rope".into()],
        counts: HashMap::from([("rope".into(), 1)]),
        owner: None,
        mood: Mood::Calm,
        handle: Handle(99),
    };
    let Shape::Struct { fields, .. } = Bag::schema().shape else {
        panic!("a struct");
    };
    assert!(fields.iter().all(|f| f.name != "handle"));
    let Value::Struct(values) = bag.to_value() else {
        panic!("a struct");
    };
    assert!(values.iter().all(|(n, _)| n != "handle"));
    let back = Bag::from_value(&bag.to_value()).unwrap();
    assert_eq!(back.handle, Handle::default());
    assert_eq!(back.items, bag.items);
}

#[test]
fn fields_are_reached_by_name_on_a_derived_struct() {
    let mut health = Health { current: 3, max: 9 };
    assert_eq!(health.field::<u16>("max"), Some(&9));
    *health.field_mut::<u16>("current").unwrap() = 5;
    assert_eq!(health.current, 5);
    let mut mesh = Mesh(1);
    assert_eq!(mesh.field::<u32>("0"), Some(&1));
    *mesh.field_mut::<u32>("0").unwrap() = 2;
    assert_eq!(mesh, Mesh(2));
}

#[test]
fn a_derived_component_is_reflected_in_the_world_unless_opaque() {
    let mut world = World::new();
    let e = world.spawn((
        Health {
            current: 4,
            max: 10,
        },
        Secret(1),
    ));
    assert_eq!(world.schema("Health"), Some(Health::schema()));
    assert_eq!(
        world.value(e, "Health").unwrap(),
        Health {
            current: 4,
            max: 10
        }
        .to_value()
    );
    assert_eq!(world.reflected(), ["Health"]);
    assert_eq!(world.opaque(), ["Secret"]);
}

#[test]
fn the_hook_attribute_installs_the_hook() {
    let mut world = World::new();
    world.insert_resource(Added::default());
    world.spawn((Lamp { on: true },));
    assert_eq!(world.resource::<Added>().unwrap().0, ["Lamp"]);
}

#[test]
fn a_copied_component_is_copied_onto_an_instance_by_clone() {
    let mut world = World::new();
    let prefab = world.spawn((Health { current: 5, max: 5 }, Mesh(3), Prefab));
    let orc = world.instantiate(prefab).unwrap();
    assert_eq!(
        world.get::<Health>(orc),
        Some(&Health { current: 5, max: 5 })
    );
    assert_eq!(world.get::<Mesh>(orc), Some(&Mesh(3)), "read through");
    assert!(
        world.get_mut::<Mesh>(orc).is_none(),
        "inherited, not copied"
    );
}
