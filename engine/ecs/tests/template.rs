//! Traits and templates as JSON data (`DECISIONS.md`, "ECS Phase 3 plan" step 10 and "ECS templates,
//! step 10"): loading, compiling with inheritance and per-field overrides, reading back, and every
//! refusal leaving the world as it was.

use engine_ecs::component::SharedComponent;
use engine_ecs::reflect::{ReflectError, SharedReflection};
use engine_ecs::template::TemplateError;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Velocity {
    x: f32,
    y: f32,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Radius(f32);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Voice(u8);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Health {
    max: u16,
    current: u16,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burn(u8);

#[derive(Reflect, Clone, Debug, PartialEq, Eq, Hash)]
#[component(id = "game::Team")]
struct Team(String);
impl SharedComponent for Team {
    const REFLECT: Option<SharedReflection> = Some(SharedReflection::of::<Team>());
}

const TRAITS: &str = r#"[
  {"trait": "Avoidance", "components": {"Velocity": {"x": 0, "y": 0}, "Radius": 0.5}, "systems": ["avoid"]},
  {"trait": "Talks", "components": {"Voice": 1}, "systems": ["chat"]},
  {"trait": "Alive", "components": {"Health": {"max": 10, "current": 10}, "Burn": 0}}
]"#;

const TEMPLATES: &str = r#"[
  {"template": "Person", "traits": ["Talks", "Alive"], "overrides": {"Health.max": 50}},
  {"template": "Villager", "parent": "Person", "traits": ["Avoidance"],
   "overrides": {"Radius": 0.4, "Voice": 2, "Health.max": 80}}
]"#;

fn types() -> World {
    let mut world = World::new();
    world.register::<Velocity>().unwrap();
    world.register::<Radius>().unwrap();
    world.register::<Voice>().unwrap();
    world.register::<Health>().unwrap();
    world.register::<Burn>().unwrap();
    world.register_shared::<Team>();
    world
}

fn loaded() -> World {
    let mut world = types();
    world.load_traits_json(TRAITS).unwrap();
    world.load_templates_json(TEMPLATES).unwrap();
    world
}

#[test]
fn a_template_compiles_its_parents_traits_then_its_own_with_overrides_by_field() {
    let world = loaded();
    assert_eq!(
        world.template_json("Villager").unwrap(),
        r#"{"template":"Villager","traits":["Talks","Alive","Avoidance"],"components":{"Voice":2,"Health":{"max":80,"current":10},"Burn":0,"Velocity":{"x":0,"y":0},"Radius":0.4}}"#
    );
    assert_eq!(
        world.template_json("Person").unwrap(),
        r#"{"template":"Person","traits":["Talks","Alive"],"components":{"Voice":1,"Health":{"max":50,"current":10},"Burn":0}}"#
    );
    assert!(world.template_json("Nobody").is_none());
    assert_eq!(world.template_names(), ["Person", "Villager"]);
    assert_eq!(world.trait_names(), ["Alive", "Avoidance", "Talks"]);
}

#[test]
fn traits_and_templates_read_back_as_the_json_they_load_from() {
    let world = loaded();
    let traits = world.traits_json();
    let templates = world.templates_json();
    assert_eq!(
        traits,
        r#"[{"trait":"Alive","components":{"Health":{"max":10,"current":10},"Burn":0},"systems":[]},{"trait":"Avoidance","components":{"Velocity":{"x":0,"y":0},"Radius":0.5},"systems":["avoid"]},{"trait":"Talks","components":{"Voice":1},"systems":["chat"]}]"#
    );
    assert_eq!(
        templates,
        r#"[{"template":"Person","traits":["Talks","Alive"],"overrides":{"Health.max":50}},{"template":"Villager","parent":"Person","traits":["Avoidance"],"overrides":{"Radius":0.4,"Voice":2,"Health.max":80}}]"#
    );
    let mut again = types();
    again.load_traits_json(&traits).unwrap();
    again.load_templates_json(&templates).unwrap();
    assert_eq!(again.traits_json(), traits);
    assert_eq!(again.templates_json(), templates);
}

