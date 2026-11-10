//! Reflection and schema (`docs/design/ecs.md`, "Reflection, schema and serialization"; `DECISIONS.md`,
//! "ECS Phase 3 plan" step 1 and "ECS reflection, step 1"). The step 2 derive writes these impls; here
//! they are by hand.

use engine_ecs::component::{Component, Hooks};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Changed, QueryState};
use engine_ecs::reflect::{
    AngleUnit, ColorSpace, Field, Hints, Reflect, ReflectError, Reflection, Schema, Shape, Value,
    Variant, VariantFields,
};
use engine_ecs::world::World;
use std::collections::{BTreeMap, HashMap};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Hit points; the entity despawns at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Health {
    current: u16,
    max: u16,
}

impl Component for Health {
    const REFLECT: Option<Reflection> = Some(Reflection::of::<Health>());
    const HOOKS: Hooks = Hooks {
        on_replace: Some(|world, _| *world.resource_mut::<Replaced>().unwrap() = Replaced(true)),
        ..Hooks::NONE
    };
}

#[derive(Debug, Default)]
struct Replaced(bool);

impl Reflect for Health {
    fn schema() -> Schema {
        Schema {
            name: "Health",
            path: "reflect::Health",
            docs: "Hit points; the entity despawns at zero.",
            version: 2,
            shape: Shape::Struct {
                name: "Health",
                fields: vec![
                    Field {
                        name: "current",
                        docs: "",
                        shape: u16::schema().shape,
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
                        shape: u16::schema().shape,
                        hints: Hints {
                            read_only: true,
                            ..Hints::NONE
                        },
                    },
                ],
            },
        }
    }

