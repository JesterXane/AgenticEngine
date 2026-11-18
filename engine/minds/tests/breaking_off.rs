//! Living Minds: breaking off part-way (decided Nov 15, `DECISIONS.md`: "always thinking", a
//! mind can switch part way through something, the restless a lot and most minds tending to
//! finish; "trees block sight, what is loud, how often a mind reconsiders": every 5 game
//! seconds, an ordinary mind breaking off only for something that clearly matters more;
//! "restlessness": the rate that says how readily). A mind in the middle of something weighs it
//! again against what else it could do every so often, with a pull to carry on that its
//! restlessness divides; it breaks off when something else is chosen. Without the decisions
//! document's `breaking_off` section nothing changes.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{BreakingOff, DecisionSettings, Doing, Intent, act, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percept, Percepts};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const STALL: KindId = KindId(1);
const HUT: KindId = KindId(2);
const EAT: AffordanceId = AffordanceId(0);
const NIBBLE: AffordanceId = AffordanceId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "market" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 4 }, { "name": "stall", "max": 2 },
                        { "name": "hut", "max": 2 } ] }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap()
}

/// Regions are number 0, NPCs 1 to 4, stalls 5 and 6 (the bakery 5), huts 7 and 8 (the hut 7).
fn numbers() -> EntityNumbers {
    let start = StartState::parse(
        r#"{ "entities": { "stall": ["bakery"], "hut": ["hut"] },
             "homes": { "bakery": "market", "hut": "market" } }"#,
        &world_schema(),
        &geography(),
    )
    .unwrap();
    EntityNumbers::new(&geography(), &world_schema(), &start)
}

/// Eating at the bakery feeds well, nibbling at the hut a little; both take long enough that
/// neither is done while a test watches.
fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } },
            { "action": "nibble", "offered_by": "hut", "seconds": 300, "drives": { "fed": 0.1 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

/// Temperatures so low the best choice is certain. With fed at 0.2, eating scores 0.6 x 0.8 =
/// 0.48 and nibbling 0.1 x 0.8 = 0.08: eating is 0.4 better.
fn settings(breaking_off: Option<BreakingOff>) -> DecisionSettings {
    DecisionSettings {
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
        breaking_off,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    }
}

fn world(breaking_off: Option<BreakingOff>) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings(breaking_off));
    world.insert_resource(affordances());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(act.in_set(decisions));
    schedule.add(decide.in_set(decisions).after("act"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A hungry NPC in the market, nibbling at the hut since game time 0, with the bakery and the
/// hut in sight.
fn nibbler(world: &mut World) -> (Entity, Entity, Entity) {
    let bakery = world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(EntityNumber(5)),
    ));
    let hut = world.spawn((Whereabouts(MARKET), Kind(HUT), WorldNumber(EntityNumber(7))));
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(MARKET).unwrap());
    let mut drives = Drives::default();
    drives.set(0, 0.2);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let percepts = Percepts::from_percepts([
        Percept {
            entity: bakery,
            number: Some(EntityNumber(5)),
            kind: Some(STALL),
            player: false,
        },
        Percept {
            entity: hut,
            number: Some(EntityNumber(7)),
            kind: Some(HUT),
            player: false,
        },
    ]);
    let npc = world.spawn((
        Intent::new(Doing::Acting {
            affordance: NIBBLE,
            target: hut,
            since: 0.0,
        }),
        stream,
        Whereabouts(MARKET),
        percepts,
        drives,
        Moods::default(),
        Traits::default(),
        SettledAt(0.0),
        Relationships::default(),
        PlaceFeelings::default(),
        known,
    ));
    (npc, bakery, hut)
}

fn restless(world: &mut World, npc: Entity, restlessness: f32) {
    let temper = Temper::NEUTRAL.with(Rate::Restlessness, restlessness);
    assert!(set_temperament(
        world,
        npc,
        Temperament::new(TraitId(0), temper)
    ));
}

/// Runs a step every second up to `seconds`.
fn run_to(world: &mut World, schedule: &mut Schedule, seconds: u32) {
    let from = world.resource::<GameTime>().unwrap().seconds as u32;
    for second in from + 1..=seconds {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(second);
        schedule.run(world);
    }
}

fn doing(world: &World, npc: Entity) -> Doing {
    world.get::<Intent>(npc).unwrap().doing()
}

const EVERY_FIVE: f64 = 5.0;

// --- the decisions document ---

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "decisions" && error.path == path)
}

const DOCUMENT: &str = r#"{ "need": 1, "idle_score": 0, "idle_seconds": 60,
    "intent_temperature": 0.5, "target_temperature": 0.8, "place": 1, "travel": 0.1,
    "fear_detour": 3, "seconds_per_cost": 100 BREAKING }"#;

