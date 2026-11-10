//! The query DSL (`docs/design/ecs.md`, G7; `DECISIONS.md`, "ECS query DSL in Phase 1"): text that
//! compiles to the same plan a typed query does, returning entities and counts.

use engine_ecs::bundle::{ConstShared, PerChunk, Shared};
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::dsl::{DslError, DslQuery};
use engine_ecs::entity::Entity;
use engine_ecs::query::{Disabled, Has, QueryState, With, Without};
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Velocity(f64);
impl Component for Velocity {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Stunned;
impl Component for Stunned {
    const ENABLEABLE: bool = true;
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Burning(u32);
impl Component for Burning {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds(u32);
impl ChunkComponent for Bounds {}

mod other {
    use engine_ecs::component::Component;

    /// Shares its short name with the outer `Position`.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Position(pub f64);
    impl Component for Position {}
}

fn sorted(mut entities: Vec<Entity>) -> Vec<Entity> {
    entities.sort();
    entities
}

/// A world where every term has something to tell apart.
fn sample() -> (World, [Entity; 5]) {
    let mut world = World::new();
    let moving = world.spawn((Position(1.0), Velocity(1.0)));
    let frozen = world.spawn((Position(2.0), Velocity(2.0), Frozen));
    let still = world.spawn(Position(3.0));
    let stunned = world.spawn((Position(4.0), Velocity(4.0), Stunned));
    let recovered = world.spawn((Position(5.0), Velocity(5.0), Stunned, Burning(1)));
    world.set_enabled::<Stunned>(recovered, false);
    (world, [moving, frozen, still, stunned, recovered])
}

#[test]
fn the_plans_example_finds_what_the_typed_query_does() {
    let (mut world, [moving, _, _, stunned, recovered]) = sample();
    let query = DslQuery::parse(&world, "Position, Velocity, !Frozen").unwrap();
    assert_eq!(
        sorted(query.entities(&world)),
        sorted(vec![moving, stunned, recovered])
    );
    assert_eq!(query.count(&world), 3);

    let mut typed = Vec::new();
    let mut state =
        QueryState::<Entity, (With<Position>, With<Velocity>, Without<Frozen>)>::new(&mut world);
    state.for_each(&mut world, |e| typed.push(e));
    assert_eq!(sorted(typed), sorted(query.entities(&world)));
}

#[test]
fn text_and_types_compile_to_one_plan() {
    let (mut world, _) = sample();
    let plan = |world: &World, text: &str| DslQuery::parse(world, text).unwrap().plan().clone();

    let typed = QueryState::<(&Position, &Velocity), Without<Frozen>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "Position, Velocity, !Frozen"));

    let typed = QueryState::<(&mut Position, &Velocity)>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "mut Position, Velocity"));

    let typed = QueryState::<(&Position, Option<&Velocity>)>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "Position, ?Velocity"));

    let typed = QueryState::<(&Position, Option<&mut Velocity>)>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "Position, ?mut Velocity"));

    let typed = QueryState::<Entity, With<Frozen>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "with Frozen"));

    let typed = QueryState::<Entity, With<Stunned>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "with Stunned"));

    let typed = QueryState::<Entity, Without<Stunned>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "!Stunned"));

    let typed = QueryState::<Entity, Disabled<Stunned>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "off Stunned"));

    let typed = QueryState::<&Burning>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "Burning"));

    let typed = QueryState::<Entity, Without<Burning>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "!Burning"));

    let typed = QueryState::<Has<Burning>>::new(&mut world);
    assert_eq!(*typed.plan(), plan(&world, "?Burning"));
}

#[test]
fn term_order_does_not_change_the_plan() {
    let (world, _) = sample();
    let a = DslQuery::parse(&world, "Position, Velocity, !Frozen").unwrap();
    let b = DslQuery::parse(&world, "!Frozen, Velocity, Position").unwrap();
    assert_eq!(a.plan(), b.plan());
}

#[test]
fn optional_terms_require_nothing() {
    let (world, [moving, frozen, still, stunned, recovered]) = sample();
    let query = DslQuery::parse(&world, "Position, ?Velocity").unwrap();
    assert_eq!(
        sorted(query.entities(&world)),
        sorted(vec![moving, frozen, still, stunned, recovered])
    );
}

