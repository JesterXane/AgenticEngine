//! Edits as JSON (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and 6"): every
//! kind of edit, rollback on a refusal, undo from before-images with conflicts refused, and a dry run
//! that leaves the live world alone and names its entities.

use engine_ecs::edit::EditError;
use engine_ecs::entity::Entity;
use engine_ecs::json::parse;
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
struct Name(String);

#[derive(Reflect, Clone, Debug, PartialEq)]
struct Score(u32);

struct Owes;
impl Relation for Owes {
    type Data = u32;
    const REFLECT: Option<RelationReflection> = Some(RelationReflection::of::<Owes>("game::Owes"));
}

fn world() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register::<Pos>().unwrap();
    world.register::<Name>().unwrap();
    world.register_reflected_resource::<Score>();
    world.insert_resource(Score(1));
    world.register_relation::<Owes>();
    let a = world.spawn((Pos { x: 1.0, y: 2.0 }, Name("Ada".into())));
    let b = world.spawn((Pos { x: 5.0, y: 6.0 },));
    world.relate::<Owes>(a, b, 3);
    (world, a, b)
}

fn live(world: &World, name: &str) -> Option<Entity> {
    world.parse_entity(name)
}

#[test]
fn every_kind_of_edit_applies_and_undo_puts_it_all_back() {
    let (mut world, a, b) = world();
    let edits = parse(&format!(
        r#"[
          {{"op": "set_field", "entity": "{a}", "path": "Pos.x", "value": 9}},
          {{"op": "set", "entity": "{b}", "component": "Pos", "value": {{"x": 0, "y": 0}}}},
          {{"op": "insert", "entity": "{b}", "component": "Name", "value": "Bo"}},
          {{"op": "remove", "entity": "{a}", "component": "Name"}},
          {{"op": "spawn", "components": {{"Name": "Cy", "Pos": {{"x": 3, "y": 3}}}}}},
          {{"op": "relate", "relation": "game::Owes", "source": "$0", "target": "{a}", "data": 7}},
          {{"op": "unrelate", "relation": "game::Owes", "source": "{a}", "target": "{b}"}},
          {{"op": "set_resource", "resource": "Score", "value": 42}}
        ]"#
    ))
    .unwrap();
    let record = world.apply_edits(&edits, &live).unwrap();
    let cy = record.spawned()[0];
    assert_eq!(world.get::<Pos>(a), Some(&Pos { x: 9.0, y: 2.0 }));
    assert_eq!(world.get::<Pos>(b), Some(&Pos { x: 0.0, y: 0.0 }));
    assert_eq!(world.get::<Name>(b), Some(&Name("Bo".into())));
    assert_eq!(world.get::<Name>(a), None);
    assert_eq!(world.get::<Name>(cy), Some(&Name("Cy".into())));
    assert_eq!(world.pair::<Owes>(cy, a), Some(&7));
    assert_eq!(world.pair::<Owes>(a, b), None);
    assert_eq!(world.resource::<Score>(), Some(&Score(42)));

    world.undo_edits(&record).unwrap();
    assert_eq!(world.get::<Pos>(a), Some(&Pos { x: 1.0, y: 2.0 }));
    assert_eq!(world.get::<Pos>(b), Some(&Pos { x: 5.0, y: 6.0 }));
    assert_eq!(world.get::<Name>(b), None);
    assert_eq!(world.get::<Name>(a), Some(&Name("Ada".into())));
    assert!(!world.contains(cy));
    assert_eq!(world.pair::<Owes>(a, b), Some(&3));
    assert_eq!(world.resource::<Score>(), Some(&Score(1)));
}