    fn to_value(&self) -> Value {
        Value::Struct(vec![
            ("current".into(), self.current.to_value()),
            ("max".into(), self.max.to_value()),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, ReflectError> {
        Ok(Health {
            current: value.field("current")?,
            max: value.field("max")?,
        })
    }

    /// Version 1 had the same fields, so its step changes nothing.
    fn migrations() -> Vec<engine_ecs::reflect::Migration> {
        vec![engine_ecs::reflect::Migration { from: 1, run: Ok }]
    }

    fn field_any(&self, name: &str) -> Option<&dyn std::any::Any> {
        match name {
            "current" => Some(&self.current),
            "max" => Some(&self.max),
            _ => None,
        }
    }

    fn field_any_mut(&mut self, name: &str) -> Option<&mut dyn std::any::Any> {
        match name {
            "current" => Some(&mut self.current),
            "max" => Some(&mut self.max),
            _ => None,
        }
    }
}

/// A villager's mood.
#[derive(Clone, Debug, PartialEq)]
enum Mood {
    Calm,
    Angry(u8),
    Lost { since: u32 },
}

impl Reflect for Mood {
    fn schema() -> Schema {
        Schema {
            name: "Mood",
            path: "reflect::Mood",
            docs: "A villager's mood.",
            version: 1,
            shape: Shape::Enum {
                name: "Mood",
                variants: vec![
                    Variant {
                        name: "Calm",
                        docs: "",
                        fields: VariantFields::Unit,
                    },
                    Variant {
                        name: "Angry",
                        docs: "",
                        fields: VariantFields::Tuple(vec![u8::schema().shape]),
                    },
                    Variant {
                        name: "Lost",
                        docs: "",
                        fields: VariantFields::Struct(vec![Field::new(
                            "since",
                            u32::schema().shape,
                        )]),
                    },
                ],
            },
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Mood::Calm => Value::Enum {
                variant: "Calm".into(),
                value: None,
            },
            Mood::Angry(level) => Value::Enum {
                variant: "Angry".into(),
                value: Some(Box::new(Value::List(vec![level.to_value()]))),
            },
            Mood::Lost { since } => Value::Enum {
                variant: "Lost".into(),
                value: Some(Box::new(Value::Struct(vec![(
                    "since".into(),
                    since.to_value(),
                )]))),
            },
        }
    }

    fn from_value(value: &Value) -> Result<Self, ReflectError> {
        let (variant, inner) = value.variant()?;
        match variant {
            "Calm" => Ok(Mood::Calm),
            "Angry" => Ok(Mood::Angry(inner.element(0)?)),
            "Lost" => Ok(Mood::Lost {
                since: inner.field("since")?,
            }),
            other => Err(ReflectError::UnknownVariant {
                path: String::new(),
                name: other.to_owned(),
            }),
        }
    }
}

/// Everything else Phase 3 reflects, in one place.
#[derive(Clone, Debug, PartialEq)]
struct Pack {
    items: Vec<String>,
    counts: HashMap<String, u32>,
    best: Option<Entity>,
    at: [f32; 2],
    pair: (i8, bool),
    tags: BTreeMap<u8, String>,
    mood: Mood,
    weight: f64,
}

impl Reflect for Pack {
    fn schema() -> Schema {
        Schema {
            name: "Pack",
            path: "reflect::Pack",
            docs: "",
            version: 1,
            shape: Shape::Struct {
                name: "Pack",
                fields: vec![
                    Field::new("items", Vec::<String>::schema().shape),
                    Field::new("counts", HashMap::<String, u32>::schema().shape),
                    Field::new("best", Option::<Entity>::schema().shape),
                    Field::new("at", <[f32; 2]>::schema().shape),
                    Field::new("pair", <(i8, bool)>::schema().shape),
                    Field::new("tags", BTreeMap::<u8, String>::schema().shape),
                    Field::new("mood", Mood::schema().shape),
                    Field::new("weight", f64::schema().shape),
                ],
            },
        }
    }

    fn to_value(&self) -> Value {
        Value::Struct(vec![
            ("items".into(), self.items.to_value()),
            ("counts".into(), self.counts.to_value()),
            ("best".into(), self.best.to_value()),
            ("at".into(), self.at.to_value()),
            ("pair".into(), self.pair.to_value()),
            ("tags".into(), self.tags.to_value()),
            ("mood".into(), self.mood.to_value()),
            ("weight".into(), self.weight.to_value()),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, ReflectError> {
        Ok(Pack {
            items: value.field("items")?,
            counts: value.field("counts")?,
            best: value.field("best")?,
            at: value.field("at")?,
            pair: value.field("pair")?,
            tags: value.field("tags")?,
            mood: value.field("mood")?,
            weight: value.field("weight")?,
        })
    }
}

/// Not reflected: opaque.
#[derive(Clone, Copy, Debug)]
struct Secret(#[allow(dead_code, reason = "only its being stored matters")] u8);
impl Component for Secret {}

fn round_trip<T: Reflect + PartialEq + std::fmt::Debug>(value: T) {
    let back = T::from_value(&value.to_value()).expect("reads back");
    assert_eq!(back, value);
}

#[test]
fn every_supported_field_type_round_trips_through_a_value() {
    round_trip(true);
    round_trip(-7i8);
    round_trip(i64::MIN);
    round_trip(u64::MAX);
    round_trip(1.5f32);
    round_trip(-0.25f64);
    round_trip(String::from("Bram"));
    round_trip(Some(3u8));
    round_trip(None::<u8>);
    round_trip(vec![1u16, 2, 3]);
    round_trip([1.0f32, 2.0, 3.0]);
    round_trip((1u8, String::from("a"), false));
    round_trip(Mood::Calm);
    round_trip(Mood::Angry(9));
    round_trip(Mood::Lost { since: 400 });
    let mut world = World::new();
    let someone = world.spawn((Health { current: 1, max: 2 },));
    round_trip(Pack {
        items: vec!["rope".into(), "lamp".into()],
        counts: HashMap::from([("rope".into(), 2), ("lamp".into(), 1)]),
        best: Some(someone),
        at: [3.0, -4.5],
        pair: (-1, true),
        tags: BTreeMap::from([(2, "two".into()), (1, "one".into())]),
        mood: Mood::Angry(3),
        weight: 12.5,
    });
}

#[test]
fn maps_are_written_in_key_order_whatever_their_insertion_order() {
    let mut one = HashMap::new();
    let mut two = HashMap::new();
    for key in ["c", "a", "b"] {
        one.insert(key.to_owned(), 1u8);
    }
    for key in ["b", "c", "a"] {
        two.insert(key.to_owned(), 1u8);
    }
    assert_eq!(one.to_value(), two.to_value());
    let Value::Map(entries) = one.to_value() else {
        panic!("a map is a map");
    };
    let keys: Vec<Value> = entries.into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["a", "b", "c"].map(|k| Value::Str(k.into())));
}

#[test]
fn a_mismatch_names_where_it_is_and_what_was_wanted() {
    let bad = Value::Struct(vec![
        ("current".into(), Value::Str("lots".into())),
        ("max".into(), Value::UInt(5)),
    ]);
    let error = Health::from_value(&bad).unwrap_err();
    assert_eq!(
        error.to_string(),
        "current: expected an unsigned integer, found a string"
    );
    let missing = Value::Struct(vec![("current".into(), Value::UInt(1))]);
    assert_eq!(
        Health::from_value(&missing).unwrap_err().to_string(),
        "max: missing"
    );
}

#[test]
fn an_integer_that_doesnt_fit_is_refused_rather_than_wrapped() {
    assert!(u8::from_value(&Value::UInt(300)).is_err());
    assert!(i8::from_value(&Value::Int(-129)).is_err());
    assert!(u16::from_value(&Value::Int(-1)).is_err());
    assert_eq!(
        u16::from_value(&Value::Int(7)).unwrap(),
        7,
        "a non-negative int fits"
    );
    assert_eq!(
        f32::from_value(&Value::UInt(2)).unwrap(),
        2.0,
        "a float takes an integer"
    );
    assert!(
        u8::from_value(&Value::Float(1.0)).is_err(),
        "an integer takes no float"
    );
}

#[test]
fn fields_are_reached_by_name_with_their_type() {
    let mut health = Health { current: 3, max: 9 };
    assert_eq!(health.field::<u16>("current"), Some(&3));
    assert_eq!(
        health.field::<u32>("current"),
        None,
        "the wrong type finds nothing"
    );
    assert_eq!(health.field::<u16>("nothing"), None);
    *health.field_mut::<u16>("current").unwrap() = 8;
    assert_eq!(health.current, 8);
}

#[test]
fn the_schema_carries_docs_units_ranges_and_hints() {
    let schema = Health::schema();
    assert_eq!(schema.version, 2);
    assert_eq!(schema.docs, "Hit points; the entity despawns at zero.");
    let Shape::Struct { fields, .. } = &schema.shape else {
        panic!("Health is a struct");
    };
    let current = &fields[0];
    assert_eq!(current.shape, Shape::UInt { bits: 16 });
    assert_eq!(current.hints.unit, Some("hp"));
    assert_eq!(current.hints.range, Some((0.0, 1000.0)));
    assert!(current.hints.slider);
    assert!(fields[1].hints.read_only);
    let hints = Hints {
        color: Some(ColorSpace::Linear),
        angle: Some(AngleUnit::Degrees),
        hidden: true,
        multiline: true,
        ..Hints::NONE
    };
    assert!(hints.hidden && hints.multiline);
    assert_eq!(
        HashMap::<String, u32>::schema().shape,
        Shape::Map(Box::new(Shape::String), Box::new(Shape::UInt { bits: 32 }))
    );
    assert_eq!(
        <[f32; 2]>::schema().shape,
        Shape::Array(Box::new(Shape::Float { bits: 32 }), 2)
    );
}

#[test]
fn a_reflected_components_schema_and_value_are_found_by_name() {
    let mut world = World::new();
    let e = world.spawn((
        Health {
            current: 4,
            max: 10,
        },
        Secret(1),
    ));
    let schema = world.schema("Health").expect("reflected");
    assert_eq!(schema.version, 2);
    assert_eq!(
        world.value(e, "Health").unwrap(),
        Health {
            current: 4,
            max: 10
        }
        .to_value()
    );
    assert!(matches!(
        world.value(e, "Secret"),
        Err(ReflectError::Opaque { .. })
    ));
    assert!(world.schema("Secret").is_none(), "opaque");
    assert!(matches!(
        world.value(e, "Nothing"),
        Err(ReflectError::UnknownComponent { .. })
    ));
    assert_eq!(world.reflected(), ["Health"]);
    assert_eq!(world.opaque(), ["Secret"]);
}

#[test]
fn setting_a_value_replaces_the_component_as_an_insert_does() {
    let mut world = World::new();
    world.insert_resource(Replaced::default());
    let e = world.spawn((Health {
        current: 4,
        max: 10,
    },));
    let mut changed = QueryState::<Entity, Changed<Health>>::new(&mut world);
    changed.for_each(&mut world, |_| {});
    world
        .set_value(
            e,
            "Health",
            &Health {
                current: 9,
                max: 10,
            }
            .to_value(),
        )
        .unwrap();
    assert_eq!(
        world.get::<Health>(e),
        Some(&Health {
            current: 9,
            max: 10
        })
    );
    assert!(
        world.resource::<Replaced>().unwrap().0,
        "the replace hook ran"
    );
    let mut seen = 0;
    changed.for_each(&mut world, |_| seen += 1);
    assert_eq!(seen, 1, "it counts as a change");

    let error = world
        .set_value(
            e,
            "Health",
            &Value::Struct(vec![("current".into(), Value::UInt(1))]),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "Health.max: missing");
    assert_eq!(
        world.get::<Health>(e).unwrap().current,
        9,
        "a bad value changes nothing"
    );
}

#[test]
fn a_value_can_be_set_on_an_entity_that_lacks_the_component() {
    let mut world = World::new();
    let e = world.spawn((Secret(0),));
    world.spawn((Health { current: 1, max: 1 },));
    world
        .set_value(e, "Health", &Health { current: 2, max: 3 }.to_value())
        .unwrap();
    assert_eq!(world.get::<Health>(e), Some(&Health { current: 2, max: 3 }));
}
