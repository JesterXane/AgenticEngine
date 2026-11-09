//! JSON Schema export, draft 2020-12 (`docs/design/ecs.md`, "Reflection, schema and serialization";
//! `DECISIONS.md`, "ECS formats, step 4").

use engine_ecs::entity::Entity;
use engine_ecs::json;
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

/// Hit points.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(version = 2, migrate(from = 1, with = same_as_v1))]
struct Health {
    #[schema(range = 0..=1000, unit = "hp", step = 1, slider)]
    current: u16,
    /// The most it can be.
    #[schema(read_only)]
    max: u16,
}

/// A mood.
#[derive(Reflect, Clone, Debug, PartialEq)]
enum Mood {
    /// Nothing wrong.
    Calm,
    Angry(u8),
    Torn(u8, bool),
    Lost {
        since: u32,
    },
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Look {
    #[schema(color = "linear", range = 0.0..=1.0)]
    tint: [f32; 3],
    #[schema(angle = "degrees", hidden)]
    heading: f64,
    #[schema(multiline)]
    notes: String,
    big: u64,
    owner: Option<Entity>,
    pair: (i8, bool),
    tags: BTreeMap<u8, String>,
    names: HashMap<String, u32>,
    list: Vec<Mood>,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Mesh(u32);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Hero;

#[test]
fn a_structs_schema_has_its_fields_bounds_docs_and_hints() {
    assert_eq!(
        json::schema_of::<Health>(),
        concat!(
            r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","#,
            r#""title":"Health","description":"Hit points.","x-path":"json_schema::Health","x-version":2,"#,
            r#""type":"object","properties":{"#,
            r#""current":{"type":"integer","minimum":0,"maximum":1000,"x-unit":"hp","x-step":1,"x-slider":true},"#,
            r#""max":{"description":"The most it can be.","type":"integer","minimum":0,"maximum":65535,"readOnly":true,"x-readOnly":true}"#,
            r#"},"required":["current","max"],"additionalProperties":false}"#
        )
    );
}

#[test]
fn an_enums_schema_is_one_of_its_variants_forms() {
    let schema = json::schema_of::<Mood>();
    for fragment in [
        r#""oneOf":["#,
        r#"{"description":"Nothing wrong.","const":"Calm"}"#,
        r#"{"type":"object","properties":{"Angry":{"type":"integer","minimum":0,"maximum":255}},"required":["Angry"],"additionalProperties":false}"#,
        r#"{"type":"object","properties":{"Torn":{"type":"array","prefixItems":[{"type":"integer","minimum":0,"maximum":255},{"type":"boolean"}],"items":false,"minItems":2,"maxItems":2}},"required":["Torn"],"additionalProperties":false}"#,
        r#"{"type":"object","properties":{"Lost":{"type":"object","properties":{"since":{"type":"integer","minimum":0,"maximum":4294967295}},"required":["since"],"additionalProperties":false}},"required":["Lost"],"additionalProperties":false}"#,
    ] {
        assert!(schema.contains(fragment), "{fragment}\nin\n{schema}");
    }
}

#[test]
fn every_other_shape_has_its_form() {
    let schema = json::schema_of::<Look>();
    for fragment in [
        // A fixed array, with the hint's bounds on its numbers, since `minimum` only constrains numbers.
        r#""tint":{"type":"array","items":{"anyOf":[{"type":"number"},{"enum":["NaN","inf","-inf"]}],"minimum":0,"maximum":1},"minItems":3,"maxItems":3,"x-color":"linear"}"#,
        r#""heading":{"anyOf":[{"type":"number"},{"enum":["NaN","inf","-inf"]}],"x-angle":"degrees","x-hidden":true}"#,
        r#""notes":{"type":"string","x-multiline":true}"#,
        // Beyond 2^53 it may come as a string.
        r#""big":{"anyOf":[{"type":"integer"},{"type":"string","pattern":"^-?[0-9]+$"}],"minimum":0,"maximum":18446744073709551615}"#,
        r#""owner":{"anyOf":[{"type":"string","pattern":"^[0-9]+v[0-9]+$","x-entity":true},{"type":"null"}]}"#,
        r#""pair":{"type":"array","prefixItems":[{"type":"integer","minimum":-128,"maximum":127},{"type":"boolean"}],"items":false,"minItems":2,"maxItems":2}"#,
        r#""tags":{"type":"array","items":{"type":"array","prefixItems":[{"type":"integer","minimum":0,"maximum":255},{"type":"string"}],"items":false,"minItems":2,"maxItems":2}}"#,
        r#""names":{"type":"object","additionalProperties":{"type":"integer","minimum":0,"maximum":4294967295}}"#,
        r#""list":{"type":"array","items":{"oneOf":["#,
    ] {
        assert!(schema.contains(fragment), "{fragment}\nin\n{schema}");
    }
}

#[test]
fn tuple_and_unit_structs_follow_their_json_forms() {
    assert!(
        json::schema_of::<Mesh>()
            .ends_with(r#""type":"integer","minimum":0,"maximum":4294967295}"#),
        "{}",
        json::schema_of::<Mesh>()
    );
    assert!(
        json::schema_of::<Hero>().ends_with(r#""type":"null"}"#),
        "{}",
        json::schema_of::<Hero>()
    );
}

#[test]
fn the_world_gives_a_reflected_components_schema_by_name() {
    let mut world = World::new();
    world.spawn((Health { current: 1, max: 1 },));
    assert_eq!(
        world.json_schema("Health"),
        Some(json::schema_of::<Health>())
    );
    assert_eq!(world.json_schema("Nothing"), None);
}