#[test]
fn loading_a_name_again_replaces_it_and_its_templates_recompile() {
    let mut world = loaded();
    world
        .load_traits_json(r#"[{"trait": "Talks", "components": {"Voice": 7}}]"#)
        .unwrap();
    assert!(
        world
            .template_json("Person")
            .unwrap()
            .contains(r#""Voice":7"#)
    );
    // The child still overrides it.
    assert!(
        world
            .template_json("Villager")
            .unwrap()
            .contains(r#""Voice":2"#)
    );
    // Person loses its override, so Villager's parent gives the trait's default; Villager still
    // overrides it.
    world
        .load_templates_json(r#"[{"template": "Person", "traits": ["Talks", "Alive"]}]"#)
        .unwrap();
    assert!(
        world
            .template_json("Person")
            .unwrap()
            .contains(r#""Health":{"max":10,"current":10}"#)
    );
    assert!(
        world
            .template_json("Villager")
            .unwrap()
            .contains(r#""Health":{"max":80,"current":10}"#)
    );
}

/// Every refusal names what's wrong and changes nothing.
fn refused(load: impl FnOnce(&mut World) -> Result<(), TemplateError>) -> TemplateError {
    let mut world = loaded();
    let (traits, templates) = (world.traits_json(), world.templates_json());
    let error = load(&mut world).unwrap_err();
    assert_eq!(
        (world.traits_json(), world.templates_json()),
        (traits, templates)
    );
    error
}

#[test]
fn a_default_must_be_whole_and_name_a_plain_reflected_component() {
    let error = refused(|w| {
        w.load_traits_json(r#"[{"trait": "Avoidance", "components": {"Velocity": {"x": 1}}}]"#)
    });
    assert_eq!(
        error,
        TemplateError::Value {
            entry: "Avoidance".into(),
            error: ReflectError::Missing {
                path: "Velocity.y".into()
            }
        }
    );
    let error =
        refused(|w| w.load_traits_json(r#"[{"trait": "Odd", "components": {"Wings": 2}}]"#));
    assert_eq!(
        error,
        TemplateError::Value {
            entry: "Odd".into(),
            error: ReflectError::UnknownComponent {
                name: "Wings".into()
            }
        }
    );
    let error = refused(|w| {
        w.load_traits_json(r#"[{"trait": "Team", "components": {"Shared<Team>": "red"}}]"#)
    });
    assert_eq!(
        error,
        TemplateError::Kind {
            entry: "Team".into(),
            component: "Shared<Team>".into()
        }
    );
}

#[test]
fn a_document_must_be_a_list_of_entries_with_known_keys() {
    let error = refused(|w| w.load_traits_json(r#"{"trait": "Talks"}"#));
    assert!(matches!(error, TemplateError::Shape { .. }), "{error:?}");
    let error = refused(|w| w.load_traits_json(r#"[{"trait": "Talks", "colour": 1}]"#));
    assert_eq!(
        error,
        TemplateError::Shape {
            entry: Some("Talks".into()),
            message: "unknown key `colour`".into()
        }
    );
    let error = refused(|w| w.load_templates_json(r#"[{"template": "A"}, {"template": "A"}]"#));
    assert_eq!(error, TemplateError::Repeated { name: "A".into() });
    let error = refused(|w| w.load_traits_json("[{"));
    assert!(matches!(error, TemplateError::Json(_)), "{error:?}");
}

#[test]
fn compiling_refuses_conflicts_strays_unknown_names_and_cycles() {
    // Talks giving a radius too clashes with Avoidance in Villager, which gets both.
    let error = refused(|w| {
        w.load_traits_json(r#"[{"trait": "Talks", "components": {"Voice": 1, "Radius": 1}}]"#)
    });
    assert_eq!(
        error,
        TemplateError::Conflict {
            template: "Villager".into(),
            component: "Radius".into(),
            traits: ("Talks".into(), "Avoidance".into())
        }
    );
    let error = refused(|w| {
        w.load_templates_json(
            r#"[{"template": "Mute", "traits": ["Talks"], "overrides": {"Health.max": 3}}]"#,
        )
    });
    assert_eq!(
        error,
        TemplateError::NotGiven {
            template: "Mute".into(),
            path: "Health.max".into()
        }
    );
    let error = refused(|w| {
        w.load_templates_json(r#"[{"template": "Elf", "parent": "Fae", "traits": []}]"#)
    });
    assert_eq!(
        error,
        TemplateError::UnknownParent {
            template: "Elf".into(),
            parent: "Fae".into()
        }
    );
    let error = refused(|w| w.load_templates_json(r#"[{"template": "Elf", "traits": ["Flies"]}]"#));
    assert_eq!(
        error,
        TemplateError::UnknownTrait {
            template: "Elf".into(),
            name: "Flies".into()
        }
    );
    let error = refused(|w| {
        w.load_templates_json(r#"[{"template": "Person", "parent": "Villager", "traits": []}]"#)
    });
    assert_eq!(
        error,
        TemplateError::Cycle {
            templates: vec!["Person".into(), "Villager".into()]
        }
    );
    // Changing a trait so a template no longer compiles is refused too.
    let error = refused(|w| w.load_traits_json(r#"[{"trait": "Alive", "components": {}}]"#));
    assert_eq!(
        error,
        TemplateError::NotGiven {
            template: "Person".into(),
            path: "Health.max".into()
        }
    );
    // An override's value must fit its field.
    let error = refused(|w| {
        w.load_templates_json(
            r#"[{"template": "Big", "traits": ["Alive"], "overrides": {"Health.max": -1}}]"#,
        )
    });
    assert!(
        matches!(&error, TemplateError::Value { entry, .. } if entry == "Big"),
        "{error:?}"
    );
    let error = refused(|w| {
        w.load_templates_json(
            r#"[{"template": "Big", "traits": ["Alive"], "overrides": {"Health.mass": 1}}]"#,
        )
    });
    assert_eq!(
        error,
        TemplateError::Value {
            entry: "Big".into(),
            error: ReflectError::UnknownField {
                path: "Health".into(),
                name: "mass".into()
            }
        }
    );
}
