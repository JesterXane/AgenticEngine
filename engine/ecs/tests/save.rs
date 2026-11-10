//! Saving and loading the whole world (`docs/design/ecs.md`, "Snapshots, replay and multiplayer
//! readiness"; `DECISIONS.md`, "ECS Phase 3 plan" step 6 and "ECS saves, step 6").

use engine_ecs::entity::Entity;
use engine_ecs::hook::HookWorld;
use engine_ecs::reflect::{Reflect, ReflectError};
use engine_ecs::save::LoadError;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(id = "game::Health")]
struct Health {
    current: u16,
    max: u16,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

/// Who an entity follows: a reference that has to be remapped on load.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Follows(Option<Entity>);

/// Added and removed often.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burning(u8);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(enableable)]
struct Shield(u8);

/// Not reflected: left out of saves.
#[derive(Component, Clone, Debug)]
#[component(opaque)]
struct Secret;

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

/// Not registered as reflected: left out of saves.
#[derive(Debug, PartialEq)]
struct Clock(u32);

#[derive(Reflect, Clone, Debug, Default, PartialEq)]
struct Spawned(u32);

fn count_spawn(world: &mut HookWorld<'_>, _: Entity) {
    world.resource_mut::<Spawned>().unwrap().0 += 1;
}

/// Counts every time it's added, as a game's bookkeeping might.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(on_add = count_spawn)]
struct Counted;

fn types(world: &mut World) {
    world.register::<Health>().unwrap();
    world.register::<Name>().unwrap();
    world.register::<Follows>().unwrap();
    world.register::<Burning>().unwrap();
    world.register::<Shield>().unwrap();
    world.register::<Counted>().unwrap();
    world.register_reflected_resource::<Score>();
    world.register_reflected_resource::<Spawned>();
}

/// A small world with every kind 6a saves, each entity given a stable id to find it after loading.
fn village() -> (World, [Entity; 4]) {
    let mut world = World::new();
    types(&mut world);
    world.insert_resource(Score(42));
    world.insert_resource(Clock(9));
    world.insert_resource(Spawned::default());
    let bram = world.spawn((Health { current: 3, max: 9 }, Name("Bram".into()), Counted));
    let bea = world.spawn((
        Health { current: 5, max: 5 },
        Name("Bea".into()),
        Follows(Some(bram)),
        Shield(2),
        Counted,
    ));
    let ghost = world.spawn((Name("Ghost".into()),));
    let cy = world.spawn((Follows(Some(ghost)), Secret, Counted));
    world.insert(bea, Burning(7));
    world.set_enabled::<Shield>(bea, false);
    for e in [bram, bea, ghost, cy] {
        world.give_stable_id(e);
    }
    world.despawn(ghost);
    (world, [bram, bea, ghost, cy])
}

fn loaded(bytes: &[u8]) -> World {
    let mut world = World::new();
    types(&mut world);
    world.load(bytes).unwrap();
    world
}

#[test]
fn a_saved_world_loads_with_every_entity_and_value() {
    let (world, [bram, bea, _, cy]) = village();
    let bytes = world.save().unwrap();
    let back = loaded(&bytes);
    assert_eq!(back.len(), 3);
    let find = |e: Entity| {
        back.find_stable(world.stable_id(e).unwrap())
            .expect("restored")
    };
    let (bram2, bea2, cy2) = (find(bram), find(bea), find(cy));
    assert_eq!(
        back.get::<Health>(bram2),
        Some(&Health { current: 3, max: 9 })
    );
    assert_eq!(back.get::<Name>(bea2), Some(&Name("Bea".into())));
    assert_eq!(back.get::<Burning>(bea2), Some(&Burning(7)), "sparse too");
    assert_eq!(back.get::<Shield>(bea2), Some(&Shield(2)));
    assert_eq!(back.is_enabled::<Shield>(bea2), Some(false), "still off");
    assert!(back.get::<Health>(cy2).is_none());
    assert!(
        back.contains(cy2),
        "an entity of only opaque components is still there"
    );
    assert_eq!(back.resource::<Score>(), Some(&Score(42)));
    assert_eq!(back.resource::<Clock>(), None, "not reflected, not saved");
}

#[test]
fn entity_references_are_remapped_and_dangling_ones_never_come_alive() {
    let (world, [bram, bea, _, cy]) = village();
    let back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert_eq!(
        back.get::<Follows>(find(bea)),
        Some(&Follows(Some(find(bram))))
    );
    let Follows(Some(gone)) = back.get::<Follows>(find(cy)).cloned().unwrap() else {
        panic!("still names someone");
    };
    assert!(
        !back.contains(gone),
        "the ghost was despawned before the save"
    );
    let mut grown = back;
    for _ in 0..10 {
        let e = grown.spawn(());
        assert_ne!(e, gone, "a dangling reference can't alias a new entity");
    }
}

#[test]
fn hooks_dont_fire_on_load_so_bookkeeping_isnt_counted_twice() {
    let (world, _) = village();
    assert_eq!(world.resource::<Spawned>(), Some(&Spawned(3)));
    let back = loaded(&world.save().unwrap());
    assert_eq!(back.resource::<Spawned>(), Some(&Spawned(3)));
}

#[test]
fn the_same_world_saves_to_the_same_bytes() {
    let one = village().0.save().unwrap();
    let two = village().0.save().unwrap();
    assert_eq!(one, two);
    let again = loaded(&one).save().unwrap();
    assert_eq!(
        loaded(&again).save().unwrap(),
        again,
        "with no fragmenting relations, a loaded world keeps its storage order, so it saves stably"
    );
}

#[test]
fn a_type_the_loading_build_doesnt_know_refuses_the_load() {
    let (world, _) = village();
    let bytes = world.save().unwrap();
    let mut bare = World::new();
    bare.register::<Name>().unwrap();
    let error = bare.load(&bytes).unwrap_err();
    assert!(
        matches!(&error, LoadError::UnknownType { path } if path == "game::Health"),
        "{error:?}"
    );
    assert!(error.to_string().contains("game::Health"), "{error}");
}

#[test]
fn loading_needs_a_fresh_world() {
    let (world, _) = village();
    let bytes = world.save().unwrap();
    let mut busy = World::new();
    types(&mut busy);
    busy.spawn((Name("already".into()),));
    assert!(matches!(busy.load(&bytes), Err(LoadError::NotFresh)));
}

#[test]
fn damaged_or_foreign_bytes_are_refused() {
    let (world, _) = village();
    let bytes = world.save().unwrap();
    let mut fresh = World::new();
    types(&mut fresh);
    assert!(matches!(
        fresh.load(b"not a save"),
        Err(LoadError::NotASave)
    ));
    for cut in [8, bytes.len() / 2, bytes.len() - 1] {
        let mut fresh = World::new();
        types(&mut fresh);
        assert!(fresh.load(&bytes[..cut]).is_err(), "cut at {cut}");
    }
}

mod old {
    use engine_ecs::{Component, Reflect};

