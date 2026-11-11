//! Living Minds Phase 0 step 5: the relationships part. 32 slots per NPC, each a full entity handle
//! with trust, affection and fear; the weakest evicted; the despawned forgotten.

use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::relationships::{Regard, Relationships, SLOTS, forget_the_despawned};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A stored value is within half a 16-bit step of what was set.
const STEP: f32 = 1.0 / 65_535.0;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= STEP
}

fn regard(trust: f32, affection: f32, fear: f32) -> Regard {
    Regard {
        trust,
        affection,
        fear,
    }
}

struct Marker;
impl Component for Marker {}

/// `count` distinct live entities to have relationships with.
fn people(world: &mut World, count: usize) -> Vec<Entity> {
    (0..count).map(|_| world.spawn(Marker)).collect()
}

// --- the component ---

/// 32 slots of an 8-byte handle and three 16-bit values: 448 bytes, 128 more than the spec's 320,
/// which sized the id at 4 bytes.
#[test]
fn the_component_is_448_bytes_and_cold() {
    assert_eq!(SLOTS, 32);
    assert_eq!(size_of::<Relationships>(), 448);
    assert!(matches!(Relationships::STORAGE, Storage::Sparse));
}

#[test]
fn an_npc_starts_knowing_nobody() {
    let mut world = World::new();
    let someone = people(&mut world, 1)[0];
    let relationships = Relationships::default();
    assert_eq!(relationships.len(), 0);
    assert!(relationships.is_empty());
    assert_eq!(relationships.toward(someone), None);
    assert_eq!(relationships.weakest(), None);
    assert_eq!(relationships.iter().count(), 0);
}

#[test]
fn a_regard_is_kept_to_sixteen_bits() {
    let mut world = World::new();
    let someone = people(&mut world, 1)[0];
    let mut relationships = Relationships::default();
    assert_eq!(relationships.set(someone, regard(0.3, 0.71, 0.05)), None);
    let kept = relationships.toward(someone).unwrap();
    assert!(close(kept.trust, 0.3), "{kept:?}");
    assert!(close(kept.affection, 0.71), "{kept:?}");
    assert!(close(kept.fear, 0.05), "{kept:?}");
    assert_eq!(relationships.len(), 1);
}

#[test]
fn zero_and_one_are_kept_exactly() {
    let mut world = World::new();
    let someone = people(&mut world, 1)[0];
    let mut relationships = Relationships::default();
    relationships.set(someone, regard(0.0, 1.0, 0.0));
    assert_eq!(relationships.toward(someone), Some(regard(0.0, 1.0, 0.0)));
}

#[test]
fn every_value_stays_between_zero_and_one() {
    let mut world = World::new();
    let someone = people(&mut world, 1)[0];
    let mut relationships = Relationships::default();
    relationships.set(someone, regard(1.8, -0.4, f32::NAN));
    assert_eq!(relationships.toward(someone), Some(regard(1.0, 0.0, 0.0)));
}

/// An interaction moves a relationship, and meeting someone new starts from a stranger's zeros.
#[test]
fn adjusting_adds_to_what_is_felt() {
    let mut world = World::new();
    let someone = people(&mut world, 1)[0];
    let mut relationships = Relationships::default();
    relationships.adjust(someone, regard(0.25, 0.5, 0.0));
    relationships.adjust(someone, regard(0.25, -0.125, 0.75));
    let felt = relationships.toward(someone).unwrap();
    assert!(close(felt.trust, 0.5), "{felt:?}");
    assert!(close(felt.affection, 0.375), "{felt:?}");
    assert!(close(felt.fear, 0.75), "{felt:?}");

    relationships.adjust(someone, regard(0.9, -2.0, 0.9));
    assert_eq!(relationships.toward(someone), Some(regard(1.0, 0.0, 1.0)));
    assert_eq!(relationships.len(), 1);
}

#[test]
fn forgetting_someone_leaves_the_others_as_they_were() {
    let mut world = World::new();
    let them = people(&mut world, 3);
    let mut relationships = Relationships::default();
    for (index, &person) in them.iter().enumerate() {
        relationships.set(person, regard(0.25 * (index + 1) as f32, 0.0, 0.0));
    }
    assert!(relationships.forget(them[1]));
    assert!(!relationships.forget(them[1]), "already forgotten");
    assert_eq!(relationships.len(), 2);
    assert_eq!(relationships.toward(them[1]), None);
    assert!(close(relationships.toward(them[0]).unwrap().trust, 0.25));
    assert!(close(relationships.toward(them[2]).unwrap().trust, 0.75));
}

#[test]
fn relationships_are_listed_in_the_order_they_were_made() {
    let mut world = World::new();
    let them = people(&mut world, 4);
    let mut relationships = Relationships::default();
    for &person in &them {
        relationships.set(person, regard(0.5, 0.5, 0.5));
    }
    relationships.forget(them[1]);
    let listed: Vec<Entity> = relationships.iter().map(|(who, _)| who).collect();
    assert_eq!(listed, [them[0], them[2], them[3]]);
}

// --- eviction ---

#[test]
fn thirty_two_fit_and_the_thirty_third_evicts_the_weakest() {
    let mut world = World::new();
    let them = people(&mut world, 33);
    let mut relationships = Relationships::default();
    for (index, &person) in them[..32].iter().enumerate() {
        // The eighth is the weakest: the least trust, affection and fear added together.
        let trust = if index == 7 { 0.05 } else { 0.5 };
        assert_eq!(relationships.set(person, regard(trust, 0.2, 0.1)), None);
    }
    assert_eq!(relationships.len(), 32);
    assert_eq!(relationships.weakest(), Some(them[7]));

    let evicted = relationships.set(them[32], regard(0.9, 0.9, 0.0));
    assert_eq!(evicted, Some(them[7]));
    assert_eq!(relationships.len(), 32);
    assert_eq!(relationships.toward(them[7]), None);
    assert!(relationships.toward(them[32]).is_some());
}

