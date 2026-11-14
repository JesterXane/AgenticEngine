//! Living Minds Phase 1 step 2d, build 9, third part: beliefs pass in chat. When two chat,
//! `share_beliefs` has each tell the other how those the other knows of were when it last saw
//! or heard, and whichever sighting is newer replaces the older (`DECISIONS.md`, "organic
//! events, build 9").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::beliefs::{BeliefRates, Beliefs, share_beliefs};
use engine_minds::data::WorldSchema;
use engine_minds::geography::Geography;
use engine_minds::gossip::GossipTally;
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::senses::Shown;
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const AFRAID: usize = 0;

/// One region, number 0, and then the villagers.
const BESS: EntityNumber = EntityNumber(1);
const WALTER: EntityNumber = EntityNumber(2);
const HUGH: EntityNumber = EntityNumber(3);
const ALICE: EntityNumber = EntityNumber(4);

fn numbers() -> EntityNumbers {
    let geography = Geography::parse(
        r#"{ "regions": [ { "name": "green" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap();
    let schema =
        WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 8 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    EntityNumbers::new(&geography, &schema, &start)
}

/// Nothing fades here: what a test reads is what was told.
const RATES: BeliefRates = BeliefRates::STILL;

fn afraid(level: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.moods[AFRAID] = level;
    shown
}

fn world(sharing: bool) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GossipTally::default());
    let mut schedule = Schedule::new();
    if sharing {
        schedule.add(share_beliefs.in_set(Part::Gossip.set_name()));
    }
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager that holds beliefs and knows of these others.
fn villager(world: &mut World, number: EntityNumber, knows_of: &[EntityNumber]) -> Entity {
    let mut known = KnownEntities::new(&numbers());
    for &other in knows_of {
        known.learn(other);
    }
    world.spawn((WorldNumber(number), Beliefs::default(), known))
}

/// Someone saw another, this afraid, at this time, and then no more.
fn saw(world: &mut World, who: Entity, whom: EntityNumber, level: f32, when: f64) {
    let beliefs = world.get_mut::<Beliefs>(who).unwrap();
    beliefs.see(&[(whom, afraid(level))], when, &RATES);
    beliefs.see(&[], when, &RATES);
}

fn believes(world: &World, who: Entity, of: EntityNumber) -> Option<f32> {
    world
        .get::<Beliefs>(who)
        .unwrap()
        .of(of, 1.0e6, &RATES)
        .map(|shown| shown.moods[AFRAID])
}

fn chat(world: &mut World, schedule: &mut Schedule, one: Entity, other: Entity) {
    world
        .resource_mut::<GossipTally>()
        .unwrap()
        .record(one, other);
    schedule.run(world);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.003
}

#[test]
fn the_newer_sighting_wins_whoever_holds_it() {
    let (mut world, mut schedule) = world(true);
    let bess = villager(&mut world, BESS, &[HUGH]);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    // Bess saw Hugh calm at nine; Walter saw him frightened at ten.
    saw(&mut world, bess, HUGH, 0.0, 9.0);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    // Whichever of them starts the chat, Bess comes to believe what Walter saw.
    chat(&mut world, &mut schedule, bess, walter);
    assert!(close(believes(&world, bess, HUGH).unwrap(), 0.7));
    assert!(close(believes(&world, walter, HUGH).unwrap(), 0.7));
    // And her belief is as old as his sighting.
    assert_eq!(world.get::<Beliefs>(bess).unwrap().seen(HUGH), Some(10.0));
}

#[test]
fn a_tale_goes_on_being_as_old_as_the_sighting_it_came_from() {
    let (mut world, mut schedule) = world(true);
    let bess = villager(&mut world, BESS, &[HUGH]);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    let alice = villager(&mut world, ALICE, &[HUGH]);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    // Alice saw Hugh herself, later, and calm.
    saw(&mut world, alice, HUGH, 0.0, 20.0);
    chat(&mut world, &mut schedule, walter, bess);
    // Bess passes Walter's tale to Alice, whose own sighting is newer: Alice keeps hers, and
    // Bess takes it.
    chat(&mut world, &mut schedule, bess, alice);
    assert!(close(believes(&world, alice, HUGH).unwrap(), 0.0));
    assert!(close(believes(&world, bess, HUGH).unwrap(), 0.0));
}

#[test]
fn someone_known_of_and_never_seen_can_be_heard_of() {
    let (mut world, mut schedule) = world(true);
    // Bess knows there is a Hugh. Alice has never heard of him.
    let bess = villager(&mut world, BESS, &[HUGH]);
    let alice = villager(&mut world, ALICE, &[]);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    chat(&mut world, &mut schedule, walter, bess);
    chat(&mut world, &mut schedule, walter, alice);
    assert!(close(believes(&world, bess, HUGH).unwrap(), 0.7));
    assert_eq!(believes(&world, alice, HUGH), None);
}

#[test]
fn nobody_is_told_how_they_are_themselves() {
    let (mut world, mut schedule) = world(true);
    let bess = villager(&mut world, BESS, &[BESS, WALTER]);
    let walter = villager(&mut world, WALTER, &[BESS]);
    saw(&mut world, walter, BESS, 0.9, 10.0);
    chat(&mut world, &mut schedule, walter, bess);
    assert!(world.get::<Beliefs>(bess).unwrap().is_empty());
}

#[test]
fn someone_looking_at_them_keeps_their_own_impression() {
    let (mut world, mut schedule) = world(true);
    let bess = villager(&mut world, BESS, &[HUGH]);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    // Bess is looking at Hugh, whom she takes to be frightened; Walter saw him calm since.
    world
        .get_mut::<Beliefs>(bess)
        .unwrap()
        .see(&[(HUGH, afraid(0.8))], 5.0, &RATES);
    saw(&mut world, walter, HUGH, 0.0, 10.0);
    chat(&mut world, &mut schedule, walter, bess);
    assert!(close(believes(&world, bess, HUGH).unwrap(), 0.8));
}

#[test]
fn every_newer_sighting_is_passed_in_one_chat() {
    let (mut world, mut schedule) = world(true);
    let bess = villager(&mut world, BESS, &[HUGH, ALICE, WALTER]);
    let walter = villager(&mut world, WALTER, &[HUGH, ALICE]);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    saw(&mut world, walter, ALICE, 0.3, 11.0);
    chat(&mut world, &mut schedule, bess, walter);
    assert!(close(believes(&world, bess, HUGH).unwrap(), 0.7));
    assert!(close(believes(&world, bess, ALICE).unwrap(), 0.3));
}

#[test]
fn someone_without_the_part_neither_tells_nor_is_told() {
    let (mut world, mut schedule) = world(true);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    let plain = world.spawn((WorldNumber(BESS),));
    chat(&mut world, &mut schedule, walter, plain);
    chat(&mut world, &mut schedule, plain, walter);
    assert!(close(believes(&world, walter, HUGH).unwrap(), 0.7));
    assert!(world.get::<Beliefs>(plain).is_none());
}

#[test]
fn without_the_system_nothing_passes() {
    let (mut world, mut schedule) = world(false);
    let bess = villager(&mut world, BESS, &[HUGH]);
    let walter = villager(&mut world, WALTER, &[HUGH]);
    saw(&mut world, walter, HUGH, 0.7, 10.0);
    chat(&mut world, &mut schedule, walter, bess);
    assert_eq!(believes(&world, bess, HUGH), None);
}
