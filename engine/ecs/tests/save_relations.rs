//! Saving and loading relations (`DECISIONS.md`, "ECS saves, step 6": relations are saved like
//! components, with a stable path and their data reflected).

use engine_ecs::entity::Entity;
use engine_ecs::reflect::{Reflect, RelationReflection};
use engine_ecs::relation::{ChildOf, IsA, Prefab, Relation};
use engine_ecs::save::LoadError;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

/// Read through `IsA`.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(instance = "inherit")]
struct Mesh(u32);

/// A debt, with how much is owed.
struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

/// Friends, both ways, each side with its own note.
struct Friends;
impl Relation for Friends {
    type Data = String;
    const SYMMETRIC: bool = true;
    const REFLECT: Option<RelationReflection> =
        Some(RelationReflection::of::<Friends>("game::Friends"));
    fn reverse(data: &String) -> String {
        data.clone()
    }
}

/// Not reflected: left out of saves.
struct Glances;
impl Relation for Glances {
    type Data = ();
}

fn types(world: &mut World) {
    world.register::<Name>().unwrap();
    world.register::<Mesh>().unwrap();
    world.register_relation::<Owes>();
    world.register_relation::<Friends>();
    world.register_relation::<Glances>();
}

struct Village {
    world: World,
    bram: Entity,
    bea: Entity,
    bo: Entity,
    prefab: Entity,
    orc: Entity,
}

fn village() -> Village {
    let mut world = World::new();
    types(&mut world);
    let bram = world.spawn((Name("Bram".into()),));
    let bea = world.spawn((Name("Bea".into()),));
    let bo = world.spawn((Name("Bo".into()),));
    world.relate::<ChildOf>(bea, bram, ());
    world.relate::<ChildOf>(bo, bram, ());
    world.relate::<Owes>(bea, bram, 30);
    world.relate::<Friends>(bea, bo, "from Bea".into());
    *world.pair_mut::<Friends>(bo, bea).unwrap() = "from Bo".into();
    world.relate::<Glances>(bo, bram, ());
    let prefab = world.spawn((Name("orc".into()), Mesh(7), Prefab));
    let orc = world.instantiate(prefab).unwrap();
    for e in [bram, bea, bo, prefab, orc] {
        world.give_stable_id(e);
    }
    Village {
        world,
        bram,
        bea,
        bo,
        prefab,
        orc,
    }
}

fn loaded(bytes: &[u8]) -> World {
    let mut world = World::new();
    types(&mut world);
    world.load(bytes).unwrap();
    world
}

#[test]
fn hierarchy_data_symmetric_pairs_and_prefabs_come_back() {
    let v = village();
    let back = loaded(&v.world.save().unwrap());
    let find = |e: Entity| back.find_stable(v.world.stable_id(e).unwrap()).unwrap();
    let (bram, bea, bo) = (find(v.bram), find(v.bea), find(v.bo));
    assert_eq!(back.parent(bea), Some(bram));
    let mut children = back.children(bram);
    children.sort();
    let mut want = vec![bea, bo];
    want.sort();
    assert_eq!(children, want, "ChildOf, fragmenting, with its marks");
    assert_eq!(back.pair::<Owes>(bea, bram), Some(&30));
    assert_eq!(back.pair::<Friends>(bea, bo), Some(&"from Bea".to_owned()));
    assert_eq!(
        back.pair::<Friends>(bo, bea),
        Some(&"from Bo".to_owned()),
        "each side keeps its own copy"
    );
    let (prefab, orc) = (find(v.prefab), find(v.orc));
    assert!(back.has_pair::<IsA>(orc, prefab));
    assert_eq!(back.get::<Mesh>(orc), Some(&Mesh(7)), "read through IsA");
    assert_eq!(back.get::<Prefab>(prefab), Some(&Prefab), "still a prefab");
}

#[test]
fn an_unreflected_relation_is_left_out() {
    let v = village();
    let back = loaded(&v.world.save().unwrap());
    let find = |e: Entity| back.find_stable(v.world.stable_id(e).unwrap()).unwrap();
    assert!(!back.has_pair::<Glances>(find(v.bo), find(v.bram)));
}

#[test]
fn a_relation_the_loading_build_doesnt_register_refuses_the_load() {
    let v = village();
    let bytes = v.world.save().unwrap();
    let mut bare = World::new();
    bare.register::<Name>().unwrap();
    bare.register::<Mesh>().unwrap();
    let error = bare.load(&bytes).unwrap_err();
    assert!(
        matches!(&error, LoadError::UnknownType { path } if path == "game::Owes" || path == "game::Friends"),
        "{error:?}"
    );
}

/// A save is the same bytes for the same world. A loaded world may store its entities in another order
/// (relating fragmenting pairs after the components makes archetypes in another order), so its save can
/// differ in bytes, but it holds the same world: loading it again gives the same values and pairs.
#[test]
fn a_loaded_world_saves_and_loads_again_unchanged() {
    let v = village();
    let first = v.world.save().unwrap();
    assert_eq!(
        v.world.save().unwrap(),
        first,
        "the same world, the same bytes"
    );
    let twice = loaded(&loaded(&first).save().unwrap());
    let find = |e: Entity| twice.find_stable(v.world.stable_id(e).unwrap()).unwrap();
    let (bram, bea, bo) = (find(v.bram), find(v.bea), find(v.bo));
    assert_eq!(twice.parent(bo), Some(bram));
    assert_eq!(twice.pair::<Owes>(bea, bram), Some(&30));
    assert_eq!(twice.pair::<Friends>(bo, bea), Some(&"from Bo".to_owned()));
    assert_eq!(twice.get::<Mesh>(find(v.orc)), Some(&Mesh(7)));
    assert_eq!(twice.get::<Name>(bea), Some(&Name("Bea".into())));
    assert_eq!(twice.len(), v.world.len());
}

#[test]
fn the_unit_type_reflects_as_an_empty_tuple() {
    assert_eq!(<()>::from_value(&().to_value()), Ok(()));
}
