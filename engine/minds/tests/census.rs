//! Living Minds Phase 0 step 11, part 1: the census. Under the ECS's band rates a rated system's
//! visit skips chunks that aren't due, so a system that looks across NPCs can't find them by
//! visiting. One unrated system lists who is where, and the rated ones read the list.

use engine_ecs::bundle::ConstShared;
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, Rates};
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::{World, WorldConfig};
use engine_minds::Part;
use engine_minds::data::{KindId, WorldSchema};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::gossip::{ChattedAt, GossipSettings, GossipTally, socialize};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts, Player, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);
const NPC: KindId = KindId(0);

/// Near minds tick ten times a second and Mid minds once, as decided. Far minds sleep.
fn mind_rates() -> Rates {
    Rates::hz(10, 1, 0)
}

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

/// Regions are numbers 0 and 1; NPCs take 2 on, with ada 2 and bob 3.
fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 40 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada", "bob"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// A world stepping sixty times a second, as the band rates need to know.
fn sixty_hz_world() -> World {
    World::with_config(WorldConfig {
        step_hz: 60,
        ..WorldConfig::default()
    })
    .unwrap()
}

// --- the census ---

#[test]
fn the_census_lists_everything_with_a_whereabouts() {
    let mut world = World::new();
    world.insert_resource(Census::default());
    let ada = world.spawn((Whereabouts(MARKET), Kind(NPC), WorldNumber(EntityNumber(2))));
    let player = world.spawn((Whereabouts(MILL), Player));
    let gossip = world.spawn((Whereabouts(MARKET), ChattedAt(0.0)));
    let sleeper = world.spawn((Whereabouts(MARKET), Kind(NPC)));
    world.sleep(sleeper);

    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);

    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.all().len(), 4);
    let of = |entity: Entity| {
        *census
            .all()
            .iter()
            .find(|present| present.entity == entity)
            .unwrap()
    };
    assert_eq!(of(ada).region, MARKET);
    assert_eq!(of(ada).number, Some(EntityNumber(2)));
    assert_eq!(of(ada).kind, Some(NPC));
    assert!(!of(ada).player && !of(ada).asleep && !of(ada).gossips);
    assert!(of(player).player);
    assert_eq!(of(player).region, MILL);
    assert!(of(gossip).gossips);
    assert!(of(sleeper).asleep, "a sleeper is still there");

    assert_eq!(census.entity_of(EntityNumber(2)), Some(ada));
    assert_eq!(census.entity_of(EntityNumber(3)), None);
    assert_eq!(census.in_region(MARKET).count(), 3);
    assert_eq!(census.in_region(MILL).count(), 1);
}

#[test]
fn the_census_is_taken_afresh_each_step() {
    let mut world = World::new();
    world.insert_resource(Census::default());
    let ada = world.spawn((Whereabouts(MARKET), Kind(NPC)));
    let mut schedule = Schedule::new();
    schedule.add(take_census);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert_eq!(world.resource::<Census>().unwrap().all().len(), 1);

    world.get_mut::<Whereabouts>(ada).unwrap().0 = MILL;
    world.spawn((Whereabouts(MARKET), Kind(NPC)));
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.all().len(), 2);
    assert_eq!(census.in_region(MILL).next().unwrap().entity, ada);
}

// --- perception under band rates ---

/// A Near mind and a Mid mind sit in different chunks, which are due on different steps. Each
/// still perceives the other: the list of who is there doesn't depend on whose turn it is.
#[test]
fn under_band_rates_an_npc_perceives_those_in_other_bands() {
    let mut world = sixty_hz_world();
    world.insert_resource(numbers());
    world.insert_resource(Census::default());
    let perceiver = |world: &mut World, band: Band, number: u32| {
        world.spawn((
            Whereabouts(MARKET),
            Kind(NPC),
            WorldNumber(EntityNumber(number)),
            Percepts::default(),
            KnownEntities::new(&numbers()),
            ConstShared::new(band),
        ))
    };
    let near = perceiver(&mut world, Band::High, 2);
    let mid = perceiver(&mut world, Band::Medium, 3);

    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(
        perceive
            .in_set(SENSES_SET)
            .after("take_census")
            .tick_rates(mind_rates()),
    );
    schedule.build(&mut world).unwrap();
    // A second of steps: the Mid chunk comes due once in it.
    for _ in 0..60 {
        schedule.run(&mut world);
    }

    assert!(world.get::<Percepts>(near).unwrap().contains(mid));
    assert!(world.get::<Percepts>(mid).unwrap().contains(near));
    assert!(
        world
            .get::<KnownEntities>(mid)
            .unwrap()
            .knows(EntityNumber(2))
    );
}

// --- gossip under band rates, and with sleepers ---

fn talkative() -> GossipSettings {
    GossipSettings {
        chats_per_hour: 6.0,
        stranger_affection: 0.5,
        stranger_trust: 0.3,
        strength: 0.5,
        noise: 0.2,
        share_chance: 1.0,
        calming: 1.0,
        rumour: None,
    }
}

