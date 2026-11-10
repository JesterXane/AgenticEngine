//! Typed queries (`docs/design/ecs.md`, "Queries and iteration"; `DECISIONS.md`, "ECS Phase 1 plan",
//! step 1): cached archetype lists, filters, sparse joins and chunk access.

use engine_ecs::bundle::{ConstShared, PerChunk};
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::query::{ChunkMut, ChunkRef, Disabled, Has, QueryState, With, Without};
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
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Frozen;
impl Component for Frozen {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shield(u32);
impl Component for Shield {
    const ENABLEABLE: bool = true;
}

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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Poison(u32);
impl Component for Poison {
    const STORAGE: Storage = Storage::Sparse;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds(u32);
impl ChunkComponent for Bounds {}

#[test]
fn a_query_visits_every_row_with_its_components() {
    let mut world = World::new();
    let a = world.spawn((Position(1.0), Velocity(10.0)));
    let b = world.spawn((Position(2.0), Velocity(20.0), Health(1)));
    let c = world.spawn(Position(3.0));

    let mut query = QueryState::<(&mut Position, &Velocity)>::new(&mut world);
    query.for_each(&mut world, |(position, velocity)| position.0 += velocity.0);

    assert_eq!(world.get::<Position>(a), Some(&Position(11.0)));
    assert_eq!(world.get::<Position>(b), Some(&Position(22.0)));
    assert_eq!(world.get::<Position>(c), Some(&Position(3.0)));
}

#[test]
fn the_plans_example_runs_chunk_by_chunk() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..3000)
        .map(|i| world.spawn((Position(f64::from(i)), Velocity(1.0))))
        .collect();

    let mut query = QueryState::<(&mut Position, &Velocity), Without<Frozen>>::new(&mut world);
    let mut chunks = 0;
    query.for_each_chunk(&mut world, |mut chunk| {
        chunks += 1;
        for (position, velocity) in chunk.iter_mut() {
            position.0 += velocity.0 * 2.0;
        }
    });
    assert!(chunks > 1, "{chunks}");
    for (i, e) in made.iter().enumerate() {
        assert_eq!(world.get::<Position>(*e), Some(&Position(i as f64 + 2.0)));
    }
}

#[test]
fn a_query_can_name_the_entity() {
    let mut world = World::new();
    let a = world.spawn(Health(1));
    let b = world.spawn(Health(2));
    let mut seen = Vec::new();
    let mut query = QueryState::<(Entity, &Health)>::new(&mut world);
    query.for_each(&mut world, |(entity, health)| seen.push((entity, health.0)));
    assert_eq!(seen, [(a, 1), (b, 2)]);
}

#[test]
fn a_single_term_needs_no_tuple() {
    let mut world = World::new();
    world.spawn(Health(1));
    let mut total = 0;
    let mut query = QueryState::<&Health>::new(&mut world);
    query.for_each(&mut world, |health| total += health.0);
    assert_eq!(total, 1);
}

#[test]
fn a_query_sees_archetypes_made_after_it() {
    let mut world = World::new();
    let mut query = QueryState::<&Health>::new(&mut world);
    let count = |query: &mut QueryState<&Health>, world: &mut World| {
        let mut n = 0;
        query.for_each(world, |_| n += 1);
        n
    };
    assert_eq!(count(&mut query, &mut world), 0);
    world.spawn(Health(1));
    assert_eq!(count(&mut query, &mut world), 1);
    world.spawn((Health(1), Position(0.0)));
    assert_eq!(count(&mut query, &mut world), 2);
}

#[test]
fn a_cached_query_tests_each_archetype_once() {
    let mut world = World::new();
    world.spawn(Health(1));
    world.spawn(Position(0.0));
    let mut query = QueryState::<&Health>::new(&mut world);
    query.for_each(&mut world, |_| {});
    let tested = query.archetypes_tested();
    assert_eq!(tested, 2);
    query.for_each(&mut world, |_| {});
    assert_eq!(query.archetypes_tested(), tested, "nothing new to test");
    world.spawn(Velocity(0.0));
    query.for_each(&mut world, |_| {});
    assert_eq!(query.archetypes_tested(), tested + 1);
    assert_eq!(query.matched_archetypes(), 1);
}