    /// How an older build stored health: one field.
    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    #[component(id = "game::Health")]
    pub struct Health {
        pub hp: u16,
    }
}

/// The next version, with a step from the old one.
mod new {
    use engine_ecs::reflect::{ReflectError, Value};
    use engine_ecs::{Component, Reflect};

    #[derive(Component, Reflect, Clone, Debug, PartialEq)]
    #[component(id = "game::Health", version = 2, migrate(from = 1, with = from_hp))]
    pub struct Health {
        pub current: u16,
        pub max: u16,
    }

    fn from_hp(mut value: Value) -> Result<Value, ReflectError> {
        value.rename_field("hp", "current")?;
        let current = value.field::<u16>("current")?;
        value.add_field("max", Value::UInt(u64::from(current)))?;
        Ok(value)
    }
}

#[test]
fn an_older_save_migrates_as_it_loads_and_a_newer_one_is_refused() {
    let mut old_world = World::new();
    let e = old_world.spawn((old::Health { hp: 12 },));
    old_world.give_stable_id(e);
    let old_bytes = old_world.save().unwrap();

    let mut new_world = World::new();
    new_world.register::<new::Health>().unwrap();
    new_world.load(&old_bytes).unwrap();
    let e2 = new_world
        .find_stable(old_world.stable_id(e).unwrap())
        .unwrap();
    assert_eq!(
        new_world.get::<new::Health>(e2),
        Some(&new::Health {
            current: 12,
            max: 12
        })
    );

    let new_bytes = new_world.save().unwrap();
    let mut older = World::new();
    older.register::<old::Health>().unwrap();
    let error = older.load(&new_bytes).unwrap_err();
    assert!(
        matches!(
            &error,
            LoadError::Value(ReflectError::NewerVersion {
                found: 2,
                current: 1,
                ..
            })
        ),
        "{error:?}"
    );
}

#[test]
fn stable_ids_keep_drawing_where_they_left_off() {
    let (world, _) = village();
    let mut back = loaded(&world.save().unwrap());
    let mut original = village().0;
    let a = back.spawn(());
    let b = original.spawn(());
    assert_eq!(back.give_stable_id(a), original.give_stable_id(b));
}

#[test]
fn values_read_from_the_loaded_world_match_the_saved_ones() {
    let (world, [bram, ..]) = village();
    let back = loaded(&world.save().unwrap());
    let bram2 = back.find_stable(world.stable_id(bram).unwrap()).unwrap();
    assert_eq!(
        back.value(bram2, "Health").unwrap(),
        Health { current: 3, max: 9 }.to_value()
    );
    assert_eq!(back.stable_id(bram2), world.stable_id(bram));
}
