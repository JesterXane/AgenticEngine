//! Stable type ids and stable entity ids (`docs/design/ecs.md`, "Reflection, schema and serialization"
//! and "Entities"; `DECISIONS.md`, "ECS Phase 3 plan" step 3 and "ECS stable ids, step 3").

use engine_ecs::error::EcsError;
use engine_ecs::reflect::{Reflect, StableId, StableTypeId, Value, fnv1a_64};
use engine_ecs::world::{World, WorldConfig};
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Health {
    current: u16,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Mana")]
struct Mana(u16);

mod elsewhere {
    use engine_ecs::{Component, Reflect};

    /// Claims the id `Mana` fixed, as moved code might by mistake.
    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    #[component(id = "game::Mana")]
    pub struct OldMana(pub u16);
}

fn seeded(seed: u64) -> World {
    World::with_config(WorldConfig {
        seed,
        ..WorldConfig::default()
    })
    .unwrap()
}

#[test]
fn fnv1a_matches_the_published_vectors() {
    // `test_fnv.c` in github.com/lcn2/fnv, linked from the FNV page by Landon Curt Noll.
    assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn a_types_stable_id_hashes_its_path_which_defaults_to_module_and_name() {
    let path = Health::schema().path;
    assert_eq!(path, format!("{}::Health", module_path!()));
    assert_eq!(
        Health::schema().stable_id(),
        StableTypeId(fnv1a_64(path.as_bytes()))
    );
}

#[test]
fn a_fixed_id_keeps_the_path_wherever_the_code_moves() {
    assert_eq!(Mana::schema().path, "game::Mana");
    assert_eq!(
        Mana::schema().stable_id(),
        StableTypeId(fnv1a_64(b"game::Mana"))
    );
}

#[test]
fn the_version_isnt_part_of_the_id() {
    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    #[component(id = "game::Mana", version = 5)]
    struct NewMana(u16);
    assert_eq!(NewMana::schema().version, 5);
    assert_eq!(NewMana::schema().stable_id(), Mana::schema().stable_id());
}

#[test]
fn two_components_with_one_stable_id_are_refused() {
    let mut world = World::new();
    world.spawn((Mana(1),));
    let error = world.register::<elsewhere::OldMana>().unwrap_err();
    assert!(
        matches!(error, EcsError::DuplicateStableId { .. }),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(message.contains("game::Mana"), "{message}");
    assert!(message.contains("OldMana"), "{message}");
}

#[test]
fn a_component_is_found_by_its_stable_id() {
    let mut world = World::new();
    world.spawn((Health { current: 1 }, Mana(2)));
    let id = world
        .component_by_stable_id(Mana::schema().stable_id())
        .expect("registered");
    assert_eq!(Ok(id), world.register::<Mana>(), "the same component");
    assert!(
        world
            .component_by_stable_id(StableTypeId(fnv1a_64(b"nothing")))
            .is_none()
    );
}

#[test]
fn the_same_seed_and_order_give_the_same_entity_ids() {
    let ids = |seed| {
        let mut world = seeded(seed);
        (0..5)
            .map(|i| {
                let e = world.spawn((Health { current: i },));
                world.give_stable_id(e).unwrap()
            })
            .collect::<Vec<StableId>>()
    };
    assert_eq!(ids(7), ids(7));
    assert_ne!(ids(7), ids(8));
    let all = ids(7);
    for (i, a) in all.iter().enumerate() {
        assert!(!all[i + 1..].contains(a), "unique");
    }
}

#[test]
fn an_entity_is_found_by_its_stable_id_until_it_goes() {
    let mut world = seeded(1);
    let e = world.spawn((Health { current: 1 },));
    assert_eq!(world.stable_id(e), None, "opt-in");
    let id = world.give_stable_id(e).unwrap();
    assert_eq!(world.give_stable_id(e), Some(id), "asking again keeps it");
    assert_eq!(world.stable_id(e), Some(id));
    assert_eq!(world.find_stable(id), Some(e));
    world.despawn(e);
    assert_eq!(world.find_stable(id), None);

    let f = world.spawn((Health { current: 2 },));
    let id = world.give_stable_id(f).unwrap();
    world.remove::<StableId>(f);
    assert_eq!(world.find_stable(id), None);
    let g = world.spawn(());
    assert!(world.give_stable_id(g).is_some());
}

#[test]
fn a_stable_id_inserted_directly_is_found() {
    let mut world = World::new();
    let a = world.spawn(());
    let id = StableId(0x0123_4567_89ab_cdef_0011_2233_4455_6677);
    world.insert(a, id);
    assert_eq!(world.find_stable(id), Some(a));
    let other = StableId(7);
    world.insert(a, other);
    assert_eq!(
        world.find_stable(other),
        Some(a),
        "replacing it refiles the entity"
    );
    assert_eq!(world.find_stable(id), None);
}

// A panic aborts a Wasm test, so this runs natively, as the crate's other refusal tests do.
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "already")]
fn two_entities_cant_share_a_stable_id() {
    let mut world = World::new();
    let a = world.spawn(());
    let b = world.spawn(());
    let id = StableId(0x0123_4567_89ab_cdef_0011_2233_4455_6677);
    world.insert(a, id);
    world.insert(b, id);
}

#[test]
fn a_stable_id_reads_as_32_hex_digits() {
    let id = StableId(0x0123_4567_89ab_cdef_0011_2233_4455_6677);
    assert_eq!(
        id.to_value(),
        Value::Str("0123456789abcdef0011223344556677".into())
    );
    assert_eq!(StableId::from_value(&id.to_value()).unwrap(), id);
    assert!(StableId::from_value(&Value::Str("xyz".into())).is_err());
}

#[test]
fn giving_a_dead_entity_a_stable_id_gives_none() {
    let mut world = World::new();
    let e = world.spawn(());
    world.despawn(e);
    assert_eq!(world.give_stable_id(e), None);
}
