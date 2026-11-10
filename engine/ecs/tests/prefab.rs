//! IsA prefabs (`docs/design/ecs.md`, "Relationships and hierarchies"; `DECISIONS.md`, "ECS Phase 2
//! plan", step 10, and "ECS IsA prefabs, step 10").

use engine_ecs::component::{Component, Instance};
use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Has, Query, QueryState, With, Without};
use engine_ecs::relation::{ChildOf, IsA, Prefab, RelationError};
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Name(&'static str);
impl Component for Name {
    fn instance_copy(&self) -> Self {
        *self
    }
}

/// Each instance gets its own.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {
    fn instance_copy(&self) -> Self {
        *self
    }
}

/// Read through from the prefab.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mesh(u32);
impl Component for Mesh {
    const INSTANCE: Instance = Instance::Inherit;
    fn instance_copy(&self) -> Self {
        *self
    }
}

/// Left behind.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scratch;
impl Component for Scratch {
    const INSTANCE: Instance = Instance::Skip;
}

/// Copied by default, with no way to copy it.
#[derive(Debug)]
struct Uncopyable;
impl Component for Uncopyable {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ship;
impl Component for Ship {
    fn instance_copy(&self) -> Self {
        *self
    }
}

fn names<F: engine_ecs::query::QueryFilter>(world: &mut World) -> Vec<&'static str> {
    let mut query = QueryState::<&Name, F>::new(world);
    let mut found = Vec::new();
    query.for_each(world, |name| found.push(name.0));
    found
}

fn orc_prefab(world: &mut World) -> Entity {
    world.spawn((Name("orc"), Health(10), Mesh(7), Scratch, Prefab))
}

#[test]
fn a_prefab_is_hidden_from_queries_unless_they_name_it() {
    let mut world = World::new();
    orc_prefab(&mut world);
    world.spawn((Name("tree"),));
    assert_eq!(names::<()>(&mut world), ["tree"]);
    assert_eq!(names::<With<Prefab>>(&mut world), ["orc"]);
    assert_eq!(DslQuery::parse(&world, "Name").unwrap().count(&world), 1);
    assert_eq!(
        DslQuery::parse(&world, "Name, with Prefab")
            .unwrap()
            .count(&world),
        1
    );
}

#[test]
fn instantiating_copies_inherits_or_skips_each_component() {
    let mut world = World::new();
    let prefab = orc_prefab(&mut world);
    let orc = world.instantiate(prefab).unwrap();
    assert!(world.has_pair::<IsA>(orc, prefab));
    assert_eq!(world.get::<Health>(orc), Some(&Health(10)));
    world.get_mut::<Health>(orc).unwrap().0 = 3;
    assert_eq!(
        world.get::<Health>(prefab),
        Some(&Health(10)),
        "its own copy"
    );
    assert_eq!(world.get::<Mesh>(orc), Some(&Mesh(7)), "read through");
    assert!(world.get_mut::<Mesh>(orc).is_none(), "not stored on it");
    assert_eq!(world.get::<Scratch>(orc), None);
    assert_eq!(world.get::<Prefab>(orc), None, "an instance isn't a prefab");
    assert_eq!(names::<()>(&mut world), ["orc"]);
}

#[test]
#[should_panic(expected = "instance_copy")]
fn copying_needs_the_components_copy_fn() {
    let mut world = World::new();
    let prefab = world.spawn((Uncopyable, Prefab));
    world.instantiate(prefab);
}

#[test]
fn every_read_sees_an_inherited_value() {
    let mut world = World::new();
    let prefab = orc_prefab(&mut world);
    let orc = world.instantiate(prefab).unwrap();
    let tree = world.spawn((Name("tree"),));

    let mut meshes = QueryState::<(Entity, &Mesh)>::new(&mut world);
    let mut found = Vec::new();
    meshes.for_each(&mut world, |(e, mesh)| found.push((e, mesh.0)));
    assert_eq!(found, [(orc, 7)]);

    let mut has = QueryState::<(Entity, Has<Mesh>, Option<&Mesh>)>::new(&mut world);
    let mut found = Vec::new();
    has.for_each(&mut world, |(e, has, mesh)| {
        found.push((e, has, mesh.copied()))
    });
    found.sort_by_key(|(e, ..)| *e);
    assert_eq!(found, [(orc, true, Some(Mesh(7))), (tree, false, None)]);

    assert_eq!(names::<With<Mesh>>(&mut world), ["orc"]);
    assert_eq!(names::<Without<Mesh>>(&mut world), ["tree"]);
    let text = |world: &World, text: &str| DslQuery::parse(world, text).unwrap().entities(world);
    assert_eq!(text(&world, "Name, Mesh"), [orc]);
    assert_eq!(text(&world, "Name, !Mesh"), [tree]);
    let typed = QueryState::<(&Name, &Mesh)>::new(&mut world);
    assert_eq!(
        typed.plan(),
        DslQuery::parse(&world, "Name, Mesh").unwrap().plan(),
        "the same plan, typed or text"
    );
}

