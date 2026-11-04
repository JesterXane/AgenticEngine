//! Shared components: one value referenced by many entities, and the const kind, which also groups
//! a chunk's rows by value (`docs/design/ecs.md`, "Other storage classes"; `DECISIONS.md`, "ECS
//! shared components").

use engine_ecs::bundle::{ConstShared, Shared};
use engine_ecs::component::{Component, SharedComponent};
use engine_ecs::entity::Entity;
use engine_ecs::world::World;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Health(u32);
impl Component for Health {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Armor(u32);
impl Component for Armor {}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Stats {
    speed: u32,
    name: String,
}
impl SharedComponent for Stats {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Team(u32);
impl SharedComponent for Team {}

fn goblin() -> Stats {
    Stats {
        speed: 3,
        name: "goblin".into(),
    }
}

fn orc() -> Stats {
    Stats {
        speed: 2,
        name: "orc".into(),
    }
}

#[test]
fn entities_handed_equal_values_share_one() {
    let mut world = World::new();
    let a = world.spawn((Health(1), Shared::new(goblin())));
    let b = world.spawn((Health(2), Shared::new(goblin())));
    let c = world.spawn((Health(3), Shared::new(orc())));

    assert_eq!(world.shared_value_count::<Stats>(), 2);
    assert!(std::ptr::eq(
        world.shared::<Stats>(a).unwrap(),
        world.shared::<Stats>(b).unwrap()
    ));
    assert_eq!(world.shared::<Stats>(c), Some(&orc()));
}

#[test]
fn a_shared_value_costs_each_row_one_reference() {
    let mut world = World::new();
    let e = world.spawn((Health(1), Shared::new(goblin())));
    assert_eq!(world.column_count(e), Some(2));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn an_entity_without_it_reads_as_none() {
    let mut world = World::new();
    let a = world.spawn(Health(1));
    world.spawn((Health(2), Shared::new(goblin())));
    assert_eq!(world.shared::<Stats>(a), None);
    world.despawn(a);
    assert_eq!(world.shared::<Stats>(a), None);
}

#[test]
fn updating_a_shared_value_changes_it_for_everyone_sharing_it() {
    let mut world = World::new();
    let a = world.spawn(Shared::new(goblin()));
    let b = world.spawn(Shared::new(goblin()));
    let c = world.spawn(Shared::new(orc()));

    assert!(world.update_shared::<Stats>(a, |stats| stats.speed = 9));
    assert_eq!(world.shared::<Stats>(b).unwrap().speed, 9);
    assert_eq!(world.shared::<Stats>(c), Some(&orc()));
    assert_eq!(world.shared_value_count::<Stats>(), 2);
}

#[test]
fn an_update_making_two_values_equal_leaves_them_separate() {
    let mut world = World::new();
    let goblins = world.spawn(Shared::new(goblin()));
    let orcs = world.spawn(Shared::new(orc()));

    world.update_shared::<Stats>(goblins, |stats| *stats = orc());
    assert_eq!(world.shared::<Stats>(goblins), Some(&orc()));
    assert_eq!(world.shared_value_count::<Stats>(), 2);

    // They can diverge again: an edit to one never reaches the other.
    world.update_shared::<Stats>(goblins, |stats| stats.speed = 100);
    assert_eq!(world.shared::<Stats>(goblins).unwrap().speed, 100);
    assert_eq!(world.shared::<Stats>(orcs), Some(&orc()));
}

#[test]
fn an_updated_value_is_found_by_its_new_contents() {
    let mut world = World::new();
    let a = world.spawn(Shared::new(goblin()));
    world.update_shared::<Stats>(a, |stats| *stats = orc());

    let b = world.spawn(Shared::new(orc()));
    assert_eq!(world.shared_value_count::<Stats>(), 1);
    assert!(std::ptr::eq(
        world.shared::<Stats>(a).unwrap(),
        world.shared::<Stats>(b).unwrap()
    ));

    // Its old contents are free again, so handing them in makes a new value.
    world.spawn(Shared::new(goblin()));
    assert_eq!(world.shared_value_count::<Stats>(), 2);
}

#[test]
fn setting_a_value_repoints_only_that_entity() {
    let mut world = World::new();
    let a = world.spawn(Shared::new(goblin()));
    let b = world.spawn(Shared::new(goblin()));
    let at = world.location(a);

    assert!(world.set_shared(a, orc()));
    assert_eq!(world.shared::<Stats>(a), Some(&orc()));
    assert_eq!(world.shared::<Stats>(b), Some(&goblin()));
    assert_eq!(world.location(a), at, "repointing moves nothing");
}

#[test]
fn setting_a_value_on_an_entity_without_one_gives_it_one() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    assert!(world.set_shared(e, goblin()));
    assert_eq!(world.shared::<Stats>(e), Some(&goblin()));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn removing_a_shared_value_leaves_the_rest() {
    let mut world = World::new();
    let a = world.spawn((Health(1), Shared::new(goblin())));
    let b = world.spawn((Health(2), Shared::new(goblin())));
    assert!(world.remove_shared::<Stats>(a));
    assert!(!world.remove_shared::<Stats>(a));
    assert_eq!(world.shared::<Stats>(a), None);
    assert_eq!(world.get::<Health>(a), Some(&Health(1)));
    assert_eq!(world.shared::<Stats>(b), Some(&goblin()));
}

#[test]
fn stale_handles_do_nothing() {
    let mut world = World::new();
    let e = world.spawn(Shared::new(goblin()));
    world.despawn(e);
    assert!(!world.set_shared(e, orc()));
    assert!(!world.update_shared::<Stats>(e, |_| panic!("not called")));
    assert!(!world.remove_shared::<Stats>(e));
    assert!(!world.set_const_shared(e, Team(1)));
    assert!(!world.remove_const_shared::<Team>(e));
}

#[test]
fn a_shared_value_survives_a_move_and_the_last_entity_using_it() {
    let mut world = World::new();
    let e = world.spawn(Shared::new(goblin()));
    world.insert(e, Health(1));
    assert_eq!(world.shared::<Stats>(e), Some(&goblin()));
    world.despawn(e);
    // Values stay until the world drops (`DECISIONS.md`, "ECS shared components").
    assert_eq!(world.shared_value_count::<Stats>(), 1);
    let again = world.spawn(Shared::new(goblin()));
    assert_eq!(world.shared_value_count::<Stats>(), 1);
    assert_eq!(world.shared::<Stats>(again), Some(&goblin()));
}

#[test]
fn many_distinct_values_get_a_lint() {
    let mut world = World::new();
    for i in 0..1024 {
        world.spawn(Shared::new(Team(i)));
    }
    assert!(world.lints().is_empty());
    world.spawn(Shared::new(Team(1024)));
    assert_eq!(world.lints().len(), 1, "{:?}", world.lints());
    assert!(world.lints()[0].contains("Team"));
    world.spawn(Shared::new(Team(1025)));
    assert_eq!(world.lints().len(), 1, "it warns once");
}

#[test]
fn a_const_value_groups_rows_into_chunks_of_their_own() {
    let mut world = World::new();
    let red = world.spawn((Health(1), ConstShared::new(Team(1))));
    let blue = world.spawn((Health(2), ConstShared::new(Team(2))));
    let red2 = world.spawn((Health(3), ConstShared::new(Team(1))));

    let chunk = |world: &World, e: Entity| world.location(e).unwrap().chunk();
    assert_eq!(chunk(&world, red), chunk(&world, red2));
    assert_ne!(chunk(&world, red), chunk(&world, blue));
    assert_eq!(world.archetype_count(), 1);
    assert_eq!(world.const_shared::<Team>(red), Some(&Team(1)));
    assert_eq!(world.const_shared::<Team>(blue), Some(&Team(2)));
    assert_eq!(world.get::<Health>(red2), Some(&Health(3)));
}

#[test]
fn a_const_value_takes_no_column() {
    let mut world = World::new();
    let e = world.spawn((Health(1), ConstShared::new(Team(1))));
    assert_eq!(world.column_count(e), Some(1));
}

#[test]
fn a_full_chunk_of_one_value_rolls_over_to_another_of_the_same_value() {
    let mut world = World::new();
    let first = world.spawn((Health(0), ConstShared::new(Team(1))));
    let capacity = world.chunk_stats()[0].capacity;
    let mut last = first;
    for i in 1..=capacity {
        last = world.spawn((Health(i), ConstShared::new(Team(1))));
    }
    assert_ne!(
        world.location(first).unwrap().chunk(),
        world.location(last).unwrap().chunk()
    );
    assert_eq!(world.const_shared::<Team>(last), Some(&Team(1)));
}

#[test]
fn a_gap_in_a_full_chunk_is_refilled_by_its_own_value_only() {
    let mut world = World::new();
    let first = world.spawn((Health(0), ConstShared::new(Team(1))));
    let capacity = world.chunk_stats()[0].capacity;
    for i in 1..capacity {
        world.spawn((Health(i), ConstShared::new(Team(1))));
    }
    world.despawn(first);
    let other = world.spawn((Health(9), ConstShared::new(Team(2))));
    assert_ne!(world.location(other).unwrap().chunk(), 0);
    let same = world.spawn((Health(9), ConstShared::new(Team(1))));
    assert_eq!(world.location(same).unwrap().chunk(), 0);
}

#[test]
fn a_visit_reads_the_const_value_once_per_chunk() {
    let mut world = World::new();
    for i in 0..3 {
        world.spawn((Health(i), ConstShared::new(Team(1))));
    }
    for i in 0..2 {
        world.spawn((Health(i + 10), ConstShared::new(Team(2))));
    }
    world.spawn(Health(99));

    let mut seen = Vec::new();
    world.for_each_chunk_const::<&Health, Team>(|entities, healths, team| {
        assert_eq!(entities.len(), healths.len());
        seen.push((team.0, healths.len()));
    });
    assert_eq!(seen, [(1, 3), (2, 2)]);
}

#[test]
fn changing_a_const_value_moves_the_row_within_its_archetype() {
    let mut world = World::new();
    let a = world.spawn((Health(1), ConstShared::new(Team(1))));
    let b = world.spawn((Health(2), ConstShared::new(Team(1))));
    let c = world.spawn((Health(3), ConstShared::new(Team(2))));
    let before = world.location(a).unwrap();

    assert!(world.set_const_shared(a, Team(2)));
    let after = world.location(a).unwrap();
    assert_eq!(after.archetype(), before.archetype());
    assert_ne!(after.chunk(), before.chunk());
    assert_eq!(after.chunk(), world.location(c).unwrap().chunk());
    assert_eq!(world.const_shared::<Team>(a), Some(&Team(2)));
    assert_eq!(world.get::<Health>(a), Some(&Health(1)));
    assert_eq!(world.const_shared::<Team>(b), Some(&Team(1)));
    assert_eq!(world.location(b).unwrap().row(), 0, "b filled a's old row");
    assert_eq!(world.transitions_computed(), 0);
}

#[test]
fn setting_the_same_const_value_moves_nothing() {
    let mut world = World::new();
    let a = world.spawn((Health(1), ConstShared::new(Team(1))));
    let at = world.location(a);
    assert!(world.set_const_shared(a, Team(1)));
    assert_eq!(world.location(a), at);
}

#[test]
fn an_entity_can_gain_and_lose_a_const_value() {
    let mut world = World::new();
    let e = world.spawn(Health(1));
    assert!(world.set_const_shared(e, Team(4)));
    assert_eq!(world.const_shared::<Team>(e), Some(&Team(4)));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
    assert!(world.remove_const_shared::<Team>(e));
    assert_eq!(world.const_shared::<Team>(e), None);
    assert!(!world.remove_const_shared::<Team>(e));
    assert_eq!(world.get::<Health>(e), Some(&Health(1)));
}

#[test]
fn a_move_to_another_archetype_keeps_the_const_value() {
    let mut world = World::new();
    let red = world.spawn((Health(1), ConstShared::new(Team(1))));
    let blue = world.spawn((Health(2), ConstShared::new(Team(2))));
    world.insert(red, Armor(1));
    world.insert(blue, Armor(2));

    assert_eq!(world.const_shared::<Team>(red), Some(&Team(1)));
    assert_eq!(world.const_shared::<Team>(blue), Some(&Team(2)));
    assert_ne!(
        world.location(red).unwrap().chunk(),
        world.location(blue).unwrap().chunk()
    );
    assert_eq!(world.remove::<Armor>(red), Some(Armor(1)));
    assert_eq!(world.const_shared::<Team>(red), Some(&Team(1)));
}

#[test]
fn two_const_kinds_group_by_both_values() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    struct Band(u32);
    impl SharedComponent for Band {}

    let mut world = World::new();
    let spawn = |world: &mut World, team, band| {
        world.spawn((ConstShared::new(Team(team)), ConstShared::new(Band(band))))
    };
    let a = spawn(&mut world, 1, 1);
    let b = spawn(&mut world, 1, 2);
    let c = spawn(&mut world, 1, 1);
    let chunk = |world: &World, e: Entity| world.location(e).unwrap().chunk();
    assert_eq!(chunk(&world, a), chunk(&world, c));
    assert_ne!(chunk(&world, a), chunk(&world, b));

    world.set_const_shared(b, Band(1));
    assert_eq!(chunk(&world, a), chunk(&world, b));
    assert_eq!(world.const_shared::<Team>(b), Some(&Team(1)));
    assert_eq!(world.const_shared::<Band>(b), Some(&Band(1)));
}

#[test]
fn a_value_can_be_shared_both_ways_at_once() {
    let mut world = World::new();
    let e = world.spawn((Shared::new(Team(1)), ConstShared::new(Team(2))));
    assert_eq!(world.shared::<Team>(e), Some(&Team(1)));
    assert_eq!(world.const_shared::<Team>(e), Some(&Team(2)));
}

#[test]
fn shared_values_are_dropped_with_the_world() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static DROPS: AtomicUsize = AtomicUsize::new(0);

