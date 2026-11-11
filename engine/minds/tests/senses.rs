//! Living Minds Phase 0 step 9: perception by region. What an NPC perceives is what shares its
//! region, capped at the 16 that matter most to it, and perceiving teaches it what it perceives.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::data::{KindId, WorldSchema};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{
    Census, Kind, MAX_PERCEPTS, Percepts, Player, SENSES_SET, perceive, take_census,
};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);

const NPC: KindId = KindId(0);
const STALL: KindId = KindId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "mill" }, { "name": "market" } ],
            "links": [],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

/// Regions are numbers 0 and 1. NPCs take 2 to 41, with ada 2 and bob 3. Stalls take 42 on.
fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 40 }, { "name": "stall", "max": 4 } ] }"#,
    )
    .unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada", "bob"], "stall": ["bakery"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(numbers());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// An NPC that perceives: it has `Percepts`, relationships and a known set, and is itself an NPC
/// with the given number.
fn perceiver(world: &mut World, region: RegionId, number: u32) -> Entity {
    world.spawn((
        Whereabouts(region),
        Kind(NPC),
        WorldNumber(EntityNumber(number)),
        Percepts::default(),
        Relationships::default(),
        KnownEntities::new(&numbers()),
    ))
}

/// An unnamed NPC that can be perceived and perceives nothing itself.
fn bystander(world: &mut World, region: RegionId) -> Entity {
    world.spawn((Whereabouts(region), Kind(NPC)))
}

fn seen_by(world: &World, npc: Entity) -> Vec<Entity> {
    world
        .get::<Percepts>(npc)
        .unwrap()
        .iter()
        .map(|percept| percept.entity)
        .collect()
}

fn knows(world: &World, npc: Entity, number: u32) -> bool {
    world
        .get::<KnownEntities>(npc)
        .unwrap()
        .knows(EntityNumber(number))
}

// --- the component ---

#[test]
fn an_npc_keeps_sixteen_percepts_at_most() {
    assert_eq!(MAX_PERCEPTS, 16);
    assert_eq!(size_of::<Percepts>(), 232);
    let percepts = Percepts::default();
    assert_eq!(percepts.len(), 0);
    assert!(percepts.is_empty());
    assert_eq!(percepts.iter().count(), 0);
}

// --- what is perceived ---

#[test]
fn an_npc_perceives_what_shares_its_region() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let bob = perceiver(&mut world, MARKET, 3);
    let bakery = world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(EntityNumber(42)),
    ));
    let miller = bystander(&mut world, MILL);
    schedule.run(&mut world);

    assert_eq!(seen_by(&world, ada), [bob, bakery]);
    assert_eq!(seen_by(&world, bob), [ada, bakery]);
    assert!(
        !seen_by(&world, ada).contains(&miller),
        "the mill is another region"
    );
}

#[test]
fn a_percept_says_what_was_perceived() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let bakery = world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(EntityNumber(42)),
    ));
    let stranger = bystander(&mut world, MARKET);
    let player = world.spawn((Whereabouts(MARKET), Player));
    schedule.run(&mut world);

    let percepts = world.get::<Percepts>(ada).unwrap();
    let of = |entity: Entity| {
        percepts
            .iter()
            .find(|percept| percept.entity == entity)
            .unwrap()
    };
    assert_eq!(of(bakery).kind, Some(STALL));
    assert_eq!(of(bakery).number, Some(EntityNumber(42)));
    assert!(!of(bakery).player);
    assert_eq!(of(stranger).kind, Some(NPC));
    assert_eq!(of(stranger).number, None);
    assert!(of(player).player);
    assert_eq!(of(player).kind, None);
    assert!(
        percepts.contains(bakery) && !percepts.contains(ada),
        "never itself"
    );
}

/// Something with a place and nothing to say what it is can't be perceived as anything.
#[test]
fn a_thing_with_no_kind_number_or_player_mark_is_not_perceived() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    world.spawn(Whereabouts(MARKET));
    schedule.run(&mut world);
    assert!(seen_by(&world, ada).is_empty());
}

#[test]
fn percepts_are_what_is_there_now() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let bob = perceiver(&mut world, MARKET, 3);
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), [bob]);

    world.get_mut::<Whereabouts>(bob).unwrap().0 = MILL;
    schedule.run(&mut world);
    assert!(seen_by(&world, ada).is_empty());

    world.despawn(bob);
    world.get_mut::<Whereabouts>(ada).unwrap().0 = MILL;
    schedule.run(&mut world);
    assert!(seen_by(&world, ada).is_empty());
}

