//! Living Minds: what an NPC's temperament does to how an event lands, to its memories and to
//! what its actions give it (`DECISIONS.md`, "Living Minds, what a personality trait may
//! multiply: all twenty-six", items 5 to 9, 25 and 26). The multipliers themselves and the four
//! fade rates are in `tests/temperament.rs`.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, Outcome, act, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember};
use engine_minds::events::{EventKinds, Happened, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const STALL: KindId = KindId(1);

// Drives and moods, in the feelings document's order.
const FED: usize = 0;
const RESTED: usize = 1;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "market" }, { "name": "mill" } ],
            "links": [],
            "place_feelings": { "half_life_seconds": 1000000000 }
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 4 }, { "name": "stall", "max": 2 } ] }"#,
    )
    .unwrap()
}

/// Nothing fades, so each test sees only what an event or an action did.
fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [
                { "name": "fed", "rate_per_second": 0 },
                { "name": "rested", "rate_per_second": 0 }
            ],
            "moods": [
                { "name": "afraid", "rate_per_second": 0 },
                { "name": "cheerful", "rate_per_second": 0 }
            ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let (geography, world) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{ "entities": { "stall": ["bakery"] }, "homes": { "bakery": "market" } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

fn kinds() -> EventKinds {
    EventKinds::parse(
        r#"{ "events": [
            { "name": "wolf_attack", "place_feeling": -0.8, "moods": { "afraid": 0.6 }, "salience": 0.4 },
            { "name": "fair", "place_feeling": 0.3, "moods": { "cheerful": 0.4 }, "salience": 0.3 }
        ] }"#,
        &feelings(),
    )
    .unwrap()
}

/// A meal fills and cheers, and costs a little rest.
fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            {
                "action": "eat", "offered_by": "stall", "seconds": 30,
                "drives": { "fed": 0.3, "rested": -0.2 },
                "moods": { "cheerful": 0.2 }
            }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.005
}

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(geography());
    world.insert_resource(feelings());
    world.insert_resource(numbers());
    world.insert_resource(kinds());
    world.insert_resource(affordances());
    world.insert_resource(EpisodeSettings {
        rate_per_second: 0.0,
        consolidation: 0.5,
    });
    world.insert_resource(Census::default());
    world.insert_resource(DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 0.01,
        target_temperature: 0.01,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 100.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    });
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(witness.in_set(SENSES_SET).after("take_census"));
    schedule.add(remember.in_set(Part::Episodes.set_name()).after("witness"));
    schedule.add(perceive.in_set(SENSES_SET).after("remember"));
    schedule.add(act.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("act"));
    schedule.build(&mut world).unwrap();
    world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(numbers().named("bakery").unwrap()),
    ));
    (world, schedule)
}

/// An NPC in `region` with every part these tests touch, and the multipliers given.
fn npc(world: &mut World, region: RegionId, multipliers: &[(Rate, f32)]) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let mut drives = Drives::default();
    drives.set(FED, 0.4);
    drives.set(RESTED, 0.8);
    let npc = world.spawn((
        Intent::default(),
        stream,
        Whereabouts(region),
        Percepts::default(),
        drives,
        Moods::default(),
        SettledAt(0.0),
        PlaceFeelings::default(),
        Episodes::default(),
    ));
    if !multipliers.is_empty() {
        let mut temper = Temper::NEUTRAL;
        for &(rate, value) in multipliers {
            temper = temper.with(rate, value);
        }
        assert!(set_temperament(
            world,
            npc,
            Temperament::new(TraitId(0), temper)
        ));
    }
    npc
}

fn wolf_attack() -> Happened {
    Happened::of_kind(kinds().kind("wolf_attack").unwrap(), MILL)
}

fn fair() -> Happened {
    Happened::of_kind(kinds().kind("fair").unwrap(), MILL)
}

