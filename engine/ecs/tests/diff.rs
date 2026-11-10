//! The JSON diff between two snapshots, for agents (`DECISIONS.md`, "ECS Phase 3 plan" step 8 and "ECS
//! snapshot diff, step 8").

use engine_ecs::entity::Entity;
use engine_ecs::reflect::RelationReflection;
use engine_ecs::relation::Relation;
use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Stats {
    max: u16,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Health {
    current: u16,
    stats: Stats,
    tags: Vec<String>,
}

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Hero;

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score {
    points: u32,
}

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Bell(u8);

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

fn health(current: u16) -> Health {
    Health {
        current,
        stats: Stats { max: 10 },
        tags: vec!["a".into(), "b".into()],
    }
}

fn world() -> World {
    let mut world = World::new();
    world.register_reflected_resource::<Score>();
    world.register_reflected_signal::<Bell>();
    world.register_relation::<Owes>();
    world.insert_resource(Score { points: 0 });
    world
}

fn id(world: &World, e: Entity) -> String {
    format!("{:032x}", world.stable_id(e).unwrap().0)
}

#[test]
fn a_changed_field_is_named_by_its_path_with_both_values() {
    let mut world = world();
    let bram = world.spawn((health(3), Name("Bram".into())));
    world.give_stable_id(bram);
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    {
        let h = world.get_mut::<Health>(bram).unwrap();
        h.current = 9;
        h.stats.max = 12;
        h.tags[1] = "c".into();
    }
    snapshots.take(&world);
    let diff = snapshots.diff(0, 1, &world).unwrap();
    let want = format!(
        r#""changed":[{{"entity":"{}","component":"Health","fields":[{{"path":"current","from":3,"to":9}},{{"path":"stats.max","from":10,"to":12}},{{"path":"tags[1]","from":"b","to":"c"}}]}}]"#,
        id(&world, bram)
    );
    assert!(diff.contains(&want), "{want}\nin\n{diff}");
    assert!(diff.starts_with(r#"{"from":0,"to":1,"#), "{diff}");
}

#[test]
fn spawns_despawns_and_components_added_or_removed_are_whole() {
    let mut world = world();
    let bram = world.spawn((Name("Bram".into()),));
    let bea = world.spawn((Name("Bea".into()), Hero));
    world.give_stable_id(bram);
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    world.insert(bram, Hero);
    world.despawn(bea);
    let cy = world.spawn((Name("Cy".into()),));
    snapshots.take(&world);
    let diff = snapshots.diff(0, 1, &world).unwrap();
    assert!(
        diff.contains(&format!(
            r#""spawned":[{{"entity":"{cy}","components":{{"Name":"Cy"}}}}]"#
        )),
        "{diff}"
    );
    assert!(
        diff.contains(&format!(r#""despawned":["{bea}"]"#)),
        "{diff}"
    );
    assert!(
        diff.contains(&format!(
            r#"{{"entity":"{}","component":"Hero","added":null}}"#,
            id(&world, bram)
        )),
        "{diff}"
    );
}

#[test]
fn relations_resources_and_signals_are_diffed_too() {
    let mut world = world();
    let a = world.spawn((Name("A".into()),));
    let b = world.spawn((Name("B".into()),));
    world.relate::<Owes>(a, b, 5);
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    *world.pair_mut::<Owes>(a, b).unwrap() = 6;
    world.relate::<Owes>(b, a, 1);
    world.resource_mut::<Score>().unwrap().points = 4;
    world.signal_after(a, Bell(2), 1.0);
    snapshots.take(&world);
    let diff = snapshots.diff(0, 1, &world).unwrap();
    for part in [
        format!(r#""added":[{{"relation":"game::Owes","source":"{b}","target":"{a}","data":1}}]"#),
        format!(
            r#""changed":[{{"relation":"game::Owes","source":"{a}","target":"{b}","from":5,"to":6}}]"#
        ),
        r#""resources":[{"resource":"Score","fields":[{"path":"points","from":0,"to":4}]}]"#.into(),
        format!(r#""sent":[{{"signal":"Bell","entity":"{a}","due":60,"payload":2}}]"#),
    ] {
        assert!(diff.contains(&part), "{part}\nin\n{diff}");
    }
}

#[test]
fn identical_snapshots_differ_in_nothing_and_a_diff_is_always_the_same_text() {
    let mut world = world();
    world.spawn((health(1),));
    let mut snapshots = Snapshots::new(SnapshotConfig::default());
    snapshots.take(&world);
    snapshots.take(&world);
    let diff = snapshots.diff(0, 1, &world).unwrap();
    assert_eq!(
        diff,
        r#"{"from":0,"to":1,"spawned":[],"despawned":[],"changed":[],"relations":{"added":[],"removed":[],"changed":[]},"resources":[],"signals":{"sent":[],"delivered":[]}}"#
    );
    assert_eq!(snapshots.diff(0, 1, &world).unwrap(), diff);
}