#[test]
fn a_despawn_comes_back_with_its_components_and_pairs_under_a_new_handle() {
    let (mut world, a, b) = world();
    let edits = parse(&format!(r#"[{{"op": "despawn", "entity": "{b}"}}]"#)).unwrap();
    let record = world.apply_edits(&edits, &live).unwrap();
    assert!(!world.contains(b));
    let back = world.undo_edits(&record).unwrap();
    assert_eq!(back.len(), 1);
    let (old, new) = back[0];
    assert_eq!(old, b);
    assert_eq!(world.get::<Pos>(new), Some(&Pos { x: 5.0, y: 6.0 }));
    assert_eq!(world.pair::<Owes>(a, new), Some(&3));
}

#[test]
fn a_refused_edit_rolls_back_the_ones_before_it() {
    let (mut world, a, b) = world();
    let edits = parse(&format!(
        r#"[
          {{"op": "set_field", "entity": "{a}", "path": "Pos.y", "value": 50}},
          {{"op": "spawn", "components": {{"Name": "Dee"}}}},
          {{"op": "set", "entity": "{b}", "component": "Name", "value": "nope"}}
        ]"#
    ))
    .unwrap();
    let before = world.len();
    match world.apply_edits(&edits, &live) {
        Err(EditError::Refused { index, message }) => {
            assert_eq!(index, 2);
            assert!(message.contains("insert"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(world.get::<Pos>(a), Some(&Pos { x: 1.0, y: 2.0 }));
    assert_eq!(world.len(), before);
    assert!(matches!(
        world.apply_edits(&parse(r#"[{"op": "teleport"}]"#).unwrap(), &live),
        Err(EditError::Bad { index: 0, .. })
    ));
    assert!(matches!(
        world.apply_edits(&parse(r#"{"op": "set"}"#).unwrap(), &live),
        Err(EditError::Bad { .. })
    ));
}

#[test]
fn undo_refuses_when_what_it_touched_changed_since() {
    let (mut world, a, _) = world();
    let edits = parse(&format!(
        r#"[{{"op": "set_field", "entity": "{a}", "path": "Pos.x", "value": 9}}]"#
    ))
    .unwrap();
    let record = world.apply_edits(&edits, &live).unwrap();
    world.get_mut::<Pos>(a).unwrap().x = 11.0;
    match world.undo_edits(&record) {
        Err(EditError::Conflict { message }) => {
            assert_eq!(message, format!("`Pos` on {a}"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(world.get::<Pos>(a), Some(&Pos { x: 11.0, y: 2.0 }));
}

#[test]
fn a_preview_leaves_the_live_world_alone_and_names_its_entities() {
    let (mut world, a, b) = world();
    // A despawn first, so live handles aren't simply 0, 1, 2.
    let gone = world.spawn((Pos { x: 0.0, y: 0.0 },));
    world.despawn(gone);
    let c = world.spawn((Pos { x: 8.0, y: 8.0 },));
    let edits = parse(&format!(
        r#"[
          {{"op": "set_field", "entity": "{c}", "path": "Pos.y", "value": 1}},
          {{"op": "spawn", "components": {{"Name": "Eve"}}}}
        ]"#
    ))
    .unwrap();
    let diff = world.preview_edits(&edits).unwrap();
    assert!(
        diff.contains(&format!(
            r#"{{"entity":"{c}","component":"Pos","fields":[{{"path":"y","from":8,"to":1}}]}}"#
        )),
        "{diff}"
    );
    assert!(diff.contains(r#""spawned":[{"entity":"new "#), "{diff}");
    assert!(diff.contains(r#""components":{"Name":"Eve"}"#), "{diff}");
    assert_eq!(world.get::<Pos>(c), Some(&Pos { x: 8.0, y: 8.0 }));
    assert_eq!(world.len(), 3);
    let _ = (a, b);
}

/// Runs a preview job a piece at a time (one chunk of its scratch copy a call), counting the calls.
fn finish_in_pieces(job: &mut engine_ecs::edit::PreviewJob) -> (Result<String, EditError>, usize) {
    let mut calls = 0;
    loop {
        calls += 1;
        if let Some(done) = job.advance(&mut || false) {
            return (done, calls);
        }
    }
}

/// A world of `walkers` with positions over several chunks, and the two named ones from `world()`.
fn crowd(walkers: u32) -> (World, Entity, Entity) {
    let (mut world, a, b) = world();
    for i in 0..walkers {
        world.spawn((Pos {
            x: i as f32,
            y: 0.0,
        },));
    }
    (world, a, b)
}

#[test]
fn a_preview_built_in_pieces_gives_the_same_diff_as_one_built_whole() {
    // 1,100 under Miri, where 3,000 run past its time limit; either spans more than one chunk.
    let (world, a, b) = crowd(if cfg!(miri) { 1_100 } else { 3_000 });
    let edits = parse(&format!(
        r#"[
          {{"op": "set_field", "entity": "{a}", "path": "Pos.x", "value": 4}},
          {{"op": "despawn", "entity": "{b}"}},
          {{"op": "spawn", "components": {{"Name": "Eve"}}}}
        ]"#
    ))
    .unwrap();
    let whole = world.preview_edits(&edits).unwrap();
    let mut job = world.start_preview(&edits).unwrap();
    let (pieces, calls) = finish_in_pieces(&mut job);
    assert_eq!(pieces.unwrap(), whole);
    assert!(
        calls > 2,
        "3,000 walkers take several chunks: {calls} calls"
    );
    // Asked again once done, it has nothing more to give.
    assert!(job.advance(&mut || true).is_none());
}

#[test]
fn a_preview_answers_for_the_world_as_it_was_when_asked() {
    let (mut world, a, b) = crowd(500);
    world.give_stable_id(a);
    let stable = world.stable_id(a).unwrap();
    let edits = parse(&format!(
        r#"[
          {{"op": "set_field", "entity": "{b}", "path": "Pos.y", "value": 7}},
          {{"op": "set_field", "entity": "{:032x}", "path": "Pos.x", "value": 3}}
        ]"#,
        stable.0
    ))
    .unwrap();
    let asked = world.preview_edits(&edits).unwrap();
    let mut job = world.start_preview(&edits).unwrap();
    // The live world moves on while the preview is built: b is gone and a has moved.
    job.advance(&mut || false);
    world.despawn(b);
    world.get_mut::<Pos>(a).unwrap().x = 99.0;
    let (later, _) = finish_in_pieces(&mut job);
    assert_eq!(later.unwrap(), asked);
}
