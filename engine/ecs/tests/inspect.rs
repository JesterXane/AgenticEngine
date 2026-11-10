//! The world's agent-facing views (`DECISIONS.md`, "ECS Phase 4 plan" step 2 and "ECS agent service,
//! Phase 4 steps 1 and 2"): the schema list, one type's schema, a query's rows by page with field
//! projection, and one entity with its relationships.

use engine_ecs::inspect::InspectError;
use engine_ecs::reflect::RelationReflection;
use engine_ecs::relation::Relation;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos {
    x: f32,
    y: f32,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Bag {
    items: Vec<u8>,
}

#[derive(Component, Clone, Debug)]
#[component(opaque)]
struct Cache(#[allow(dead_code, reason = "only its being stored matters")] u8);

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

fn world() -> World {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.register::<Bag>().unwrap();
    world.register::<Cache>().unwrap();
    world.register_reflected_resource::<Score>();
    world.insert_resource(Score(3));
    world.register_relation::<Owes>();
    world
}

#[test]
fn the_schema_list_names_every_component_resource_and_relation() {
    let world = world();
    let list = world.schema_list_json();
    for part in [
        r#"{"name":"Pos","reflected":true,"kind":null,"sparse":false}"#,
        r#"{"name":"Cache","reflected":false,"kind":null,"sparse":false}"#,
        r#""resources":[{"name":"Score","reflected":true}]"#,
        r#""relations":[{"name":"game::Owes","reflected":true}]"#,
    ] {
        assert!(list.contains(part), "{part}\nin\n{list}");
    }
    let pos = world.schema_json("Pos").unwrap();
    assert!(pos.contains(r#""x":"#) && pos.contains(r#""y":"#), "{pos}");
    assert!(world.schema_json("Score").is_some());
    assert!(world.schema_json("game::Owes").is_some());
    assert!(world.schema_json("Nothing").is_none());
}

#[test]
fn a_query_pages_its_rows_and_projects_fields_by_path() {
    let mut world = world();
    for i in 0..250 {
        world.spawn((
            Pos {
                x: i as f32,
                y: 0.0,
            },
            Bag {
                items: vec![1, 2, i as u8],
            },
        ));
    }
    world.spawn((Bag { items: vec![] },));
    let page = world.query_json("Pos, Bag", &[], 0, 100).unwrap();
    assert!(page.starts_with(r#"{"total":250,"next":"100","rows":[{"entity":"0v0","components":{"Pos":{"x":0,"y":0},"Bag":{"items":[1,2,0]}}}"#), "{}", &page[..200]);
    let last = world.query_json("Pos, Bag", &[], 200, 100).unwrap();
    assert!(
        last.starts_with(r#"{"total":250,"next":null,"rows":[{"entity":"200v0""#),
        "{}",
        &last[..120]
    );
    let fields = ["Pos.x".to_owned(), "Bag.items[2]".to_owned()];
    let projected = world.query_json("Pos", &fields, 7, 1).unwrap();
    assert_eq!(
        projected,
        r#"{"total":250,"next":"8","rows":[{"entity":"7v0","components":{"Pos":{"x":7},"Bag":{"items[2]":7}}}]}"#
    );
    assert!(matches!(
        world.query_json("Pos, (", &[], 0, 10),
        Err(InspectError::Query { .. })
    ));
    assert!(matches!(
        world.query_json("Pos", &["Pos.z".to_owned()], 0, 10),
        Err(InspectError::Field { .. })
    ));
}

#[test]
fn rows_for_given_entities_leave_out_the_dead() {
    let mut world = world();
    let a = world.spawn((Pos { x: 1.0, y: 2.0 },));
    let b = world.spawn((Pos { x: 3.0, y: 4.0 },));
    world.despawn(b);
    assert_eq!(
        world.rows_json(&[a, b], &["Pos.y".to_owned()]).unwrap(),
        format!(r#"[{{"entity":"{a}","components":{{"Pos":{{"y":2}}}}}}]"#)
    );
}

#[test]
fn an_entity_comes_with_its_relationships_both_ways() {
    let mut world = world();
    let a = world.spawn((Pos { x: 1.0, y: 2.0 }, Cache(1)));
    let b = world.spawn((Pos { x: 3.0, y: 4.0 },));
    world.relate::<Owes>(a, b, 9);
    world.give_stable_id(b);
    let json = world.entity_get_json(a).unwrap();
    assert!(json.contains(r#""opaque":["Cache"]"#), "{json}");
    assert!(
        json.ends_with(&format!(
            r#""relations":{{"out":[{{"relation":"game::Owes","target":"{b}","data":9}}],"in":[]}}}}"#
        )),
        "{json}"
    );
    let json = world.entity_get_json(b).unwrap();
    assert!(
        json.contains(&format!(
            r#""in":[{{"relation":"game::Owes","source":"{a}","data":9}}]"#
        )),
        "{json}"
    );
    // An entity is named by its handle or its stable id.
    assert_eq!(world.parse_entity(&a.to_string()), Some(a));
    let id = format!("{:032x}", world.stable_id(b).unwrap().0);
    assert_eq!(world.parse_entity(&id), Some(b));
    assert_eq!(world.parse_entity("99v0"), None);
    assert_eq!(world.parse_entity("nonsense"), None);
}
