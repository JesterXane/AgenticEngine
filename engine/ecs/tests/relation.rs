//! The relation index: pairs with data, many-to-many, non-fragmenting (`docs/design/ecs.md`,
//! "Relationships and hierarchies"; `DECISIONS.md`, "ECS Phase 2 plan", step 7, and "ECS relation
//! index, step 7").

use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::dsl::{DslError, DslQuery};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState, With, Without};
use engine_ecs::relation::{Pairs, Relation};
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Name(&'static str);
impl Component for Name {}

/// How much one likes another.
struct Likes;
impl Relation for Likes {
    type Data = f32;
}

/// No data.
struct Knows;
impl Relation for Knows {
    type Data = ();
}

fn people(world: &mut World) -> (Entity, Entity, Entity) {
    (
        world.spawn((Name("ada"),)),
        world.spawn((Name("bo"),)),
        world.spawn((Name("cy"),)),
    )
}

#[test]
fn pairs_keep_the_order_they_were_made_in_and_carry_data() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.relate::<Likes>(ada, cy, 0.5);
    world.relate::<Likes>(ada, bo, 0.8);
    world.relate::<Likes>(bo, cy, 0.1);
    let targets: Vec<(Entity, f32)> = world.targets::<Likes>(ada).map(|(e, d)| (e, *d)).collect();
    assert_eq!(targets, [(cy, 0.5), (bo, 0.8)]);
    assert_eq!(world.sources::<Likes>(cy).collect::<Vec<_>>(), [ada, bo]);
    assert_eq!(world.pair::<Likes>(ada, bo), Some(&0.8));

    world.relate::<Likes>(ada, cy, 0.9);
    assert_eq!(
        world.pair::<Likes>(ada, cy),
        Some(&0.9),
        "relating again replaces the data"
    );
    assert_eq!(world.targets::<Likes>(ada).count(), 2);

    assert_eq!(world.unrelate::<Likes>(ada, cy), Some(0.9));
    assert_eq!(world.sources::<Likes>(cy).collect::<Vec<_>>(), [bo]);
    assert_eq!(world.unrelate::<Likes>(ada, cy), None);
}

#[test]
fn relations_are_separate_and_a_pair_never_moves_an_entity() {
    let mut world = World::new();
    let (ada, bo, _) = people(&mut world);
    let before = world.location(ada);
    world.relate::<Knows>(ada, bo, ());
    world.relate::<Likes>(ada, bo, 1.0);
    assert_eq!(world.location(ada), before);
    assert!(world.has_pair::<Knows>(ada, bo));
    assert!(!world.has_pair::<Knows>(bo, ada), "a pair has a direction");
    world.unrelate::<Knows>(ada, bo);
    assert!(world.has_pair::<Likes>(ada, bo));
}

#[test]
fn a_pairs_term_gives_a_rows_targets_and_skips_rows_with_none() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.relate::<Likes>(ada, bo, 0.8);
    world.relate::<Likes>(ada, cy, 0.2);
    world.relate::<Likes>(cy, ada, 0.4);
    let mut query = QueryState::<(&Name, Pairs<Likes>)>::new(&mut world);
    let mut seen = Vec::new();
    query.for_each(&mut world, |(name, pairs)| {
        let targets: Vec<(Entity, f32)> = pairs.iter().map(|(e, d)| (*e, *d)).collect();
        seen.push((name.0, targets));
    });
    assert_eq!(
        seen,
        [
            ("ada", vec![(bo, 0.8), (cy, 0.2)]),
            ("cy", vec![(ada, 0.4)])
        ]
    );

    let mut optional = QueryState::<(&Name, Option<Pairs<Likes>>)>::new(&mut world);
    let mut count = 0;
    optional.for_each(&mut world, |_| count += 1);
    assert_eq!(count, 3);
}

#[test]
fn with_and_without_filter_on_any_pair() {
    let mut world = World::new();
    let (ada, bo, _) = people(&mut world);
    world.relate::<Likes>(ada, bo, 1.0);
    let mut with = QueryState::<&Name, With<Pairs<Likes>>>::new(&mut world);
    let mut found = Vec::new();
    with.for_each(&mut world, |name| found.push(name.0));
    assert_eq!(found, ["ada"]);
    let mut without = QueryState::<&Name, Without<Pairs<Likes>>>::new(&mut world);
    found.clear();
    without.for_each(&mut world, |name| found.push(name.0));
    assert_eq!(found, ["bo", "cy"]);
}

