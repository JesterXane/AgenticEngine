//! Tier 2, layout migration on load (`DECISIONS.md`, "ECS Phase 5 plan" step 2): a type whose fields
//! changed without a version bump loads by name, a gained field from the type's declared `Default`,
//! a dropped field ignored; a gained field with no default, or a retyped field, is refused, naming it.
//! Each pair of types shares a fixed id at the same version, as one type before and after an edit.

use engine_ecs::reflect::ReflectError;
use engine_ecs::save::LoadError;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Pos")]
struct PosBefore {
    x: f32,
    z: f32,
}

/// After the edit: `z` dropped, `y` added, its value from `Default`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Pos")]
#[reflect(default)]
struct PosAfter {
    x: f32,
    y: f32,
}

impl Default for PosAfter {
    fn default() -> PosAfter {
        PosAfter { x: 0.0, y: 7.0 }
    }
}

/// After an edit that gained a field with no default to give it.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Pos")]
struct PosNoDefault {
    x: f32,
    w: f32,
}

/// After an edit that changed a field's type.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Pos")]
struct PosRetyped {
    x: String,
    z: f32,
}

fn saved() -> Vec<u8> {
    let mut world = World::new();
    world.register::<PosBefore>().unwrap();
    world.spawn((PosBefore { x: 3.0, z: 9.0 },));
    world.save().unwrap()
}

#[test]
fn a_gained_field_takes_the_default_and_a_dropped_one_goes() {
    let mut world = World::new();
    world.register::<PosAfter>().unwrap();
    world.load(&saved()).unwrap();
    let e = world.parse_entity("0v0").unwrap();
    assert_eq!(world.get::<PosAfter>(e), Some(&PosAfter { x: 3.0, y: 7.0 }));
}

#[test]
fn a_gained_field_with_no_default_is_refused_naming_it() {
    let mut world = World::new();
    world.register::<PosNoDefault>().unwrap();
    match world.load(&saved()) {
        Err(LoadError::Value(ReflectError::Missing { path })) => {
            assert_eq!(path, "PosNoDefault.w");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_retyped_field_is_refused_naming_it() {
    let mut world = World::new();
    world.register::<PosRetyped>().unwrap();
    match world.load(&saved()) {
        Err(LoadError::Value(error)) => {
            let text = error.to_string();
            assert!(text.contains('x'), "{text}");
        }
        other => panic!("{other:?}"),
    }
}
