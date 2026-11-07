//! Relation traits and cleanup policies (`docs/design/ecs.md`, "Relationships and hierarchies";
//! `DECISIONS.md`, "ECS Phase 2 plan", step 8, and "ECS relation traits and cleanup, step 8").

use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::dsl::DslQuery;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, With};
use engine_ecs::relation::{Cleanup, Relation, RelationError};
use engine_ecs::schedule::{Res, ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Name(&'static str);
impl Component for Name {}

/// At most one target: a new one replaces the old.
struct Wields;
impl Relation for Wields {
    type Data = ();
    const EXCLUSIVE: bool = true;
}

/// Both ways, each side with its own copy.
struct Friends;
impl Relation for Friends {
    type Data = f32;
    const SYMMETRIC: bool = true;
    fn reverse(data: &f32) -> f32 {
        *data
    }
}

/// Symmetric, but with no way to copy its data.
struct Broken;
impl Relation for Broken {
    type Data = f32;
    const SYMMETRIC: bool = true;
}

/// No cycles, and chains count.
struct InZone;
impl Relation for InZone {
    type Data = ();
    const TRANSITIVE: bool = true;
    const ACYCLIC: bool = true;
}

/// A part goes with what it's part of.
struct PartOf;
impl Relation for PartOf {
    type Data = ();
    const CLEANUP: Cleanup = Cleanup::DespawnSources;
}

/// A target that's anchored can't go while anything is anchored to it.
struct AnchoredTo;
impl Relation for AnchoredTo {
    type Data = ();
    const CLEANUP: Cleanup = Cleanup::Refuse;
}

fn spawn(world: &mut World, names: &[&'static str]) -> Vec<Entity> {
    names.iter().map(|n| world.spawn((Name(n),))).collect()
}

#[test]
fn an_exclusive_relations_new_target_replaces_the_old() {
    let mut world = World::new();
    let e = spawn(&mut world, &["hero", "sword", "axe"]);
    world.relate::<Wields>(e[0], e[1], ());
    world.relate::<Wields>(e[0], e[2], ());
    assert_eq!(
        world
            .targets::<Wields>(e[0])
            .map(|(t, _)| t)
            .collect::<Vec<_>>(),
        [e[2]]
    );
    assert_eq!(world.sources::<Wields>(e[1]).count(), 0);
}

#[test]
fn a_symmetric_pair_goes_both_ways_each_with_its_own_copy() {
    let mut world = World::new();
    let e = spawn(&mut world, &["ada", "bo"]);
    world.relate::<Friends>(e[0], e[1], 0.5);
    assert_eq!(world.pair::<Friends>(e[1], e[0]), Some(&0.5));
    *world.pair_mut::<Friends>(e[0], e[1]).unwrap() = 0.9;
    assert_eq!(
        world.pair::<Friends>(e[1], e[0]),
        Some(&0.5),
        "only that side changed"
    );
    world.unrelate::<Friends>(e[1], e[0]);
    assert!(!world.has_pair::<Friends>(e[0], e[1]), "both sides go");
}

#[test]
#[should_panic(expected = "reverse")]
fn a_symmetric_relation_with_data_needs_reverse() {
    let mut world = World::new();
    let e = spawn(&mut world, &["ada", "bo"]);
    world.relate::<Broken>(e[0], e[1], 1.0);
}

#[test]
fn an_acyclic_relation_refuses_a_pair_that_closes_a_cycle() {
    let mut world = World::new();
    let e = spawn(&mut world, &["room", "house", "town"]);
    world.relate::<InZone>(e[0], e[1], ());
    world.relate::<InZone>(e[1], e[2], ());
    match world.try_relate::<InZone>(e[2], e[0], ()) {
        Err(RelationError::Cycle { chain, .. }) => assert_eq!(chain, [e[2], e[0], e[1], e[2]]),
        other => panic!("{other:?}"),
    }
    assert!(!world.has_pair::<InZone>(e[2], e[0]));
    assert!(matches!(
        world.try_relate::<InZone>(e[0], e[0], ()),
        Err(RelationError::Cycle { .. })
    ));
}

#[test]
#[should_panic(expected = "cycle")]
fn relate_panics_where_try_relate_would_refuse() {
    let mut world = World::new();
    let e = spawn(&mut world, &["a", "b"]);
    world.relate::<InZone>(e[0], e[1], ());
    world.relate::<InZone>(e[1], e[0], ());
}

#[test]
fn a_transitive_relation_follows_chains_for_specific_targets() {
    let mut world = World::new();
    let e = spawn(&mut world, &["room", "house", "town", "field"]);
    world.relate::<InZone>(e[0], e[1], ());
    world.relate::<InZone>(e[1], e[2], ());
    assert!(world.reaches::<InZone>(e[0], e[2]));
    assert!(!world.reaches::<InZone>(e[2], e[0]));
    assert_eq!(
        world.targets::<InZone>(e[0]).count(),
        1,
        "targets stay direct"
    );
    let in_town = DslQuery::parse(&world, &format!("Name, (InZone, {})", e[2])).unwrap();
    assert_eq!(in_town.entities(&world), [e[0], e[1]]);
}

#[derive(Debug)]
struct Town(Entity);

#[derive(Debug, Default)]
struct Inside(Vec<&'static str>);

fn who_is_in_town(mut q: Query<&Name>, town: Res<Town>, mut inside: ResMut<Inside>) {
    inside.0.clear();
    q.with_target::<InZone>(town.0)
        .for_each(|name| inside.0.push(name.0));
}

#[test]
fn with_target_follows_chains_too() {
    let mut world = World::new();
    let e = spawn(&mut world, &["room", "house", "town"]);
    world.relate::<InZone>(e[0], e[1], ());
    world.relate::<InZone>(e[1], e[2], ());
    world.insert_resource(Town(e[2]));
    world.insert_resource(Inside::default());
    let mut schedule = Schedule::new();
    schedule.add(who_is_in_town);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Inside>().unwrap().0, ["house", "room"]);
}

#[test]
fn despawning_a_target_can_despawn_its_sources_in_turn() {
    let mut world = World::new();
    let e = spawn(&mut world, &["ship", "deck", "plank", "crew"]);
    world.relate::<PartOf>(e[1], e[0], ());
    world.relate::<PartOf>(e[2], e[1], ());
    world.despawn(e[0]);
    assert!(!world.contains(e[1]));
    assert!(!world.contains(e[2]), "a part of a part goes too");
    assert!(world.contains(e[3]));
}

#[test]
fn a_refusing_target_cant_be_despawned_while_it_has_sources() {
    let mut world = World::new();
    let e = spawn(&mut world, &["dock", "boat"]);
    world.relate::<AnchoredTo>(e[1], e[0], ());
    match world.try_despawn(e[0]) {
        Err(RelationError::Refused { sources, .. }) => assert_eq!(sources, [e[1]]),
        other => panic!("{other:?}"),
    }
    assert!(world.contains(e[0]));
    world.unrelate::<AnchoredTo>(e[1], e[0]);
    assert_eq!(world.try_despawn(e[0]), Ok(true));
}

#[test]
// In a fresh world the dock is 0v0 and the boat 1v0.
#[should_panic(
    expected = "`AnchoredTo` refuses to let 0v0 be despawned while these point at it: 1v0"
)]
fn despawn_panics_where_try_despawn_would_refuse() {
    let mut world = World::new();
    let e = spawn(&mut world, &["dock", "boat"]);
    world.relate::<AnchoredTo>(e[1], e[0], ());
    world.despawn(e[0]);
}

fn loop_zones(mut commands: Commands, mut q: Query<Entity, With<Name>>) {
    let mut all = Vec::new();
    q.for_each(|entity| all.push(entity));
    commands.relate::<InZone>(all[1], all[0], ());
}

#[test]
#[should_panic(expected = "loop_zones")]
fn a_refused_command_panics_naming_its_system() {
    let mut world = World::new();
    let e = spawn(&mut world, &["a", "b"]);
    world.relate::<InZone>(e[0], e[1], ());
    let mut schedule = Schedule::new();
    schedule.add(loop_zones);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
}