#[test]
fn writing_reaches_only_owned_values_until_overridden() {
    let mut world = World::new();
    let prefab = orc_prefab(&mut world);
    let orc = world.instantiate(prefab).unwrap();
    let mut writers = QueryState::<&mut Mesh>::new(&mut world);
    let mut count = 0;
    writers.for_each(&mut world, |_| count += 1);
    assert_eq!(count, 0, "the prefab is hidden, and the orc owns none");

    assert!(world.override_component::<Mesh>(orc));
    writers.for_each(&mut world, |mesh| mesh.0 = 9);
    assert_eq!(world.get::<Mesh>(orc), Some(&Mesh(9)));
    assert_eq!(
        world.get::<Mesh>(prefab),
        Some(&Mesh(7)),
        "the prefab is untouched"
    );
    assert!(!world.override_component::<Ship>(orc), "nothing to copy");
}

#[test]
fn removing_takes_only_an_owned_value() {
    let mut world = World::new();
    let prefab = orc_prefab(&mut world);
    let orc = world.instantiate(prefab).unwrap();
    assert_eq!(world.remove::<Mesh>(orc), None, "the orc only inherits it");
    assert_eq!(world.get::<Mesh>(orc), Some(&Mesh(7)), "still read through");
    assert_eq!(
        world.get::<Mesh>(prefab),
        Some(&Mesh(7)),
        "the prefab keeps it"
    );

    assert!(world.override_component::<Mesh>(orc));
    world.get_mut::<Mesh>(orc).unwrap().0 = 9;
    assert_eq!(world.remove::<Mesh>(orc), Some(Mesh(9)), "its own copy");
    assert_eq!(
        world.get::<Mesh>(orc),
        Some(&Mesh(7)),
        "back to the prefab's"
    );
}

#[test]
fn isa_chains_count_and_the_nearest_value_wins() {
    let mut world = World::new();
    let base = orc_prefab(&mut world);
    let chief = world.spawn((Name("chief"), Mesh(8), Prefab));
    world.relate::<IsA>(chief, base, ());
    let boss = world.instantiate(chief).unwrap();
    assert_eq!(
        world.get::<Mesh>(boss),
        Some(&Mesh(8)),
        "the nearer prefab's"
    );
    assert_eq!(
        world.get::<Health>(boss),
        Some(&Health(10)),
        "copied from up the chain"
    );
    assert_eq!(world.get::<Name>(boss), Some(&Name("chief")));
    let text = DslQuery::parse(&world, &format!("Name, (IsA, {base})")).unwrap();
    assert_eq!(
        text.entities(&world),
        [boss],
        "chains count for a specific target"
    );

    // Exclusive: a second prefab replaces the first.
    world.relate::<IsA>(boss, base, ());
    assert_eq!(world.targets::<IsA>(boss).count(), 1);
    assert_eq!(world.get::<Mesh>(boss), Some(&Mesh(7)));
}

#[test]
fn instantiating_copies_the_prefabs_children() {
    let mut world = World::new();
    let ship = world.spawn((Name("ship"), Ship, Prefab));
    let mast = world.spawn((Name("mast"), Mesh(2), Prefab));
    let flag = world.spawn((Name("flag"), Prefab));
    world.relate::<ChildOf>(mast, ship, ());
    world.relate::<ChildOf>(flag, mast, ());
    let boat = world.instantiate(ship).unwrap();
    let [boat_mast] = world.children(boat)[..] else {
        panic!("one child: {:?}", world.children(boat));
    };
    assert!(world.has_pair::<IsA>(boat_mast, mast));
    assert_eq!(world.get::<Mesh>(boat_mast), Some(&Mesh(2)));
    let [boat_flag] = world.children(boat_mast)[..] else {
        panic!("one grandchild");
    };
    assert_eq!(world.get::<Name>(boat_flag), Some(&Name("flag")));
    assert_eq!(world.children(ship), [mast], "the prefab keeps its own");
    assert_eq!(names::<()>(&mut world).len(), 3);
}

#[test]
fn a_prefab_with_instances_cant_be_despawned() {
    let mut world = World::new();
    let prefab = orc_prefab(&mut world);
    let orc = world.instantiate(prefab).unwrap();
    match world.try_despawn(prefab) {
        Err(RelationError::Refused { sources, .. }) => assert_eq!(sources, [orc]),
        other => panic!("{other:?}"),
    }
    world.despawn(orc);
    assert_eq!(world.try_despawn(prefab), Ok(true));
    assert_eq!(world.instantiate(prefab), None, "a stale handle");
}

fn paint_land(_: Query<&mut Mesh, Without<Ship>>) {}
fn read_ships(_: Query<&Mesh, With<Ship>>) {}

#[test]
fn an_inherited_read_meets_a_writer_its_archetypes_would_keep_apart() {
    // The ship's mesh may be on a prefab without Ship, which the writer reaches.
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(paint_land);
    schedule.add(read_ships);
    let errors = schedule.build(&mut world).unwrap_err();
    assert!(errors[0].to_string().contains("Mesh"), "{}", errors[0]);
}
