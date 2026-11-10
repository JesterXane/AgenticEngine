//! Fragmenting relations, `ChildOf` and traversal (`docs/design/ecs.md`, "Relationships and
//! hierarchies"; `DECISIONS.md`, "ECS Phase 2 plan", step 9, and "ECS fragmenting relations, ChildOf
//! and traversal, step 9").

use engine_ecs::component::Component;
use engine_ecs::dsl::{DslError, DslQuery};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState, With, Without};
use engine_ecs::relation::{ChildOf, Cleanup, Pairs, Relation, Up};
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Name(&'static str);
impl Component for Name {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Color(u32);
impl Component for Color {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Ship;
impl Component for Ship {}

/// Fragmenting, with the default cleanup: a target's despawn just removes the pairs.
struct DockedAt;
impl Relation for DockedAt {
    type Data = ();
    const FRAGMENTING: bool = true;
    const CLEANUP: Cleanup = Cleanup::RemovePair;
}

fn archetype(world: &World, e: Entity) -> u32 {
    world.location(e).unwrap().archetype()
}

#[test]
fn childof_puts_each_parents_children_in_an_archetype_of_their_own() {
    let mut world = World::new();
    let ship = world.spawn((Name("ship"),));
    let boat = world.spawn((Name("boat"),));
    let deck = world.spawn((Name("deck"),));
    let hold = world.spawn((Name("hold"),));
    let oar = world.spawn((Name("oar"),));
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(hold, ship, ());
    world.relate::<ChildOf>(oar, boat, ());
    assert_eq!(archetype(&world, deck), archetype(&world, hold));
    assert_ne!(archetype(&world, deck), archetype(&world, oar));
    assert_eq!(world.parent(deck), Some(ship));
    assert_eq!(world.children(ship), [deck, hold]);

    // Exclusive: a new parent replaces the old, moving the row.
    world.relate::<ChildOf>(hold, boat, ());
    assert_eq!(world.parent(hold), Some(boat));
    assert_eq!(archetype(&world, hold), archetype(&world, oar));
    world.unrelate::<ChildOf>(hold, boat);
    assert_eq!(
        archetype(&world, hold),
        archetype(&world, ship),
        "back with the roots"
    );
}

#[test]
fn childof_despawns_children_and_refuses_cycles() {
    let mut world = World::new();
    let ship = world.spawn((Name("ship"),));
    let deck = world.spawn((Name("deck"),));
    let plank = world.spawn((Name("plank"),));
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(plank, deck, ());
    assert!(world.try_relate::<ChildOf>(ship, plank, ()).is_err());
    world.despawn(ship);
    assert!(!world.contains(deck));
    assert!(!world.contains(plank));
}

#[test]
fn a_fragmenting_pair_leaves_its_sources_archetype_when_the_target_goes() {
    let mut world = World::new();
    let dock = world.spawn((Name("dock"),));
    let boat = world.spawn((Name("boat"),));
    let base = archetype(&world, boat);
    world.relate::<DockedAt>(boat, dock, ());
    assert_ne!(archetype(&world, boat), base);
    world.despawn(dock);
    assert!(world.contains(boat));
    assert_eq!(archetype(&world, boat), base);
}

#[test]
fn up_reads_the_entity_first_then_each_ancestor() {
    let mut world = World::new();
    let fleet = world.spawn((Name("fleet"), Color(1)));
    let ship = world.spawn((Name("ship"),));
    let deck = world.spawn((Name("deck"),));
    let flag = world.spawn((Name("flag"), Color(9)));
    let loose = world.spawn((Name("loose"),));
    world.relate::<ChildOf>(ship, fleet, ());
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(flag, deck, ());

    let mut query = QueryState::<(&Name, Up<ChildOf, &Color>)>::new(&mut world);
    let mut found = Vec::new();
    query.for_each(&mut world, |(name, color)| found.push((name.0, color.0)));
    found.sort();
    assert_eq!(
        found,
        [("deck", 1), ("flag", 9), ("fleet", 1), ("ship", 1)],
        "an override wins; a row with none up its chain is skipped"
    );
    let _ = loose;

    let mut optional = QueryState::<(&Name, Option<Up<ChildOf, &Color>>)>::new(&mut world);
    let mut count = 0;
    optional.for_each(&mut world, |_| count += 1);
    assert_eq!(count, 5);
}

#[test]
#[should_panic(expected = "Color")]
fn up_counts_as_a_read_of_its_component() {
    let mut world = World::new();
    let _ = QueryState::<(&mut Color, Up<ChildOf, &Color>)>::new(&mut world);
}

#[test]
fn cascade_visits_each_parent_before_its_children() {
    let mut world = World::new();
    // Spawned children first, so chunk order would put them before their parents.
    let leaf = world.spawn((Name("leaf"),));
    let branch = world.spawn((Name("branch"),));
    let root = world.spawn((Name("root"),));
    let other = world.spawn((Name("other"),));
    world.relate::<ChildOf>(branch, root, ());
    world.relate::<ChildOf>(leaf, branch, ());
    let mut query = QueryState::<&Name>::new(&mut world);
    let mut order = Vec::new();
    query.for_each_cascade::<ChildOf>(&mut world, |name| order.push(name.0));
    assert_eq!(order, ["root", "other", "branch", "leaf"]);
    let _ = other;
}

#[test]
fn the_query_language_finds_a_fragmenting_targets_sources() {
    let mut world = World::new();
    let ship = world.spawn((Name("ship"),));
    let deck = world.spawn((Name("deck"),));
    let boat = world.spawn((Name("boat"),));
    let oar = world.spawn((Name("oar"),));
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(oar, boat, ());
    let on_ship = DslQuery::parse(&world, &format!("Name, (ChildOf, {ship})")).unwrap();
    assert_eq!(on_ship.entities(&world), [deck]);
}

#[test]
fn a_variable_joins_a_pairs_target_to_conditions_on_it() {
    let mut world = World::new();
    let ship = world.spawn((Name("ship"), Ship));
    let crate_box = world.spawn((Name("crate"),));
    let deck = world.spawn((Name("deck"),));
    let lid = world.spawn((Name("lid"),));
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(lid, crate_box, ());
    let aboard = DslQuery::parse(&world, "Name, (ChildOf, $p), $p: Ship").unwrap();
    assert_eq!(aboard.entities(&world), [deck]);
    assert!(matches!(
        DslQuery::parse(&world, "Name, $q: Ship"),
        Err(DslError::UnboundVariable { .. })
    ));
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Flagship;
impl Component for Flagship {}

fn paint_others(_: Query<&mut Color, Without<Flagship>>) {}
fn read_flagships_up(_: Query<(&Name, Up<ChildOf, &Color>), With<Flagship>>) {}
fn read_flagships_own(_: Query<(&Name, &Color), With<Flagship>>) {}

#[test]
fn up_meets_a_writer_its_archetypes_alone_would_keep_apart() {
    // Own reads are apart from the writer by signature; Up reads an ancestor in any archetype.
    let mut world = World::new();
    let mut apart = Schedule::new();
    apart.add(paint_others);
    apart.add(read_flagships_own);
    assert!(apart.build(&mut world).is_ok());
    let mut clash = Schedule::new();
    clash.add(paint_others);
    clash.add(read_flagships_up);
    let errors = clash.build(&mut world).unwrap_err();
    assert!(errors[0].to_string().contains("Color"), "{}", errors[0]);
}

#[derive(Debug, Default)]
struct Order(Vec<&'static str>);

fn record_cascade(mut q: Query<&Name>, mut order: ResMut<Order>) {
    q.for_each_cascade::<ChildOf>(|name| order.0.push(name.0));
}

#[test]
fn a_system_can_cascade() {
    let mut world = World::new();
    let leaf = world.spawn((Name("leaf"),));
    let root = world.spawn((Name("root"),));
    world.relate::<ChildOf>(leaf, root, ());
    world.insert_resource(Order::default());
    let mut schedule = Schedule::new();
    schedule.add(record_cascade);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Order>().unwrap().0, ["root", "leaf"]);
}

/// A relation that allows cycles.
struct Follows;
impl Relation for Follows {
    type Data = ();
}

#[test]
fn up_and_cascade_end_on_a_cycle() {
    let mut world = World::new();
    let a = world.spawn((Name("a"),));
    let b = world.spawn((Name("b"),));
    world.relate::<Follows>(a, b, ());
    world.relate::<Follows>(b, a, ());
    let mut up = QueryState::<(&Name, Up<Follows, &Color>)>::new(&mut world);
    let mut found = 0;
    up.for_each(&mut world, |_| found += 1);
    assert_eq!(found, 0);
    let mut names = QueryState::<&Name>::new(&mut world);
    let mut order = Vec::new();
    names.for_each_cascade::<Follows>(&mut world, |name| order.push(name.0));
    assert_eq!(order, ["a", "b"], "both are as deep, so chunk order holds");
}

/// Symmetric and fragmenting.
struct Linked;
impl Relation for Linked {
    type Data = ();
    const SYMMETRIC: bool = true;
    const FRAGMENTING: bool = true;
    fn reverse(_: &()) {}
}

#[test]
fn a_symmetric_fragmenting_pair_marks_both_sides_and_unmarks_both() {
    let mut world = World::new();
    let a = world.spawn((Name("a"),));
    let b = world.spawn((Name("b"),));
    let base = archetype(&world, a);
    world.relate::<Linked>(a, b, ());
    assert_ne!(archetype(&world, a), base);
    assert_ne!(archetype(&world, b), base);
    world.unrelate::<Linked>(b, a);
    assert_eq!(archetype(&world, a), base);
    assert_eq!(archetype(&world, b), base);
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sunk;
impl Component for Sunk {}

struct Escorts;
impl Relation for Escorts {
    type Data = ();
}

#[test]
fn a_variables_target_must_meet_every_pair_and_condition() {
    let mut world = World::new();
    let wreck = world.spawn((Name("wreck"), Ship, Sunk));
    let ship = world.spawn((Name("ship"), Ship));
    let deck = world.spawn((Name("deck"),));
    let raft = world.spawn((Name("raft"),));
    let skiff = world.spawn((Name("skiff"),));
    world.relate::<ChildOf>(deck, ship, ());
    world.relate::<ChildOf>(raft, wreck, ());
    world.relate::<ChildOf>(skiff, ship, ());
    world.relate::<Escorts>(skiff, ship, ());
    world.relate::<Escorts>(deck, wreck, ());

    let afloat = DslQuery::parse(&world, "Name, (ChildOf, $p), $p: Ship, $p: !Sunk").unwrap();
    assert_eq!(afloat.entities(&world), [deck, skiff]);
    let escorting_parent = DslQuery::parse(&world, "Name, (ChildOf, $p), (Escorts, $p)").unwrap();
    assert_eq!(
        escorting_parent.entities(&world),
        [skiff],
        "one target for both"
    );
    assert!(
        afloat
            .describe(&world)
            .contains("$p is a target with Ship, !Sunk")
    );

    for bad in [
        "Name, !(ChildOf, $p)",
        "Name, (ChildOf, $p), $p: mut Ship",
        "Name, $1: Ship",
    ] {
        assert!(
            matches!(DslQuery::parse(&world, bad), Err(DslError::BadTerm { .. })),
            "{bad}"
        );
    }
}

/// Fragmenting and dataless: a visit takes each chunk's targets once.
struct Tagged;
impl Relation for Tagged {
    type Data = ();
    const FRAGMENTING: bool = true;
}

#[test]
fn a_fragmenting_dataless_visit_shares_each_chunks_targets() {
    let mut world = World::new();
    let red = world.spawn((Name("red"),));
    let blue = world.spawn((Name("blue"),));
    let a = world.spawn((Name("a"),));
    let b = world.spawn((Name("b"),));
    world.relate::<Tagged>(a, red, ());
    world.relate::<Tagged>(a, blue, ());
    world.relate::<Tagged>(b, blue, ());
    world.relate::<Tagged>(b, red, ());
    assert_eq!(
        archetype(&world, a),
        archetype(&world, b),
        "the same targets, one archetype"
    );

    let mut query = QueryState::<(Entity, Pairs<Tagged>)>::new(&mut world);
    let visit = |world: &mut World, query: &mut QueryState<(Entity, Pairs<Tagged>)>| {
        let mut seen = Vec::new();
        query.for_each(world, |(e, pairs)| {
            seen.push((e, pairs.iter().map(|(t, ())| *t).collect::<Vec<_>>()));
        });
        seen
    };
    // Both rows get the chunk's first row's list, in the order it made its pairs.
    assert_eq!(
        visit(&mut world, &mut query),
        [(a, vec![red, blue]), (b, vec![red, blue])]
    );
    let own: Vec<Entity> = world.targets::<Tagged>(b).map(|(t, _)| t).collect();
    assert_eq!(own, [blue, red], "targets keeps each source's own order");

    world.unrelate::<Tagged>(b, red);
    let mut seen = visit(&mut world, &mut query);
    seen.sort();
    assert_eq!(seen, [(a, vec![red, blue]), (b, vec![blue])]);
}

#[test]
fn a_chunk_gives_its_shared_targets_for_a_fragmenting_dataless_relation() {
    let mut world = World::new();
    let red = world.spawn((Name("red"),));
    let blue = world.spawn((Name("blue"),));
    let a = world.spawn((Name("a"),));
    let b = world.spawn((Name("b"),));
    for source in [a, b] {
        world.relate::<Tagged>(source, red, ());
        world.relate::<Tagged>(source, blue, ());
        world.relate::<Follows>(source, red, ());
    }
    let mut query = QueryState::<Entity, With<Pairs<Tagged>>>::new(&mut world);
    let mut seen = Vec::new();
    query.for_each_chunk(&mut world, |chunk| {
        let shared: Option<Vec<Entity>> = chunk
            .pairs::<Tagged>()
            .map(|pairs| pairs.iter().map(|(t, ())| *t).collect());
        seen.push((
            chunk.entities().to_vec(),
            shared,
            chunk.pairs::<Follows>().is_none(),
        ));
    });
    // `With<Pairs<_>>` filters rows, so the targets' own chunk is visited too, with no shared targets.
    assert_eq!(
        seen,
        [
            (vec![red, blue], Some(vec![]), true),
            (vec![a, b], Some(vec![red, blue]), true)
        ],
        "none where rows can differ"
    );
}
