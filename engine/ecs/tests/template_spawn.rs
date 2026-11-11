//! Bulk spawns from a template (`DECISIONS.md`, "ECS templates, step 10": the compiled defaults written
//! straight into chunks, with a per-entity edit setting typed values as each row is written).

use engine_ecs::entity::Entity;
use engine_ecs::hook::HookWorld;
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
struct Voice(u8);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burn(u8);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

#[derive(Default)]
struct Added(u32);

fn count(world: &mut HookWorld<'_>, _: Entity) {
    world.resource_mut::<Added>().unwrap().0 += 1;
}

/// Counts every time it's added, so the spawn's hooks can be seen to fire.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(on_add = count)]
struct Counted;

fn world() -> World {
    let mut world = World::new();
    world.register::<Velocity>().unwrap();
    world.register::<Voice>().unwrap();
    world.register::<Burn>().unwrap();
    world.register::<Name>().unwrap();
    world.register::<Counted>().unwrap();
    world.insert_resource(Added::default());
    world
        .load_traits_json(
            r#"[{"trait": "Moves", "components": {"Velocity": {"x": 1, "y": 0}}},
                {"trait": "Talks", "components": {"Voice": 1, "Name": "nobody", "Counted": null}},
                {"trait": "Hot", "components": {"Burn": 3}}]"#,
        )
        .unwrap();
    world
        .load_templates_json(
            r#"[{"template": "Villager", "traits": ["Moves", "Talks", "Hot"], "overrides": {"Voice": 2}}]"#,
        )
        .unwrap();
    world
}

#[test]
fn a_bulk_spawn_gives_every_entity_the_compiled_values_in_one_archetype() {
    // 1,000 under Miri, where 10,000 run past its time limit; still several chunks.
    let count: usize = if cfg!(miri) { 1_000 } else { 10_000 };
    let mut world = world();
    let made = world.spawn_template("Villager", count).unwrap();
    assert_eq!(made.len(), count);
    let rows = u32::try_from(count).unwrap();
    assert_eq!(world.len(), rows);
    let last = world.location(made[count - 1]).unwrap();
    assert!(last.chunk() > 0, "the spawn spans several chunks");
    let archetype = world.location(made[0]).unwrap().archetype();
    for e in &made {
        assert_eq!(world.location(*e).unwrap().archetype(), archetype);
        assert_eq!(
            world.get::<Velocity>(*e),
            Some(&Velocity { x: 1.0, y: 0.0 })
        );
        assert_eq!(world.get::<Voice>(*e), Some(&Voice(2)));
        assert_eq!(world.get::<Name>(*e), Some(&Name("nobody".into())));
        assert_eq!(world.get::<Burn>(*e), Some(&Burn(3)));
        assert!(world.get::<Counted>(*e).is_some());
    }
    // Rows fill chunks in order.
    for pair in made.windows(2) {
        let (a, b) = (
            world.location(pair[0]).unwrap(),
            world.location(pair[1]).unwrap(),
        );
        assert!((a.chunk(), a.row()) < (b.chunk(), b.row()));
    }
    assert_eq!(world.resource::<Added>().unwrap().0, rows);
}

#[test]
fn a_per_entity_edit_sets_typed_values_as_each_row_is_written() {
    let mut world = world();
    let made = world
        .spawn_template_with("Villager", 5, |i, row| {
            row.set(Velocity {
                x: i as f32,
                y: 0.5,
            });
            if i == 3 {
                row.set(Name(format!("Bram {i}")));
                row.set(Burn(9));
            }
        })
        .unwrap();
    for (i, e) in made.iter().enumerate() {
        assert_eq!(
            world.get::<Velocity>(*e),
            Some(&Velocity {
                x: i as f32,
                y: 0.5
            })
        );
        assert_eq!(world.get::<Voice>(*e), Some(&Voice(2)));
    }
    assert_eq!(world.get::<Name>(made[3]), Some(&Name("Bram 3".into())));
    assert_eq!(world.get::<Name>(made[2]), Some(&Name("nobody".into())));
    assert_eq!(world.get::<Burn>(made[3]), Some(&Burn(9)));
    assert_eq!(world.get::<Burn>(made[4]), Some(&Burn(3)));
}

#[test]
fn an_unknown_template_spawns_nothing() {
    let mut world = world();
    assert_eq!(
        world.spawn_template("Dragon", 3),
        Err(TemplateError::UnknownTemplate {
            name: "Dragon".into()
        })
    );
    assert!(world.is_empty());
}

#[test]
fn a_reloaded_template_spawns_its_new_values_and_leaves_earlier_spawns_alone() {
    let mut world = world();
    let before = world.spawn_template("Villager", 2).unwrap();
    world
        .load_templates_json(
            r#"[{"template": "Villager", "traits": ["Moves", "Talks"], "overrides": {"Voice": 4}}]"#,
        )
        .unwrap();
    let after = world.spawn_template("Villager", 2).unwrap();
    assert_eq!(world.get::<Voice>(before[0]), Some(&Voice(2)));
    assert_eq!(world.get::<Burn>(before[0]), Some(&Burn(3)));
    assert_eq!(world.get::<Voice>(after[0]), Some(&Voice(4)));
    assert_eq!(world.get::<Burn>(after[0]), None);
    // The reload drops only Burn, which is sparse and so outside the archetype's signature
    // (`docs/spec/ecs.md`, "Sparse sets"): both spawns share an archetype.
    assert_eq!(
        world.location(before[0]).unwrap().archetype(),
        world.location(after[0]).unwrap().archetype()
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[should_panic(expected = "template `Villager` doesn't give")]
fn setting_a_component_the_template_doesnt_give_panics() {
    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    struct Wings(u8);
    let mut world = world();
    world.register::<Wings>().unwrap();
    let _ = world.spawn_template_with("Villager", 1, |_, row| row.set(Wings(2)));
}