/// The spec's rule is that the weakest slot goes, whoever the newcomer is.
#[test]
fn a_faint_newcomer_still_takes_the_weakest_slot() {
    let mut world = World::new();
    let them = people(&mut world, 33);
    let mut relationships = Relationships::default();
    for &person in &them[..32] {
        relationships.set(person, regard(0.5, 0.5, 0.5));
    }
    relationships.set(them[3], regard(0.1, 0.1, 0.1));
    assert_eq!(
        relationships.adjust(them[32], regard(0.01, 0.0, 0.0)),
        Some(them[3])
    );
    assert!(relationships.toward(them[32]).is_some());
}

#[test]
fn equally_weak_slots_lose_the_one_held_longest() {
    let mut world = World::new();
    let them = people(&mut world, 33);
    let mut relationships = Relationships::default();
    for &person in &them[..32] {
        relationships.set(person, regard(0.5, 0.5, 0.5));
    }
    assert_eq!(relationships.weakest(), Some(them[0]));
    assert_eq!(
        relationships.set(them[32], regard(0.5, 0.5, 0.5)),
        Some(them[0])
    );
}

/// Fear counts as strength: a feared NPC isn't forgotten for being disliked.
#[test]
fn strength_is_trust_affection_and_fear_together() {
    let mut world = World::new();
    let them = people(&mut world, 3);
    let mut relationships = Relationships::default();
    relationships.set(them[0], regard(0.0, 0.0, 0.9));
    relationships.set(them[1], regard(0.3, 0.3, 0.0));
    relationships.set(them[2], regard(0.2, 0.2, 0.3));
    assert_eq!(relationships.weakest(), Some(them[1]));
}

#[test]
fn changing_how_someone_is_regarded_evicts_nobody() {
    let mut world = World::new();
    let them = people(&mut world, 32);
    let mut relationships = Relationships::default();
    for &person in &them {
        relationships.set(person, regard(0.5, 0.5, 0.5));
    }
    assert_eq!(relationships.set(them[5], regard(0.1, 0.1, 0.1)), None);
    assert_eq!(relationships.adjust(them[9], regard(0.2, 0.0, 0.0)), None);
    assert_eq!(relationships.len(), 32);
}

// --- the despawned ---

fn world_with_cleanup() -> (World, Schedule) {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(forget_the_despawned.in_set(Part::Relationships.set_name()));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn knowing(world: &mut World, known: &[Entity]) -> Entity {
    let mut relationships = Relationships::default();
    for &person in known {
        relationships.set(person, regard(0.5, 0.5, 0.5));
    }
    world.spawn(relationships)
}

fn known_by(world: &World, npc: Entity) -> Vec<Entity> {
    world
        .get::<Relationships>(npc)
        .unwrap()
        .iter()
        .map(|(who, _)| who)
        .collect()
}

#[test]
fn a_despawned_npc_is_forgotten_by_everyone() {
    let (mut world, mut schedule) = world_with_cleanup();
    let them = people(&mut world, 3);
    let ada = knowing(&mut world, &them);
    let bob = knowing(&mut world, &[them[1], them[2]]);
    schedule.run(&mut world);
    assert_eq!(known_by(&world, ada), them);

    world.despawn(them[1]);
    schedule.run(&mut world);
    assert_eq!(known_by(&world, ada), [them[0], them[2]]);
    assert_eq!(known_by(&world, bob), [them[2]]);
}

/// A Far mind sleeps. It still forgets the dead, and it isn't woken to do so.
#[test]
fn a_sleeping_npc_forgets_the_despawned_without_waking() {
    let (mut world, mut schedule) = world_with_cleanup();
    let them = people(&mut world, 2);
    let sleeper = knowing(&mut world, &them);
    world.sleep(sleeper);
    schedule.run(&mut world);

    world.despawn(them[0]);
    schedule.run(&mut world);
    assert_eq!(known_by(&world, sleeper), [them[1]]);
    assert!(world.is_asleep(sleeper));
}

/// The ECS gives a dead entity's slot number to the next spawn. With the full handle in the slot,
/// the newcomer is a stranger, cleanup or no cleanup.
#[test]
fn a_newcomer_with_a_dead_npcs_slot_number_is_a_stranger() {
    let mut world = World::new();
    let old = people(&mut world, 1)[0];
    let mut relationships = Relationships::default();
    relationships.set(old, regard(0.9, 0.9, 0.0));

    world.despawn(old);
    let newcomer = world.spawn(Marker);
    assert_eq!(
        newcomer.to_bits() as u32,
        old.to_bits() as u32,
        "the slot number is reused"
    );
    assert_ne!(newcomer, old);
    assert_eq!(relationships.toward(newcomer), None);
}

#[test]
fn forgetting_the_despawned_evicts_nobody_else() {
    let (mut world, mut schedule) = world_with_cleanup();
    let them = people(&mut world, 32);
    let ada = knowing(&mut world, &them);
    schedule.run(&mut world);
    world.despawn(them[0]);
    world.despawn(them[31]);
    schedule.run(&mut world);
    assert_eq!(known_by(&world, ada), them[1..31]);
}
