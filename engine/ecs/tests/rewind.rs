//! The rewind ring, for dev builds (`DECISIONS.md`, "ECS Phase 3 plan" step 9 and "ECS rewind, step 9":
//! every step for the last 5 seconds, the oldest folded into the next, resuming drops what came after,
//! behind the `rewind` feature).

use engine_ecs::entity::Entity;
use engine_ecs::reflect::StableId;
use engine_ecs::rewind::{Rewind, RewindConfig};
use engine_ecs::save::LoadError;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Pos(u64);

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Walker;

fn types(world: &mut World) {
    world.register::<Pos>().unwrap();
    world.register::<Walker>().unwrap();
}

fn fresh() -> World {
    let mut world = World::new();
    types(&mut world);
    world
}

/// A world with a hero, found again after a restore by its stable id.
fn start() -> (World, Entity, StableId) {
    let mut world = fresh();
    let hero = world.spawn((Pos(0),));
    world.give_stable_id(hero);
    let id = world.stable_id(hero).unwrap();
    (world, hero, id)
}

/// Advances one fixed step, as a host's schedule does.
fn step(world: &mut World) {
    let mut schedule = Schedule::new();
    schedule.build(world).unwrap();
    schedule.run(world);
}

/// The hero's position and the walkers counted in a world.
fn read(world: &World, hero: StableId) -> (u64, u32) {
    let e = world.find_stable(hero).unwrap();
    (world.get::<Pos>(e).unwrap().0, world.len() - 1)
}

fn config(every: u32, seconds: f64, base_every: u32) -> RewindConfig {
    RewindConfig {
        every,
        seconds,
        base_every,
    }
}

#[test]
fn it_keeps_the_last_five_seconds_of_steps_by_default() {
    assert_eq!(RewindConfig::default(), config(1, 5.0, 60));
    let (mut world, hero, _) = start();
    let mut rewind = Rewind::new(RewindConfig::default(), world.step_hz());
    assert_eq!(rewind.capacity(), 300);
    for _ in 0..400 {
        assert!(rewind.record(&world));
        let next = world.step() + 1;
        world.get_mut::<Pos>(hero).unwrap().0 = next;
        step(&mut world);
    }
    assert_eq!(rewind.len(), 300);
    assert_eq!(rewind.step_at(0), Some(100));
    assert_eq!(rewind.step_at(299), Some(399));
    assert_eq!(rewind.step_at(300), None);
}

#[test]
fn it_records_every_nth_step_once() {
    let (mut world, _, _) = start();
    let mut rewind = Rewind::new(config(4, 1.0, 60), 60);
    assert_eq!(rewind.capacity(), 15);
    let mut taken = Vec::new();
    for _ in 0..20 {
        if rewind.record(&world) {
            taken.push(world.step());
        }
        // A second call in the same step takes nothing.
        assert!(!rewind.record(&world));
        step(&mut world);
    }
    assert_eq!(taken, [0, 4, 8, 12, 16]);
    assert_eq!(rewind.len(), 5);
}

#[test]
fn every_snapshot_in_the_ring_restores_after_old_ones_fold_away() {
    let (mut world, hero, id) = start();
    // 5 snapshots, a base every 3: the oldest drops out often, and often when it's a base.
    let mut rewind = Rewind::new(config(1, 0.5, 3), 10);
    assert_eq!(rewind.capacity(), 5);
    let mut walkers = Vec::new();
    let mut expected = std::collections::BTreeMap::new();
    for _ in 0..23 {
        rewind.record(&world);
        expected.insert(world.step(), read(&world, id));
        let s = world.step();
        world.get_mut::<Pos>(hero).unwrap().0 = s + 1;
        if s % 4 == 0 {
            walkers.push(world.spawn((Pos(s), Walker)));
        }
        if s == 9 {
            world.despawn(walkers.remove(0));
        }
        step(&mut world);
    }
    assert_eq!(rewind.len(), 5);
    assert!(
        rewind.get(0).unwrap().is_base(),
        "the oldest is folded into a base"
    );
    for index in 0..rewind.len() {
        let mut back = fresh();
        rewind.view(index, &mut back).unwrap();
        let at = rewind.step_at(index).unwrap();
        assert_eq!(back.step(), at);
        assert_eq!(
            read(&back, id),
            expected[&at],
            "snapshot {index}, step {at}"
        );
    }
}

#[test]
fn resuming_drops_the_later_snapshots_and_carries_on_from_there() {
    let (mut world, hero, id) = start();
    let mut rewind = Rewind::new(RewindConfig::default(), 60);
    for _ in 0..10 {
        rewind.record(&world);
        let next = world.step() + 1;
        world.get_mut::<Pos>(hero).unwrap().0 = next;
        step(&mut world);
    }
    // Scrubbing keeps them all.
    let mut seen = fresh();
    rewind.view(3, &mut seen).unwrap();
    assert_eq!(read(&seen, id), (3, 0));
    assert_eq!(rewind.len(), 10);

    let mut world = fresh();
    rewind.resume(3, &mut world).unwrap();
    assert_eq!(rewind.len(), 4);
    assert_eq!((world.step(), read(&world, id)), (3, (3, 0)));
    // The restored step is already held.
    assert!(!rewind.record(&world));
    let hero = world.find_stable(id).unwrap();
    world.get_mut::<Pos>(hero).unwrap().0 = 100;
    step(&mut world);
    assert!(rewind.record(&world));
    assert_eq!(rewind.len(), 5);
    assert_eq!(rewind.step_at(4), Some(4));
    for (index, want) in [(0, 0), (3, 3), (4, 100)] {
        let mut back = fresh();
        rewind.view(index, &mut back).unwrap();
        assert_eq!(read(&back, id).0, want, "snapshot {index}");
    }
}

#[test]
fn two_snapshots_in_the_ring_diff_as_json() {
    let (mut world, hero, _) = start();
    let mut rewind = Rewind::new(RewindConfig::default(), 60);
    rewind.record(&world);
    world.get_mut::<Pos>(hero).unwrap().0 = 5;
    step(&mut world);
    rewind.record(&world);
    let diff = rewind.diff(0, 1, &world).unwrap();
    assert!(
        diff.contains(r#""component":"Pos","fields":[{"path":"0","from":0,"to":5}]"#),
        "{diff}"
    );
    assert!(matches!(
        rewind.diff(0, 9, &world),
        Err(LoadError::NoSnapshot { index: 9 })
    ));
}

#[test]
fn a_bad_view_or_resume_leaves_the_ring_alone() {
    let (world, _, _) = start();
    let mut rewind = Rewind::new(RewindConfig::default(), 60);
    rewind.record(&world);
    assert!(matches!(
        rewind.view(7, &mut fresh()),
        Err(LoadError::NoSnapshot { index: 7 })
    ));
    let mut busy = fresh();
    busy.spawn((Pos(1),));
    assert!(matches!(
        rewind.resume(0, &mut busy),
        Err(LoadError::NotFresh)
    ));
    assert!(matches!(
        rewind.resume(4, &mut fresh()),
        Err(LoadError::NoSnapshot { index: 4 })
    ));
    assert_eq!(rewind.len(), 1);
}