fn feeling(world: &World, npc: Entity, region: RegionId) -> f32 {
    world
        .get::<PlaceFeelings>(npc)
        .unwrap()
        .feeling(region, geography().at(0.0))
}

fn mood(world: &World, npc: Entity, index: usize) -> f32 {
    world.get::<Moods>(npc).unwrap().get(index)
}

fn drive(world: &World, npc: Entity, index: usize) -> f32 {
    world.get::<Drives>(npc).unwrap().get(index)
}

fn memories(world: &World, npc: Entity) -> Vec<Episode> {
    world.get::<Episodes>(npc).unwrap().iter().collect()
}

// --- how an event lands ---

/// Item 5. A fearless NPC takes half the fright from the wolf; a fearful one takes more, and no
/// feeling goes past -1.
#[test]
fn fright_scales_what_a_frightening_event_does_to_the_place() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let fearless = npc(&mut world, MILL, &[(Rate::Fright, 0.5)]);
    let fearful = npc(&mut world, MILL, &[(Rate::Fright, 2.0)]);
    let content = npc(&mut world, MILL, &[(Rate::Comfort, 2.0)]);
    world.send_message(wolf_attack());
    schedule.run(&mut world);
    assert!(close(feeling(&world, plain, MILL), -0.8));
    assert!(close(feeling(&world, fearless, MILL), -0.4));
    assert!(close(feeling(&world, fearful, MILL), -1.0));
    assert!(
        close(feeling(&world, content, MILL), -0.8),
        "comfort is another multiplier"
    );
}

/// Item 6. Comfort scales what a pleasant event does, and fright doesn't touch it.
#[test]
fn comfort_scales_what_a_pleasant_event_does_to_the_place() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let easily_pleased = npc(&mut world, MILL, &[(Rate::Comfort, 2.0)]);
    let fearless = npc(&mut world, MILL, &[(Rate::Fright, 0.5)]);
    world.send_message(fair());
    schedule.run(&mut world);
    assert!(close(feeling(&world, plain, MILL), 0.3));
    assert!(close(feeling(&world, easily_pleased, MILL), 0.6));
    assert!(close(feeling(&world, fearless, MILL), 0.3));
}

/// Item 7. Mood swing scales how much an event changes its moods.
#[test]
fn mood_swing_scales_what_an_event_does_to_moods() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let even = npc(&mut world, MILL, &[(Rate::MoodSwing, 0.5)]);
    world.send_message(wolf_attack());
    world.send_message(fair());
    schedule.run(&mut world);
    assert!(close(mood(&world, plain, AFRAID), 0.6));
    assert!(close(mood(&world, plain, CHEERFUL), 0.4));
    assert!(close(mood(&world, even, AFRAID), 0.3));
    assert!(close(mood(&world, even, CHEERFUL), 0.2));
}

// --- memories ---

/// Item 8. Vividness scales how intense a memory an event leaves, up to 1. At nothing, the
/// event isn't remembered at all.
#[test]
fn vividness_scales_the_memory_an_event_leaves() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let vivid = npc(&mut world, MILL, &[(Rate::Vividness, 2.0)]);
    let searing = npc(&mut world, MILL, &[(Rate::Vividness, 5.0)]);
    let forgetful = npc(&mut world, MILL, &[(Rate::Vividness, 0.0)]);
    world.send_message(wolf_attack());
    schedule.run(&mut world);
    assert!(close(memories(&world, plain)[0].intensity, 0.4));
    assert!(close(memories(&world, vivid)[0].intensity, 0.8));
    assert!(close(memories(&world, searing)[0].intensity, 1.0));
    assert!(memories(&world, forgetful).is_empty());
}

/// A memory holds how the event felt to the NPC that has it: a fearless NPC's memory of the
/// wolf is of half the fright.
#[test]
fn a_memory_feels_as_the_event_felt_to_the_npc() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let fearless = npc(&mut world, MILL, &[(Rate::Fright, 0.5)]);
    world.send_message(wolf_attack());
    schedule.run(&mut world);
    assert!(close(memories(&world, plain)[0].felt, -0.8));
    assert!(close(memories(&world, fearless)[0].felt, -0.4));
}