#[test]
fn optional_terms_keep_rows_that_lack_them() {
    let mut world = World::new();
    world.spawn((Health(1), Position(5.0)));
    world.spawn(Health(2));
    world.spawn(Position(9.0));

    let mut seen = Vec::new();
    let mut query = QueryState::<(&Health, Option<&Position>)>::new(&mut world);
    query.for_each(&mut world, |(health, position)| {
        seen.push((health.0, position.map(|p| p.0)));
    });
    seen.sort_by_key(|s| s.0);
    assert_eq!(seen, [(1, Some(5.0)), (2, None)]);
}

#[test]
fn an_optional_write_changes_only_rows_that_have_it() {
    let mut world = World::new();
    let a = world.spawn((Health(1), Position(5.0)));
    let b = world.spawn(Health(2));
    let mut query = QueryState::<(&Health, Option<&mut Position>)>::new(&mut world);
    query.for_each(&mut world, |(_, position)| {
        if let Some(position) = position {
            position.0 = 50.0;
        }
    });
    assert_eq!(world.get::<Position>(a), Some(&Position(50.0)));
    assert_eq!(world.get::<Position>(b), None);
}

#[test]
fn with_and_without_filter_by_archetype() {
    let mut world = World::new();
    world.spawn((Health(1), Frozen));
    world.spawn(Health(2));
    world.spawn((Health(4), Position(0.0)));

    let sum = |query: &mut QueryState<&Health, _>, world: &mut World| {
        let mut sum = 0;
        query.for_each(world, |health| sum += health.0);
        sum
    };
    let mut frozen = QueryState::<&Health, With<Frozen>>::new(&mut world);
    assert_eq!(
        {
            let mut n = 0;
            frozen.for_each(&mut world, |h| n += h.0);
            n
        },
        1
    );
    let mut thawed = QueryState::<&Health, Without<Frozen>>::new(&mut world);
    assert_eq!(sum(&mut thawed, &mut world), 6);
    let mut both = QueryState::<&Health, (Without<Frozen>, With<Position>)>::new(&mut world);
    let mut n = 0;
    both.for_each(&mut world, |h| n += h.0);
    assert_eq!(n, 4);
}

#[test]
fn a_query_for_a_tag_visits_its_rows() {
    let mut world = World::new();
    let tagged = world.spawn((Health(1), Frozen));
    world.spawn(Health(2));
    let mut seen = Vec::new();
    let mut query = QueryState::<(Entity, &Frozen)>::new(&mut world);
    query.for_each(&mut world, |(entity, frozen)| {
        assert_eq!(*frozen, Frozen);
        seen.push(entity);
    });
    assert_eq!(seen, [tagged]);
}

#[test]
fn queries_skip_rows_whose_component_is_off() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..100).map(|i| world.spawn(Shield(i))).collect();
    for e in made.iter().step_by(3) {
        world.set_enabled::<Shield>(*e, false);
    }
    let mut seen = Vec::new();
    let mut query = QueryState::<&Shield>::new(&mut world);
    query.for_each(&mut world, |shield| seen.push(shield.0));
    let expected: Vec<u32> = (0..100).filter(|i| i % 3 != 0).collect();
    assert_eq!(seen, expected);
}

#[test]
fn an_off_component_counts_as_absent_to_with_and_without() {
    let mut world = World::new();
    let on = world.spawn((Health(1), Stunned));
    let off = world.spawn((Health(2), Stunned));
    let none = world.spawn(Health(4));
    world.set_enabled::<Stunned>(off, false);

    let mut with = Vec::new();
    let mut query = QueryState::<Entity, With<Stunned>>::new(&mut world);
    query.for_each(&mut world, |e| with.push(e));
    assert_eq!(with, [on]);

    let mut without = Vec::new();
    let mut query = QueryState::<Entity, Without<Stunned>>::new(&mut world);
    query.for_each(&mut world, |e| without.push(e));
    without.sort();
    let mut expected = vec![off, none];
    expected.sort();
    assert_eq!(without, expected);
}