    #[derive(PartialEq, Eq, Hash)]
    struct Tracked(u32, Arc<u8>);
    impl SharedComponent for Tracked {}
    impl Drop for Tracked {
        fn drop(&mut self) {
            DROPS.fetch_add(1, Ordering::Relaxed);
        }
    }

    let tag = Arc::new(0u8);
    let mut world = World::new();
    world.spawn(Shared::new(Tracked(1, tag.clone())));
    // The duplicate is dropped at once, since the first is kept.
    world.spawn(Shared::new(Tracked(1, tag.clone())));
    assert_eq!(DROPS.load(Ordering::Relaxed), 1);
    drop(world);
    assert_eq!(DROPS.load(Ordering::Relaxed), 2);
    assert_eq!(Arc::strong_count(&tag), 1);
}

#[test]
fn editing_a_shared_value_never_changes_an_equal_const_value() {
    let mut world = World::new();
    let e = world.spawn((Shared::new(Team(1)), ConstShared::new(Team(1))));
    world.update_shared::<Team>(e, |team| team.0 = 50);
    assert_eq!(world.shared::<Team>(e), Some(&Team(50)));
    assert_eq!(world.const_shared::<Team>(e), Some(&Team(1)));
    assert_eq!(world.shared_value_count::<Team>(), 1);
    assert_eq!(world.const_value_count::<Team>(), 1);
}

#[test]
fn a_chunks_const_value_can_be_read_even_while_it_is_empty() {
    let mut world = World::new();
    let red = world.spawn((Health(1), ConstShared::new(Team(1))));
    let blue = world.spawn((Health(2), ConstShared::new(Team(2))));
    let at = world.location(blue).unwrap();
    world.despawn(blue);

    assert_eq!(
        world.chunk_const_shared::<Team>(at.archetype(), at.chunk()),
        Some(&Team(2))
    );
    let at_red = world.location(red).unwrap();
    assert_eq!(
        world.chunk_const_shared::<Team>(at_red.archetype(), at_red.chunk()),
        Some(&Team(1))
    );
    assert_eq!(
        world.chunk_const_shared::<Stats>(at.archetype(), at.chunk()),
        None
    );
}

#[test]
fn chunk_stats_can_name_each_chunks_const_value() {
    let mut world = World::new();
    world.spawn((Health(1), ConstShared::new(Team(7))));
    let plain = world.spawn(Health(2));
    let names: Vec<_> = world
        .chunk_stats()
        .iter()
        .map(|s| {
            world
                .chunk_const_shared::<Team>(s.archetype, s.chunk)
                .copied()
        })
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&Some(Team(7))));
    assert!(names.contains(&None));
    assert!(world.contains(plain));
}