/// Eight memories, the faintest of them a mild fright at the market, so the wolf pushes it out.
fn full_of_memories(world: &mut World, npc: Entity) {
    let episodes = world.get_mut::<Episodes>(npc).unwrap();
    for number in 0..8 {
        let faintest = number == 0;
        episodes.admit(
            Episode {
                what: None,
                place: if faintest { MARKET } else { MILL },
                who: Some(EntityNumber(100 + number)),
                felt: -0.5,
                intensity: if faintest { 0.2 } else { 0.5 },
                when: 0.0,
            },
            0.0,
            0.0,
        );
    }
}

/// Item 9. Residue scales how much of a pushed-out memory settles into feeling about its place:
/// here 0.2 of intensity x 0.5 consolidation x a fright of 0.5, which is 0.05.
#[test]
fn residue_scales_what_a_pushed_out_memory_leaves_behind() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MILL, &[]);
    let brooding = npc(&mut world, MILL, &[(Rate::Residue, 2.0)]);
    let unmarked = npc(&mut world, MILL, &[(Rate::Residue, 0.0)]);
    for npc in [plain, brooding, unmarked] {
        full_of_memories(&mut world, npc);
    }
    world.send_message(wolf_attack());
    schedule.run(&mut world);
    for npc in [plain, brooding, unmarked] {
        assert_eq!(memories(&world, npc).len(), 8);
        assert!(
            memories(&world, npc).iter().all(|held| held.place == MILL),
            "the market memory was pushed out"
        );
    }
    assert!(close(feeling(&world, plain, MARKET), -0.05));
    assert!(close(feeling(&world, brooding, MARKET), -0.1));
    assert!(close(feeling(&world, unmarked, MARKET), 0.0));
}

// --- what actions give ---

/// Has each NPC choose the meal, reports it done, and applies it.
fn eat(world: &mut World, schedule: &mut Schedule, diners: &[Entity]) {
    schedule.run(world);
    for &diner in diners {
        assert!(matches!(
            world.get::<Intent>(diner).unwrap().doing(),
            Doing::Acting { .. }
        ));
        world
            .get_mut::<Intent>(diner)
            .unwrap()
            .report(Outcome::Done);
    }
    schedule.run(world);
}

/// Item 25. Satisfaction scales what an action restores of its drives. What an action costs is
/// not scaled.
#[test]
fn satisfaction_scales_what_an_action_restores() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MARKET, &[]);
    let easily_filled = npc(&mut world, MARKET, &[(Rate::Satisfaction, 2.0)]);
    eat(&mut world, &mut schedule, &[plain, easily_filled]);
    assert!(close(drive(&world, plain, FED), 0.7));
    assert!(close(drive(&world, plain, RESTED), 0.6));
    assert!(close(drive(&world, easily_filled, FED), 1.0));
    assert!(
        close(drive(&world, easily_filled, RESTED), 0.6),
        "the cost is the same"
    );
}

/// Item 26. Mood from actions scales what an action does to its moods, and mood swing, which
/// is about events, doesn't.
#[test]
fn action_mood_scales_what_an_action_does_to_moods() {
    let (mut world, mut schedule) = world();
    let plain = npc(&mut world, MARKET, &[]);
    let hearty = npc(&mut world, MARKET, &[(Rate::ActionMood, 2.0)]);
    let even = npc(&mut world, MARKET, &[(Rate::MoodSwing, 0.5)]);
    eat(&mut world, &mut schedule, &[plain, hearty, even]);
    assert!(close(mood(&world, plain, CHEERFUL), 0.2));
    assert!(close(mood(&world, hearty, CHEERFUL), 0.4));
    assert!(close(mood(&world, even, CHEERFUL), 0.2));
}