#[derive(Debug, Default)]
struct Fans(Vec<&'static str>);

#[derive(Debug)]
struct Star(Entity);

fn fans_of_the_star(
    mut q: Query<&Name>,
    star: engine_ecs::schedule::Res<Star>,
    mut fans: ResMut<Fans>,
) {
    fans.0.clear();
    q.with_target::<Likes>(star.0)
        .for_each(|name| fans.0.push(name.0));
}

#[test]
fn a_query_visits_the_sources_of_one_target() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.insert_resource(Fans::default());
    world.insert_resource(Star(bo));
    world.relate::<Likes>(cy, bo, 1.0);
    world.relate::<Likes>(ada, bo, 1.0);
    world.relate::<Likes>(ada, cy, 1.0);
    let mut schedule = Schedule::new();
    schedule.add(fans_of_the_star);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Fans>().unwrap().0, ["cy", "ada"]);
}

#[test]
fn despawning_removes_every_pair_the_entity_is_in() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.relate::<Likes>(ada, bo, 1.0);
    world.relate::<Likes>(bo, cy, 1.0);
    world.relate::<Knows>(cy, bo, ());
    world.despawn(bo);
    assert_eq!(world.targets::<Likes>(ada).count(), 0);
    assert_eq!(world.sources::<Likes>(cy).count(), 0);
    assert_eq!(world.targets::<Knows>(cy).count(), 0);
}

fn befriend(mut commands: Commands, mut q: Query<Entity, With<Name>>) {
    let mut all = Vec::new();
    q.for_each(|entity| all.push(entity));
    commands.relate::<Likes>(all[0], all[1], 0.3);
    commands.unrelate::<Knows>(all[0], all[2]);
}

#[test]
fn commands_relate_and_unrelate_when_they_apply() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.relate::<Knows>(ada, cy, ());
    let mut schedule = Schedule::new();
    schedule.add(befriend);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.pair::<Likes>(ada, bo), Some(&0.3));
    assert!(!world.has_pair::<Knows>(ada, cy));
}

#[test]
fn an_entity_prints_as_index_and_generation() {
    let mut world = World::new();
    let ada = world.spawn((Name("ada"),));
    assert_eq!(
        ada.to_string(),
        format!("{}v{}", ada.index(), ada.generation())
    );
}

#[test]
fn the_query_language_names_pairs_with_wildcards_and_entity_ids() {
    let mut world = World::new();
    let (ada, bo, cy) = people(&mut world);
    world.relate::<Likes>(ada, bo, 1.0);
    world.relate::<Knows>(cy, bo, ());
    world.relate::<Likes>(cy, ada, 1.0);

    let any = DslQuery::parse(&world, "Name, (Likes, *)").unwrap();
    assert_eq!(any.entities(&world), [ada, cy]);
    let typed = QueryState::<&Name, With<Pairs<Likes>>>::new(&mut world);
    assert_eq!(any.plan(), typed.plan());

    let to_bo = DslQuery::parse(&world, &format!("(*, {bo})")).unwrap();
    assert_eq!(to_bo.entities(&world), [ada, cy]);
    let likes_bo = DslQuery::parse(&world, &format!("Name, (Likes, {bo})")).unwrap();
    assert_eq!(likes_bo.entities(&world), [ada]);
    let lonely = DslQuery::parse(&world, "Name, !(Likes, *)").unwrap();
    assert_eq!(lonely.entities(&world), [bo]);
}

#[test]
fn the_query_language_refuses_unknown_relations_and_bad_ids() {
    let mut world = World::new();
    let (ada, bo, _) = people(&mut world);
    world.relate::<Likes>(ada, bo, 1.0);
    assert!(matches!(
        DslQuery::parse(&world, "(Hates, *)"),
        Err(DslError::UnknownRelation { .. })
    ));
    assert!(matches!(
        DslQuery::parse(&world, "(Likes, bob)"),
        Err(DslError::BadEntity { .. })
    ));
}
