//! Delta snapshots from change ticks (`docs/design/ecs.md`, "Snapshots, replay and multiplayer
//! readiness"; `DECISIONS.md`, "ECS Phase 3 plan" step 7 and "ECS snapshots, step 7").

use engine_ecs::entity::Entity;
use engine_ecs::reflect::RelationReflection;
use engine_ecs::relation::Relation;
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos(i32);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Tag;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
#[component(storage = "sparse")]
struct Burn(u8);

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

/// Two archetypes of 2,000 rows each: at 12 bytes a row a 16 KB chunk holds about 1,360, so each fills
/// two chunks.
fn crowd() -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_reflected_resource::<Score>();
    world.register_relation::<Owes>();
    world.insert_resource(Score(0));
    let mut people = Vec::new();
    for i in 0..2000 {
        people.push(world.spawn((Pos(i),)));
    }
    for i in 0..2000 {
        people.push(world.spawn((Pos(i), Tag)));
    }
    (world, people)
}

#[test]
fn the_first_snapshot_is_a_base_holding_every_chunk_with_rows() {
    let (world, _) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    let base = snapshots.get(0).unwrap();
    assert!(base.is_base());
    assert_eq!(base.chunk_count(), 4, "two chunks for each archetype");
    assert_eq!(base.row_count(), 4000);
    assert_eq!(
        base.types(),
        ["Score"],
        "the resource; no sparse sets or relations yet"
    );
}

#[test]
fn nothing_changed_is_an_empty_delta() {
    let (world, _) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    snapshots.take(&world);
    let delta = snapshots.get(1).unwrap();
    assert!(!delta.is_base());
    assert_eq!(delta.chunk_count(), 0);
    assert!(delta.types().is_empty());
}

#[test]
fn a_changed_value_puts_only_its_chunk_in_the_delta() {
    let (mut world, people) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    world.get_mut::<Pos>(people[5]).unwrap().0 = 99;
    snapshots.take(&world);
    assert_eq!(snapshots.get(1).unwrap().chunk_count(), 1);
}

#[test]
fn a_despawn_puts_the_chunk_it_left_in_the_delta() {
    let (mut world, people) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    world.despawn(people[0]);
    snapshots.take(&world);
    assert_eq!(snapshots.get(1).unwrap().chunk_count(), 1);
}

#[test]
fn a_move_puts_both_chunks_in_the_delta() {
    let (mut world, people) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    world.insert(people[0], Tag);
    snapshots.take(&world);
    assert_eq!(
        snapshots.get(1).unwrap().chunk_count(),
        2,
        "the one it left, the one it joined"
    );
}

#[test]
fn sparse_sets_relations_and_resources_appear_only_when_changed() {
    let (mut world, people) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    world.insert(people[1], Burn(3));
    snapshots.take(&world);
    assert_eq!(snapshots.get(1).unwrap().types(), ["Burn"]);
    world.remove::<Burn>(people[1]);
    snapshots.take(&world);
    assert_eq!(
        snapshots.get(2).unwrap().types(),
        ["Burn"],
        "a removal counts"
    );
    world.relate::<Owes>(people[2], people[3], 10);
    snapshots.take(&world);
    assert_eq!(snapshots.get(3).unwrap().types(), ["game::Owes"]);
    *world.pair_mut::<Owes>(people[2], people[3]).unwrap() = 11;
    snapshots.take(&world);
    assert_eq!(
        snapshots.get(4).unwrap().types(),
        ["game::Owes"],
        "a pair's data counts"
    );
    world.resource_mut::<Score>().unwrap().0 = 5;
    snapshots.take(&world);
    assert_eq!(snapshots.get(5).unwrap().types(), ["Score"]);
    snapshots.take(&world);
    assert!(snapshots.get(6).unwrap().types().is_empty());
}

#[test]
fn a_base_comes_every_n_snapshots() {
    let (world, _) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig { base_every: 3 });
    for _ in 0..7 {
        snapshots.take(&world);
    }
    let bases: Vec<bool> = (0..7)
        .map(|i| snapshots.get(i).unwrap().is_base())
        .collect();
    assert_eq!(bases, [true, false, false, true, false, false, true]);
    assert_eq!(SnapshotConfig::default().base_every, 60);
}

#[test]
fn a_delta_costs_what_changed_not_the_worlds_size() {
    let (mut world, people) = crowd();
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    let base_rows = snapshots.get(0).unwrap().row_count();
    world.get_mut::<Pos>(people[0]).unwrap().0 = 1;
    snapshots.take(&world);
    let delta_rows = snapshots.get(1).unwrap().row_count();
    assert_eq!(base_rows, 4000);
    assert!(delta_rows < base_rows / 2, "{delta_rows} rows re-encoded");
}
