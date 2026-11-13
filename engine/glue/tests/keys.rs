//! Glue step 1: `Key`, `Keys`, `rebuild_keys` and `Kind` (`docs/design/g-ecs-glue.md`, section 5,
//! "Shared pieces"; section 10, tests 1 and 3; `DECISIONS.md`, 2026-11-13, "Track G, the ECS glue
//! crate", Q3 and Q5).

use engine_core::state_hash::state_hash;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_glue::{Key, Keys, Kind, rebuild_keys};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world
}

fn next(world: &mut World) -> Key {
    world.resource_mut::<Keys>().expect("keys").next_key()
}

fn holder(world: &World, key: Key) -> Option<Entity> {
    world.resource::<Keys>().expect("keys").entity(key)
}

#[test]
fn a_key_hashes_as_its_u32_and_a_kind_as_its_u16() {
    // The module replays key their entities by `u32` and their kinds by `u16`, so the glue's
    // hashes can reach the same goldens.
    assert_eq!(state_hash(&Key(7)), state_hash(&7u32));
    assert_eq!(state_hash(&Key(u32::MAX)), state_hash(&u32::MAX));
    assert_eq!(state_hash(&Kind(3)), state_hash(&3u16));
}

#[test]
fn a_key_and_a_kind_spawn_and_read_back() {
    let mut world = world();
    let key = next(&mut world);
    let e = world.spawn((key, Kind(2)));
    assert_eq!(world.get::<Key>(e), Some(&key));
    assert_eq!(world.get::<Kind>(e), Some(&Kind(2)));
}

#[test]
fn keys_are_handed_out_in_order_and_filed_when_spawned() {
    let mut world = world();
    let keys: Vec<Key> = (0..3).map(|_| next(&mut world)).collect();
    assert_eq!(keys, vec![Key(0), Key(1), Key(2)]);
    assert_eq!(
        holder(&world, Key(1)),
        None,
        "a key is filed when an entity gets it"
    );
    let es: Vec<Entity> = keys.iter().map(|&k| world.spawn((k,))).collect();
    for (k, e) in keys.iter().zip(&es) {
        assert_eq!(holder(&world, *k), Some(*e));
    }
    assert_eq!(world.resource::<Keys>().unwrap().len(), 3);
}

#[test]
fn a_despawned_key_is_unfiled_and_never_handed_out_again() {
    let mut world = world();
    let a = next(&mut world);
    let ea = world.spawn((a,));
    let b = next(&mut world);
    world.spawn((b,));
    assert!(world.despawn(ea));
    assert_eq!(holder(&world, a), None);
    assert_eq!(world.resource::<Keys>().unwrap().len(), 1);
    let more: Vec<Key> = (0..4).map(|_| next(&mut world)).collect();
    assert!(!more.contains(&a) && !more.contains(&b), "{more:?}");
    assert_eq!(more, vec![Key(2), Key(3), Key(4), Key(5)]);
}

#[test]
fn removing_or_replacing_a_key_refiles_it() {
    let mut world = world();
    let e = world.spawn((Key(4),));
    world.insert(e, Key(9));
    assert_eq!(holder(&world, Key(4)), None);
    assert_eq!(holder(&world, Key(9)), Some(e));
    assert_eq!(world.remove::<Key>(e), Some(Key(9)));
    assert_eq!(holder(&world, Key(9)), None);
    assert!(world.resource::<Keys>().unwrap().is_empty());
}

#[test]
fn an_explicit_key_is_filed_and_skipped_by_the_counter_even_after_it_goes() {
    let mut world = world();
    let hunter = world.spawn((Key(u32::MAX),));
    let fixed = world.spawn((Key(2),));
    assert_eq!(holder(&world, Key(u32::MAX)), Some(hunter));
    assert_eq!(holder(&world, Key(2)), Some(fixed));
    assert!(world.despawn(fixed));
    // The counter never hands out 2, though nobody holds it now: keys aren't reused.
    let got: Vec<Key> = (0..4).map(|_| next(&mut world)).collect();
    assert_eq!(got, vec![Key(0), Key(1), Key(3), Key(4)]);
}

#[test]
fn an_explicit_key_may_be_given_again_once_its_holder_is_gone() {
    let mut world = world();
    let first = world.spawn((Key(5),));
    assert!(world.despawn(first));
    let second = world.spawn((Key(5),));
    assert_eq!(holder(&world, Key(5)), Some(second));
}

// Refusals panic, which aborts on WebAssembly, so they're native only (as engine-ecs's are).
#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Key(5) is already held")]
fn a_key_another_entity_holds_is_refused() {
    let mut world = world();
    world.spawn((Key(5),));
    world.spawn((Key(5),));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Keys")]
fn a_key_without_the_keys_resource_is_refused() {
    let mut world = World::new();
    world.spawn((Key(0),));
}

fn saving_world() -> World {
    let mut world = world();
    world.register::<Key>().unwrap();
    world.register::<Kind>().unwrap();
    world.register_reflected_resource::<Keys>();
    world
}

#[test]
fn after_a_load_rebuild_keys_files_every_key_again_and_the_counter_carries_on() {
    let mut world = saving_world();
    let mut held = Vec::new();
    for kind in 0..5u16 {
        let key = next(&mut world);
        world.spawn((key, Kind(kind)));
        held.push((key, Kind(kind)));
    }
    world.spawn((Key(u32::MAX), Kind(9)));
    held.push((Key(u32::MAX), Kind(9)));
    // Key 1 goes, so the counter's skip list and the gap both have to survive.
    let one = holder(&world, Key(1)).unwrap();
    world.despawn(one);
    held.retain(|&(k, _)| k != Key(1));
    let bytes = world.save().expect("save");

    let mut loaded = saving_world();
    loaded.load(&bytes).expect("load");
    // Hooks are silent during a load, so nothing is filed yet.
    assert!(loaded.resource::<Keys>().unwrap().is_empty());
    rebuild_keys(&mut loaded);
    assert_eq!(loaded.resource::<Keys>().unwrap().len(), held.len());
    for &(key, kind) in &held {
        let e = holder(&loaded, key).unwrap_or_else(|| panic!("{key:?} not filed"));
        assert_eq!(loaded.get::<Key>(e), Some(&key));
        assert_eq!(loaded.get::<Kind>(e), Some(&kind));
    }
    assert_eq!(
        next(&mut loaded),
        Key(5),
        "the counter carries on, and 1 isn't reused"
    );
}