#[test]
fn disabled_selects_rows_whose_component_is_off() {
    let mut world = World::new();
    world.spawn((Health(1), Stunned));
    let off = world.spawn((Health(2), Stunned));
    world.spawn(Health(4));
    world.set_enabled::<Stunned>(off, false);

    let mut seen = Vec::new();
    let mut query = QueryState::<Entity, Disabled<Stunned>>::new(&mut world);
    query.for_each(&mut world, |e| seen.push(e));
    assert_eq!(seen, [off]);
}

#[test]
fn has_says_whether_a_row_has_a_component_on() {
    let mut world = World::new();
    let on = world.spawn((Health(1), Stunned));
    let off = world.spawn((Health(2), Stunned));
    let none = world.spawn(Health(4));
    world.set_enabled::<Stunned>(off, false);

    let mut seen = Vec::new();
    let mut query = QueryState::<(Entity, Has<Stunned>), With<Health>>::new(&mut world);
    query.for_each(&mut world, |row| seen.push(row));
    seen.sort_by_key(|(e, _)| *e);
    let mut expected = vec![(on, true), (off, false), (none, false)];
    expected.sort_by_key(|(e, _)| *e);
    assert_eq!(seen, expected);
}

#[test]
fn sparse_terms_join_with_chunks() {
    let mut world = World::new();
    let a = world.spawn((Health(1), Burning(10)));
    let b = world.spawn(Health(2));
    let c = world.spawn(Burning(30));

    let mut seen = Vec::new();
    let mut query = QueryState::<(Entity, &Health, &Burning)>::new(&mut world);
    query.for_each(&mut world, |(e, h, burning)| seen.push((e, h.0, burning.0)));
    assert_eq!(seen, [(a, 1, 10)]);

    let mut seen = Vec::new();
    let mut query = QueryState::<(Entity, Option<&Burning>), With<Health>>::new(&mut world);
    query.for_each(&mut world, |(e, burning)| {
        seen.push((e, burning.map(|b| b.0)));
    });
    assert_eq!(seen, [(a, Some(10)), (b, None)]);
    assert!(world.contains(c));
}

#[test]
fn sparse_terms_can_be_written_side_by_side() {
    let mut world = World::new();
    let a = world.spawn((Burning(1), Poison(1)));
    let b = world.spawn(Burning(2));
    let mut query = QueryState::<(&mut Burning, &mut Poison)>::new(&mut world);
    query.for_each(&mut world, |(burning, poison)| {
        burning.0 += 100;
        poison.0 += 200;
    });
    assert_eq!(world.get::<Burning>(a), Some(&Burning(101)));
    assert_eq!(world.get::<Poison>(a), Some(&Poison(201)));
    assert_eq!(world.get::<Burning>(b), Some(&Burning(2)));
}

#[test]
fn with_and_without_work_on_sparse_components() {
    let mut world = World::new();
    world.spawn((Health(1), Burning(1)));
    world.spawn(Health(2));

    let mut with = 0;
    let mut query = QueryState::<&Health, With<Burning>>::new(&mut world);
    query.for_each(&mut world, |h| with += h.0);
    assert_eq!(with, 1);

    let mut without = 0;
    let mut query = QueryState::<&Health, Without<Burning>>::new(&mut world);
    query.for_each(&mut world, |h| without += h.0);
    assert_eq!(without, 2);
}

#[test]
fn a_chunk_gives_its_const_value_and_chunk_component_once() {
    let mut world = World::new();
    for i in 0..3 {
        world.spawn((
            Health(i),
            ConstShared::new(Team(1)),
            PerChunk::<Bounds>::new(),
        ));
    }
    for i in 0..2 {
        world.spawn((
            Health(i),
            ConstShared::new(Team(2)),
            PerChunk::<Bounds>::new(),
        ));
    }
    let mut seen = Vec::new();
    let mut query = QueryState::<&Health, ChunkMut<Bounds>>::new(&mut world);
    query.for_each_chunk(&mut world, |mut chunk| {
        let team = *chunk.const_shared::<Team>().unwrap();
        chunk.per_chunk_mut::<Bounds>().unwrap().0 = team.0 * 10;
        seen.push((team.0, chunk.len()));
    });
    assert_eq!(seen, [(1, 3), (2, 2)]);

    let mut query = QueryState::<Entity, ChunkRef<Bounds>>::new(&mut world);
    let mut values = Vec::new();
    query.for_each_chunk(&mut world, |chunk| {
        values.push(chunk.per_chunk::<Bounds>().map(|b| b.0));
    });
    assert_eq!(values, [Some(10), Some(20)]);
}