#[test]
fn enable_bits_count_as_absence() {
    let (world, [moving, frozen, still, stunned, recovered]) = sample();
    let on = DslQuery::parse(&world, "Stunned").unwrap();
    assert_eq!(on.entities(&world), [stunned]);
    let with = DslQuery::parse(&world, "with Stunned").unwrap();
    assert_eq!(with.entities(&world), [stunned]);
    let off = DslQuery::parse(&world, "off Stunned").unwrap();
    assert_eq!(off.entities(&world), [recovered]);
    let not = DslQuery::parse(&world, "Position, !Stunned").unwrap();
    assert_eq!(
        sorted(not.entities(&world)),
        sorted(vec![moving, frozen, still, recovered])
    );
}

#[test]
fn sparse_terms_are_tested_row_by_row() {
    let (world, [moving, frozen, still, stunned, recovered]) = sample();
    let have = DslQuery::parse(&world, "Burning").unwrap();
    assert_eq!(have.entities(&world), [recovered]);
    let lack = DslQuery::parse(&world, "Position, !Burning").unwrap();
    assert_eq!(
        sorted(lack.entities(&world)),
        sorted(vec![moving, frozen, still, stunned])
    );
}

#[test]
fn shared_kinds_are_named_with_their_kind() {
    let mut world = World::new();
    let a = world.spawn((Position(1.0), Shared::new(Team(1))));
    let b = world.spawn((Position(2.0), ConstShared::new(Team(2))));
    let c = world.spawn((Position(3.0), PerChunk::<Bounds>::new()));

    let find = |text: &str| DslQuery::parse(&world, text).unwrap().entities(&world);
    assert_eq!(find("Shared<Team>"), [a]);
    assert_eq!(find("ConstShared<Team>"), [b]);
    assert_eq!(find("PerChunk<Bounds>"), [c]);
    assert_eq!(
        DslQuery::parse(&world, "Team").unwrap_err(),
        DslError::UnknownComponent {
            name: "Team".into(),
            column: 1
        }
    );
}

#[test]
fn a_query_sees_archetypes_made_after_it() {
    let mut world = World::new();
    world.register::<Position>().unwrap();
    let query = DslQuery::parse(&world, "Position").unwrap();
    assert_eq!(query.count(&world), 0);
    world.spawn(Position(1.0));
    world.spawn((Position(1.0), Velocity(1.0)));
    assert_eq!(query.count(&world), 2);
}

#[test]
fn empty_chunks_and_despawned_rows_are_not_counted() {
    let mut world = World::new();
    let a = world.spawn(Position(1.0));
    let b = world.spawn(Position(2.0));
    world.despawn(a);
    let query = DslQuery::parse(&world, "Position").unwrap();
    assert_eq!(query.entities(&world), [b]);
    world.despawn(b);
    assert_eq!(query.count(&world), 0);
}

#[test]
fn a_query_can_only_be_used_on_its_own_world() {
    let (world, _) = sample();
    let mut second = World::new();
    second.spawn(Position(1.0));
    let query = DslQuery::parse(&world, "Position").unwrap();
    assert_eq!(
        query.try_count(&second).unwrap_err(),
        DslError::AnotherWorld
    );
}

#[test]
fn an_unknown_name_says_which_and_where() {
    let (world, _) = sample();
    let error = DslQuery::parse(&world, "Position, Veloctiy").unwrap_err();
    assert_eq!(
        error,
        DslError::UnknownComponent {
            name: "Veloctiy".into(),
            column: 11
        }
    );
    let message = error.to_string();
    assert!(message.contains("Veloctiy"), "{message}");
    assert!(message.contains("column 11"), "{message}");
}