/// A sleeping NPC is still there to be seen. It perceives nothing itself until it wakes.
#[test]
fn a_sleeper_is_seen_and_does_not_see() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let bob = perceiver(&mut world, MARKET, 3);
    world.sleep(bob);
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), [bob]);
    assert!(seen_by(&world, bob).is_empty());
}

// --- which sixteen ---

fn regard(world: &mut World, npc: Entity, other: Entity, trust: f32, affection: f32, fear: f32) {
    world.get_mut::<Relationships>(npc).unwrap().set(
        other,
        Regard {
            trust,
            affection,
            fear,
        },
    );
}

#[test]
fn up_to_sixteen_are_all_kept_in_a_fixed_order() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let crowd: Vec<Entity> = (0..16).map(|_| bystander(&mut world, MARKET)).collect();
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), crowd);
}

/// In a crowd the player comes first, then those the NPC regards most strongly, then the rest in
/// a fixed order.
#[test]
fn in_a_crowd_the_player_and_those_regarded_most_are_kept() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let crowd: Vec<Entity> = (0..30).map(|_| bystander(&mut world, MARKET)).collect();
    let player = world.spawn((Whereabouts(MARKET), Player));
    let (friend, feared, liked) = (crowd[29], crowd[25], crowd[20]);
    regard(&mut world, ada, friend, 0.9, 0.9, 0.0);
    regard(&mut world, ada, feared, 0.0, 0.0, 1.0);
    regard(&mut world, ada, liked, 0.1, 0.4, 0.0);
    schedule.run(&mut world);

    let seen = seen_by(&world, ada);
    assert_eq!(seen.len(), 16);
    assert_eq!(seen[..4], [player, friend, feared, liked]);
    assert_eq!(seen[4..], crowd[..12], "then the rest, as they come");
}

#[test]
fn those_regarded_most_come_first_even_when_all_fit() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let first = bystander(&mut world, MARKET);
    let friend = bystander(&mut world, MARKET);
    regard(&mut world, ada, friend, 1.0, 1.0, 0.0);
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), [friend, first]);
}

// --- perceiving teaches ---

/// The spec: perception and gossip set known-entity bits.
#[test]
fn perceiving_makes_the_perceived_and_the_place_known() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let _bob = perceiver(&mut world, MARKET, 3);
    world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(EntityNumber(42)),
    ));
    bystander(&mut world, MARKET);
    schedule.run(&mut world);

    assert!(knows(&world, ada, 1), "the market it is in");
    assert!(knows(&world, ada, 3), "bob");
    assert!(knows(&world, ada, 42), "the bakery");
    assert!(!knows(&world, ada, 0), "not the mill");
    assert!(
        !knows(&world, ada, 2),
        "perceiving others doesn't teach it itself"
    );
    assert_eq!(world.get::<KnownEntities>(ada).unwrap().count(), 3);
}

/// Only what made it into the sixteen was perceived, so only that becomes known.
#[test]
fn what_was_crowded_out_does_not_become_known() {
    let (mut world, mut schedule) = world();
    let ada = perceiver(&mut world, MARKET, 2);
    let _bob = perceiver(&mut world, MARKET, 3);
    // Sixteen ada has some regard for, which puts bob, a stranger, seventeenth.
    for _ in 0..16 {
        let acquaintance = bystander(&mut world, MARKET);
        regard(&mut world, ada, acquaintance, 0.1, 0.1, 0.0);
    }
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada).len(), 16);
    assert!(!knows(&world, ada, 3));
}

#[test]
fn an_npc_without_a_known_set_or_relationships_still_perceives() {
    let (mut world, mut schedule) = world();
    let plain = world.spawn((Whereabouts(MARKET), Kind(NPC), Percepts::default()));
    let other = bystander(&mut world, MARKET);
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, plain), [other]);
}

#[test]
fn a_schedule_without_the_entity_numbers_says_so() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(perceive.in_set(SENSES_SET));
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    assert!(problems.contains("EntityNumbers"), "{problems}");
    assert!(problems.contains("Census"), "{problems}");
}