#[test]
fn the_decisions_document_may_say_how_minds_break_off() {
    let read = DecisionSettings::parse(&DOCUMENT.replace(
        "BREAKING",
        r#", "breaking_off": { "every_seconds": 5, "carry_on": 0.6 }"#,
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(
        read.breaking_off,
        Some(BreakingOff {
            every_seconds: 5.0,
            carry_on: 0.6,
            at_most: None,
        })
    );
    assert_eq!(
        DecisionSettings::parse(&DOCUMENT.replace("BREAKING", ""))
            .unwrap()
            .breaking_off,
        None
    );
    let errors = DecisionSettings::parse(&DOCUMENT.replace(
        "BREAKING",
        r#", "breaking_off": { "every_seconds": 0, "carry_on": -1, "often": 2 }"#,
    ))
    .unwrap_err();
    for path in [
        "breaking_off.every_seconds",
        "breaking_off.carry_on",
        "breaking_off.often",
    ] {
        assert!(has(&errors, path), "{path}: {errors:#?}");
    }
    let errors = DecisionSettings::parse(
        &DOCUMENT.replace("BREAKING", r#", "breaking_off": { "carry_on": 1 }"#),
    )
    .unwrap_err();
    assert!(has(&errors, "breaking_off.every_seconds"), "{errors:#?}");
}

// --- breaking off ---

#[test]
fn without_breaking_off_a_mind_keeps_at_what_it_is_doing() {
    let (mut world, mut schedule) = world(None);
    let (npc, _, hut) = nibbler(&mut world);
    run_to(&mut world, &mut schedule, 30);
    assert_eq!(
        doing(&world, npc),
        Doing::Acting {
            affordance: NIBBLE,
            target: hut,
            since: 0.0
        }
    );
    assert_eq!(world.get::<Intent>(npc).unwrap().weighings(), 0);
}

#[test]
fn every_few_seconds_a_mind_weighs_what_it_is_doing_and_breaks_off_for_something_better() {
    let (mut world, mut schedule) = world(Some(BreakingOff {
        every_seconds: EVERY_FIVE,
        carry_on: 0.0,
        at_most: None,
    }));
    let (npc, bakery, hut) = nibbler(&mut world);
    run_to(&mut world, &mut schedule, 4);
    assert_eq!(
        doing(&world, npc),
        Doing::Acting {
            affordance: NIBBLE,
            target: hut,
            since: 0.0
        }
    );
    // Five seconds in, it weighs nibbling again, and goes to eat.
    run_to(&mut world, &mut schedule, 5);
    assert_eq!(
        doing(&world, npc),
        Doing::Acting {
            affordance: EAT,
            target: bakery,
            since: 5.0
        }
    );
    let intent = world.get::<Intent>(npc).unwrap();
    assert_eq!((intent.weighings(), intent.broken_off()), (1, 1));
    // It weighs eating in its turn, five seconds on, and keeps at it.
    run_to(&mut world, &mut schedule, 20);
    let intent = world.get::<Intent>(npc).unwrap();
    assert_eq!(intent.doing().since(), Some(5.0));
    assert_eq!((intent.weighings(), intent.broken_off()), (4, 1));
}

#[test]
fn the_pull_to_carry_on_keeps_an_ordinary_mind_at_it_and_the_restless_break_off() {
    // A pull of 0.5 outweighs eating's 0.4 better; divided by the square root of a
    // restlessness of 2 (decided Nov 15, "the pull to carry on"), 0.354, it doesn't. Until that
    // answer it was divided by restlessness itself, and the test's pull was 0.6.
    let breaking = Some(BreakingOff {
        every_seconds: EVERY_FIVE,
        carry_on: 0.5,
        at_most: None,
    });
    let (mut world, mut schedule) = world(breaking);
    let (ordinary, _, hut) = nibbler(&mut world);
    let (fidget, _, _) = nibbler(&mut world);
    restless(&mut world, fidget, 2.0);
    run_to(&mut world, &mut schedule, 30);
    assert_eq!(
        doing(&world, ordinary),
        Doing::Acting {
            affordance: NIBBLE,
            target: hut,
            since: 0.0
        }
    );
    let kept = world.get::<Intent>(ordinary).unwrap();
    assert_eq!((kept.weighings(), kept.broken_off()), (6, 0));
    assert!(
        matches!(
            doing(&world, fidget),
            Doing::Acting {
                affordance: EAT,
                ..
            }
        ),
        "{:?}",
        doing(&world, fidget)
    );
}

/// The steadiest break off rarely, for something that matters a lot (decided Nov 15, "the
/// steadiest"): the pull never exceeds the ceiling.
#[test]
fn the_pull_to_carry_on_never_exceeds_its_ceiling() {
    // A steady mind (restlessness 0.5) pulled by 0.35 / 0.707 = 0.495 keeps nibbling against
    // eating's 0.4 better; with the pull kept to 0.35 it goes to eat.
    for (at_most, breaks) in [(None, false), (Some(0.35), true)] {
        let (mut world, mut schedule) = world(Some(BreakingOff {
            every_seconds: EVERY_FIVE,
            carry_on: 0.35,
            at_most,
        }));
        let (steady, _, _) = nibbler(&mut world);
        restless(&mut world, steady, 0.5);
        run_to(&mut world, &mut schedule, 10);
        let ate = matches!(
            doing(&world, steady),
            Doing::Acting {
                affordance: EAT,
                ..
            }
        );
        assert_eq!(ate, breaks, "{at_most:?}: {:?}", doing(&world, steady));
    }
}

#[test]
fn the_ceiling_may_be_left_out_and_is_above_0() {
    let read = DecisionSettings::parse(&DOCUMENT.replace(
        "BREAKING",
        r#", "breaking_off": { "every_seconds": 5, "carry_on": 1.2, "at_most": 1.6 }"#,
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(read.breaking_off.unwrap().at_most, Some(1.6));
    let errors = DecisionSettings::parse(&DOCUMENT.replace(
        "BREAKING",
        r#", "breaking_off": { "every_seconds": 5, "carry_on": 1.2, "at_most": 0 }"#,
    ))
    .unwrap_err();
    assert!(has(&errors, "breaking_off.at_most"), "{errors:#?}");
}