#[test]
fn two_types_with_one_short_name_say_so_and_full_paths_settle_it() {
    let (mut world, _) = sample();
    world.register::<other::Position>().unwrap();
    world.spawn(other::Position(9.0));

    let error = DslQuery::parse(&world, "Position").unwrap_err();
    let DslError::AmbiguousName { name, paths, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(name, "Position");
    assert_eq!(paths.len(), 2);
    let message = error.to_string();
    assert!(message.contains("other::Position"), "{message}");

    let path = std::any::type_name::<other::Position>();
    let query = DslQuery::parse(&world, path).unwrap();
    assert_eq!(query.count(&world), 1);
}

#[test]
fn bad_text_gets_a_clear_error() {
    let (world, _) = sample();
    let error = |text: &str| DslQuery::parse(&world, text).unwrap_err();
    assert!(matches!(error(""), DslError::Empty));
    assert!(matches!(error("   "), DslError::Empty));
    assert!(matches!(
        error("Position,"),
        DslError::EmptyTerm { column: 10 }
    ));
    assert!(matches!(
        error(",Position"),
        DslError::EmptyTerm { column: 1 }
    ));
    assert!(matches!(
        error("Position,,Velocity"),
        DslError::EmptyTerm { column: 10 }
    ));
    assert!(matches!(error("!"), DslError::EmptyTerm { column: 2 }));
    assert!(matches!(error("mut"), DslError::EmptyTerm { .. }));
    assert!(matches!(
        error("Position Velocity"),
        DslError::BadTerm { .. }
    ));
    assert!(matches!(error("!mut Position"), DslError::BadTerm { .. }));
}

#[test]
fn terms_from_later_phases_say_when_they_arrive() {
    let (world, _) = sample();
    // Pairs arrived with step 7's relation index (`tests/relation.rs`), and variables with step 9
    // (`tests/hierarchy.rs`): a condition on a variable no pair binds is refused, naming it.
    for (text, column) in [
        ("$parent: Position", 1),
        ("Position, $parent: Position", 11),
    ] {
        let error = DslQuery::parse(&world, text).unwrap_err();
        assert_eq!(
            error,
            DslError::UnboundVariable {
                name: "parent".to_owned(),
                column
            },
            "{text}"
        );
        assert!(error.to_string().contains("$parent"), "{error}");
    }
    // These arrived with Phase 2's change ticks; `tests/change.rs` checks what they mean.
    for text in ["added Position", "changed Position"] {
        assert!(DslQuery::parse(&world, text).is_ok(), "{text}");
    }
}

#[test]
fn a_write_beside_another_use_of_its_component_is_refused() {
    let (world, _) = sample();
    for text in [
        "mut Position, Position",
        "mut Position, mut Position",
        "mut Position, ?Position",
    ] {
        let error = DslQuery::parse(&world, text).unwrap_err();
        assert!(matches!(error, DslError::Aliased { .. }), "{text}: {error}");
        assert!(error.to_string().contains("Position"), "{error}");
    }
    assert!(DslQuery::parse(&world, "Position, Position").is_ok());
}

#[test]
fn a_query_that_can_never_match_is_refused() {
    let (world, _) = sample();
    for text in [
        "Position, !Position",
        "with Stunned, !Stunned",
        "Stunned, off Stunned",
    ] {
        let error = DslQuery::parse(&world, text).unwrap_err();
        assert!(
            matches!(error, DslError::Contradiction { .. }),
            "{text}: {error}"
        );
    }
}

#[test]
fn off_needs_an_enableable_component() {
    let (world, _) = sample();
    let error = DslQuery::parse(&world, "off Position").unwrap_err();
    assert!(matches!(error, DslError::NotEnableable { .. }), "{error}");
}

#[test]
fn a_plan_can_be_read_back_as_names() {
    let (world, _) = sample();
    let query = DslQuery::parse(&world, "mut Position, Velocity, !Frozen").unwrap();
    let text = query.describe(&world);
    assert!(text.contains("writes Position"), "{text}");
    assert!(text.contains("reads Velocity"), "{text}");
    assert!(text.contains("excludes Frozen"), "{text}");
}

#[test]
fn whitespace_is_free() {
    let (world, _) = sample();
    let a = DslQuery::parse(&world, "Position,Velocity,!Frozen").unwrap();
    let b = DslQuery::parse(&world, "  Position ,\n\tVelocity , ! Frozen ").unwrap();
    assert_eq!(a.plan(), b.plan());
}

#[test]
fn parsing_changes_nothing_in_the_world() {
    let (world, _) = sample();
    let archetypes = world.archetype_count();
    DslQuery::parse(&world, "Position, Velocity, !Frozen, ?Burning").unwrap();
    assert_eq!(world.archetype_count(), archetypes);
    assert!(DslQuery::parse(&world, "NeverRegistered").is_err());
}