#[test]
fn a_chunks_columns_are_contiguous_and_aligned() {
    let mut world = World::new();
    world.spawn((Position(1.0), Health(1)));
    world.spawn((Position(2.0), Health(2)));
    let mut query = QueryState::<&mut Position>::new(&mut world);
    query.for_each_chunk(&mut world, |mut chunk| {
        let positions = chunk.column::<Position>().unwrap();
        assert_eq!(positions.len(), 2);
        assert_eq!(positions.as_ptr() as usize % 64, 0);
        assert_eq!(chunk.entities().len(), 2);
        chunk.column_mut::<Position>().unwrap()[1].0 = 7.0;
    });
    let mut values = Vec::new();
    query.for_each(&mut world, |p| values.push(p.0));
    assert_eq!(values, [1.0, 7.0]);
}

#[test]
fn a_chunk_visit_skips_empty_chunks() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    world.despawn(e);
    let mut query = QueryState::<&Health>::new(&mut world);
    query.for_each_chunk(&mut world, |_| panic!("the only chunk is empty"));
}

#[test]
fn rows_come_in_chunk_and_row_order() {
    let mut world = World::new();
    let made: Vec<Entity> = (0..1000).map(|i| world.spawn(Health(i))).collect();
    let mut seen = Vec::new();
    let mut query = QueryState::<Entity, With<Health>>::new(&mut world);
    query.for_each(&mut world, |e| seen.push(e));
    assert_eq!(seen, made);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Health")]
fn a_query_naming_a_write_and_a_read_of_one_component_panics_when_built() {
    let mut world = World::new();
    let _ = QueryState::<(&mut Health, &Health)>::new(&mut world);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Burning")]
fn a_query_naming_a_sparse_write_twice_panics_when_built() {
    let mut world = World::new();
    let _ = QueryState::<(&mut Burning, &mut Burning)>::new(&mut world);
}

#[test]
fn two_reads_of_one_component_are_fine() {
    let mut world = World::new();
    world.spawn(Health(3));
    let mut query = QueryState::<(&Health, &Health)>::new(&mut world);
    query.for_each(&mut world, |(a, b)| assert_eq!(a.0, b.0));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "another world")]
fn a_query_used_on_another_world_panics() {
    let mut first = World::new();
    let mut second = World::new();
    let mut query = QueryState::<&Health>::new(&mut first);
    query.for_each(&mut second, |_| {});
}

#[test]
fn a_query_reports_what_it_touches() {
    let mut world = World::new();
    let query =
        QueryState::<(&mut Position, &Velocity, Option<&Health>), Without<Frozen>>::new(&mut world);
    let plan = query.plan();
    assert_eq!(plan.writes().len(), 1);
    assert_eq!(plan.reads().len(), 2);
}

#[test]
fn rows_can_be_held_together_after_iterating() {
    let mut world = World::new();
    for i in 0..100 {
        world.spawn((Health(i), Burning(i)));
    }
    let mut query = QueryState::<(&mut Health, &mut Burning)>::new(&mut world);
    query.for_each_chunk(&mut world, |mut chunk| {
        let mut rows: Vec<_> = chunk.iter_mut().collect();
        assert_eq!(rows.len(), 100);
        // Every row borrowed at once, written last to first.
        for (health, burning) in rows.iter_mut().rev() {
            health.0 += 1;
            burning.0 += 1;
        }
    });
    let mut total = 0;
    let mut read = QueryState::<(&Health, &Burning)>::new(&mut world);
    read.for_each(&mut world, |(h, b)| total += h.0 + b.0);
    assert_eq!(total, 2 * (4950 + 100));
}

#[test]
fn a_sparse_component_can_be_read_twice_in_a_row() {
    let mut world = World::new();
    world.spawn(Burning(5));
    world.spawn(Burning(6));
    let mut query = QueryState::<(&Burning, &Burning, Has<Burning>)>::new(&mut world);
    query.for_each_chunk(&mut world, |mut chunk| {
        let rows: Vec<_> = chunk.iter_mut().collect();
        assert_eq!(rows.len(), 2);
        for (a, b, has) in &rows {
            assert_eq!(a.0, b.0);
            assert!(*has);
        }
        assert_eq!(rows[0].0.0 + rows[1].1.0, 11);
    });
}

#[test]
fn a_sparse_write_beside_a_sparse_read_of_another_type() {
    let mut world = World::new();
    world.spawn((Burning(1), Poison(10)));
    world.spawn((Burning(2), Poison(20)));
    let mut query = QueryState::<(&mut Burning, &Poison)>::new(&mut world);
    query.for_each_chunk(&mut world, |mut chunk| {
        let mut rows: Vec<_> = chunk.iter_mut().collect();
        for (burning, poison) in &mut rows {
            burning.0 += poison.0;
        }
        assert_eq!(rows[0].0.0 + rows[1].0.0, 33);
    });
}

/// A chunk view reaches only what its query declared, so the scheduler's access sets can be trusted.
#[cfg(not(target_arch = "wasm32"))]
mod undeclared {
    use super::*;

    fn one_row() -> World {
        let mut world = World::new();
        world.spawn((Position(1.0), Health(1), PerChunk::<Bounds>::new()));
        world
    }

    #[test]
    #[should_panic(expected = "Health")]
    fn a_column_it_doesnt_declare() {
        let mut world = one_row();
        let mut query = QueryState::<&Position>::new(&mut world);
        query.for_each_chunk(&mut world, |chunk| {
            let _ = chunk.column::<Health>();
        });
    }

    #[test]
    #[should_panic(expected = "Position")]
    fn writing_a_column_it_only_reads() {
        let mut world = one_row();
        let mut query = QueryState::<&Position>::new(&mut world);
        query.for_each_chunk(&mut world, |mut chunk| {
            let _ = chunk.column_mut::<Position>();
        });
    }

    #[test]
    #[should_panic(expected = "Bounds")]
    fn a_per_chunk_value_it_doesnt_declare() {
        let mut world = one_row();
        let mut query = QueryState::<&Position>::new(&mut world);
        query.for_each_chunk(&mut world, |chunk| {
            let _ = chunk.per_chunk::<Bounds>();
        });
    }

    #[test]
    #[should_panic(expected = "Bounds")]
    fn writing_a_per_chunk_value_it_only_reads() {
        let mut world = one_row();
        let mut query = QueryState::<&Position, ChunkRef<Bounds>>::new(&mut world);
        query.for_each_chunk(&mut world, |mut chunk| {
            let _ = chunk.per_chunk_mut::<Bounds>();
        });
    }
}

#[test]
fn a_write_term_also_allows_reading() {
    let mut world = World::new();
    world.spawn((Position(1.0), PerChunk::<Bounds>::new()));
    let mut query = QueryState::<&mut Position, ChunkMut<Bounds>>::new(&mut world);
    query.for_each_chunk(&mut world, |chunk| {
        assert_eq!(chunk.column::<Position>().unwrap()[0], Position(1.0));
        assert!(chunk.per_chunk::<Bounds>().is_some());
    });
}

#[test]
fn a_per_chunk_term_changes_no_matching() {
    let mut world = World::new();
    world.spawn(Position(1.0));
    world.spawn((Position(2.0), PerChunk::<Bounds>::new()));
    let mut query = QueryState::<&Position, ChunkRef<Bounds>>::new(&mut world);
    let mut found = Vec::new();
    query.for_each_chunk(&mut world, |chunk| {
        found.push(chunk.per_chunk::<Bounds>().copied())
    });
    assert_eq!(found.len(), 2);
    assert!(found.contains(&None));
}