/// A world with gossip's resources, the census and the gossip system, rated as minds are.
fn gossiping_world() -> (World, Schedule) {
    let mut world = sixty_hz_world();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(talkative());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    world.insert_resource(GossipTally::default());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(
        socialize
            .in_set(Part::Gossip.set_name())
            .after("take_census")
            .tick_rates(mind_rates()),
    );
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A gossiper in the market that knows of the market.
fn gossiper(world: &mut World) -> Entity {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(MARKET).unwrap());
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    world.spawn((
        Whereabouts(MARKET),
        ChattedAt(0.0),
        stream,
        PlaceFeelings::default(),
        known,
        Relationships::default(),
    ))
}

fn fear_the_mill(world: &mut World, npc: Entity) {
    let at = geography().at(0.0);
    world
        .get_mut::<KnownEntities>(npc)
        .unwrap()
        .learn(EntityNumber(0));
    world
        .get_mut::<PlaceFeelings>(npc)
        .unwrap()
        .set(MILL, -0.9, at);
}

fn mill_feeling(world: &World, npc: Entity) -> f32 {
    world
        .get::<PlaceFeelings>(npc)
        .unwrap()
        .feeling(MILL, geography().at(0.0))
}

/// Ten game hours, a game minute to a step.
fn run_ten_hours(world: &mut World, schedule: &mut Schedule) {
    for step in 1..=600 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) * 60.0;
        schedule.run(world);
    }
}

#[test]
fn under_band_rates_gossip_crosses_bands() {
    let (mut world, mut schedule) = gossiping_world();
    let witness = gossiper(&mut world);
    let listener = gossiper(&mut world);
    world.set_const_shared(witness, Band::High);
    world.set_const_shared(listener, Band::Medium);
    fear_the_mill(&mut world, witness);

    run_ten_hours(&mut world, &mut schedule);

    assert!(world.resource::<GossipTally>().unwrap().chats > 0);
    assert!(
        mill_feeling(&world, listener) < -0.1,
        "{}",
        mill_feeling(&world, listener)
    );
}

/// The owner's choice for Far minds: a sleeper can be a chat partner, and stays asleep. Its own
/// chat clock doesn't run while it sleeps.
#[test]
fn a_sleeper_hears_gossip_and_stays_asleep() {
    let (mut world, mut schedule) = gossiping_world();
    let witness = gossiper(&mut world);
    let sleeper = gossiper(&mut world);
    fear_the_mill(&mut world, witness);
    world.sleep(sleeper);

    run_ten_hours(&mut world, &mut schedule);

    assert!(world.resource::<GossipTally>().unwrap().chats > 0);
    assert!(world.is_asleep(sleeper));
    assert!(
        mill_feeling(&world, sleeper) < -0.1,
        "{}",
        mill_feeling(&world, sleeper)
    );
    assert!(
        world
            .get::<KnownEntities>(sleeper)
            .unwrap()
            .knows(EntityNumber(0))
    );
    assert_eq!(
        world.get::<ChattedAt>(sleeper),
        Some(&ChattedAt(0.0)),
        "its own clock waits for it to wake"
    );
}

/// Two sleepers start nothing between them: someone has to be awake to start a chat.
#[test]
fn two_sleepers_do_not_chat() {
    let (mut world, mut schedule) = gossiping_world();
    let (a, b) = (gossiper(&mut world), gossiper(&mut world));
    fear_the_mill(&mut world, a);
    world.sleep(a);
    world.sleep(b);
    run_ten_hours(&mut world, &mut schedule);
    assert_eq!(world.resource::<GossipTally>().unwrap().chats, 0);
    assert_eq!(mill_feeling(&world, b), 0.0);
}

/// The rates are in force in these tests: a Mid mind's percepts are a second old at worst and a
/// Near mind's a tenth. After the Near one walks off, it stops perceiving the Mid one within six
/// steps, while the Mid one still holds the percept it took at its last tick.
#[test]
fn a_mid_mind_perceives_once_a_second_and_a_near_mind_ten_times() {
    let mut world = sixty_hz_world();
    world.insert_resource(numbers());
    world.insert_resource(Census::default());
    let perceiver = |world: &mut World, band: Band| {
        world.spawn((
            Whereabouts(MARKET),
            Kind(NPC),
            Percepts::default(),
            ConstShared::new(band),
        ))
    };
    let near = perceiver(&mut world, Band::High);
    let mid = perceiver(&mut world, Band::Medium);

    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(
        perceive
            .in_set(SENSES_SET)
            .after("take_census")
            .tick_rates(mind_rates()),
    );
    schedule.build(&mut world).unwrap();

    // Step until the Mid mind's one tick in the second has just happened.
    let mut steps = 0;
    while !world.get::<Percepts>(mid).unwrap().contains(near) {
        schedule.run(&mut world);
        steps += 1;
        assert!(steps <= 60, "a Mid mind ticks within a second");
    }
    assert!(world.get::<Percepts>(near).unwrap().contains(mid) || steps < 6);

    world.get_mut::<Whereabouts>(near).unwrap().0 = MILL;
    for _ in 0..6 {
        schedule.run(&mut world);
    }
    assert!(
        !world.get::<Percepts>(near).unwrap().contains(mid),
        "the Near mind has ticked since it left"
    );
    assert!(
        world.get::<Percepts>(mid).unwrap().contains(near),
        "the Mid mind hasn't ticked again yet"
    );

    for _ in 0..60 {
        schedule.run(&mut world);
    }
    assert!(
        !world.get::<Percepts>(mid).unwrap().contains(near),
        "now it has"
    );
}
