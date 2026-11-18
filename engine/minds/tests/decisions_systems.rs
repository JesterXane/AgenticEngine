//! Living Minds Phase 0 step 10, the systems: an NPC's `Intent`, `decide` choosing when it has
//! none, `act` applying what the game reports, and the ready-made timer that finishes actions.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doing, Intent, Outcome, act, decide, finish_on_time,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy, NpcStream};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits, settle_feelings};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const LANE: RegionId = RegionId(1);
const FIELD: RegionId = RegionId(2);
const MARKET: RegionId = RegionId(3);

const STALL: KindId = KindId(1);
const EAT: AffordanceId = AffordanceId(0);

/// Eating takes five game minutes.
const EAT_SECONDS: f64 = 300.0;
/// The drive `fed` halves in a thousand game seconds.
const FED_HALF_LIFE: f64 = 1_000.0;

/// Two ways from home to the market: by the lane, 1 + 1, or round by the field, 1.5 + 1.5.
fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "home" }, { "name": "lane" }, { "name": "field" }, { "name": "market" } ],
            "links": [
                { "between": ["home", "lane"], "cost": 1 },
                { "between": ["lane", "market"], "cost": 1 },
                { "between": ["home", "field"], "cost": 1.5 },
                { "between": ["field", "market"], "cost": 1.5 }
            ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 10 }, { "name": "stall", "max": 4 } ] }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1000 } ],
            "moods": [],
            "traits": []
        }"#,
    )
    .unwrap()
}

/// Regions are numbers 0 to 3, NPCs 4 to 13, and stalls 14 to 17: the bakery is 14, in the market.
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

const BAKERY: EntityNumber = EntityNumber(14);

fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

/// Temperatures so low the best choice is certain, so a test can say what an NPC does. One unit
/// of travel cost takes a hundred game seconds.
fn settings() -> DecisionSettings {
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
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

/// How a test's schedule is built.
#[derive(Clone, Copy, PartialEq)]
enum Loop {
    /// `act` then `decide`: the game does the finishing and the perceiving.
    Bare,
    /// The whole loop: the timer, settling, perceiving, `act`, `decide`.
    Whole,
}

fn world_with(kind: Loop, seed: u64) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(affordances());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    world.insert_resource(Census::default());
    world.insert_resource(
        Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap(),
    );
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    if kind == Loop::Whole {
        schedule.add(finish_on_time.in_set(decisions));
        schedule.add(
            settle_feelings
                .in_set(Part::Feelings.set_name())
                .after("finish_on_time"),
        );
        schedule.add(take_census.in_set(SENSES_SET).after("finish_on_time"));
        schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
        schedule.add(act.in_set(decisions).after("settle_feelings"));
        schedule.add(decide.in_set(decisions).after("act").after("perceive"));
    } else {
        schedule.add(act.in_set(decisions));
        schedule.add(decide.in_set(decisions).after("act"));
    }
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// An NPC with every part the decision layer reads, hungry (fed at 0.2), knowing its own region.
fn npc(world: &mut World, region: RegionId) -> Entity {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(region).unwrap());
    let mut drives = Drives::default();
    drives.set(0, 0.2);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    world.spawn((
        Intent::default(),
        stream,
        Whereabouts(region),
        Percepts::default(),
        drives,
        Moods::default(),
        Traits::default(),
        SettledAt(0.0),
        Relationships::default(),
        PlaceFeelings::default(),
        known,
    ))
}

/// The bakery, a stall in the market.
fn bakery(world: &mut World) -> Entity {
    world.spawn((Whereabouts(MARKET), Kind(STALL), WorldNumber(BAKERY)))
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

fn run_until(world: &mut World, schedule: &mut Schedule, seconds: f64, tick: f64) {
    let mut now = world.resource::<GameTime>().unwrap().seconds;
    while now + tick <= seconds + 1.0e-9 {
        now += tick;
        set_time(world, now);
        schedule.run(world);
    }
}

fn doing(world: &World, npc: Entity) -> Doing {
    world.get::<Intent>(npc).unwrap().doing()
}

fn fed(world: &World, npc: Entity) -> f32 {
    world.get::<Drives>(npc).unwrap().get(0)
}

/// Puts the bakery among what an NPC perceives, as `perceive` would.
fn sees(world: &mut World, npc: Entity, stall: Entity) {
    let percept = engine_minds::senses::Percept {
        entity: stall,
        number: Some(BAKERY),
        kind: Some(STALL),
        player: false,
    };
    *world.get_mut::<Percepts>(npc).unwrap() = Percepts::from_percepts([percept]);
}

// --- the component ---

/// The spec gives the commitment 64 bytes.
#[test]
fn an_intent_fits_the_specs_commitment() {
    assert!(size_of::<Intent>() <= 64, "{}", size_of::<Intent>());
    assert_eq!(Intent::default().doing(), Doing::Undecided);
    assert_eq!(Intent::default().outcome(), None);
}

#[test]
fn a_report_on_nothing_is_ignored() {
    let mut intent = Intent::default();
    intent.report(Outcome::Done);
    assert_eq!(intent.outcome(), None);
}

// --- deciding ---

#[test]
fn an_undecided_npc_chooses_the_best_thing_it_perceives() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    sees(&mut world, ada, stall);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert_eq!(
        doing(&world, ada),
        Doing::Acting {
            affordance: EAT,
            target: stall,
            since: 10.0
        }
    );
}

#[test]
fn with_nothing_worth_doing_an_npc_idles_for_a_while() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, HOME);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert_eq!(doing(&world, ada), Doing::Idle { until: 70.0 });
}

/// An NPC decides again only when it finishes, so nothing is drawn or changed meanwhile.
#[test]
fn an_npc_keeps_at_what_it_is_doing() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    sees(&mut world, ada, stall);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    let (chosen, drawn) = (
        doing(&world, ada),
        world.get::<NpcStream>(ada).unwrap().clone(),
    );
    run_until(&mut world, &mut schedule, 5_000.0, 10.0);
    assert_eq!(doing(&world, ada), chosen);
    assert_eq!(world.get::<NpcStream>(ada).unwrap(), &drawn);
    assert!(
        close(fed(&world, ada), 0.2),
        "nothing is applied until the game reports"
    );
}

#[test]
fn a_sleeping_npc_decides_nothing() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, HOME);
    world.sleep(ada);
    run_until(&mut world, &mut schedule, 600.0, 10.0);
    assert_eq!(doing(&world, ada), Doing::Undecided);
}

// --- finishing ---

#[test]
fn when_the_game_reports_done_the_effects_apply_and_it_chooses_again() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    sees(&mut world, ada, stall);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);

    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    set_time(&mut world, 20.0);
    schedule.run(&mut world);
    // 0.2 + 0.6. The drive's fade over 20 s is on a grid finer than this test's tolerance cares.
    assert!(
        (fed(&world, ada) - 0.8).abs() < 0.02,
        "{}",
        fed(&world, ada)
    );
    assert_eq!(world.get::<Intent>(ada).unwrap().outcome(), None);
    assert!(
        matches!(doing(&world, ada), Doing::Acting { since, .. } if since == 20.0),
        "still hungry enough to eat again: {:?}",
        doing(&world, ada)
    );
}

#[test]
fn a_failed_action_applies_nothing() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    sees(&mut world, ada, stall);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);

    world
        .get_mut::<Intent>(ada)
        .unwrap()
        .report(Outcome::Failed);
    set_time(&mut world, 20.0);
    schedule.run(&mut world);
    assert!(close(fed(&world, ada), 0.2));
    assert!(matches!(doing(&world, ada), Doing::Acting { since, .. } if since == 20.0));
}

/// Feelings are brought up to the present before an effect lands, so the meal isn't faded for
/// the time before it was eaten.
#[test]
fn feelings_are_settled_to_the_present_before_effects_apply() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    sees(&mut world, ada, stall);
    world.get_mut::<Drives>(ada).unwrap().set(0, 0.4);
    set_time(&mut world, 1.0);
    schedule.run(&mut world);

    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    set_time(&mut world, FED_HALF_LIFE);
    schedule.run(&mut world);
    // 0.4 halves to 0.2 over the half-life, then the meal adds 0.6.
    assert!(
        (fed(&world, ada) - 0.8).abs() < 1.0e-3,
        "{}",
        fed(&world, ada)
    );
    assert_eq!(world.get::<SettledAt>(ada), Some(&SettledAt(FED_HALF_LIFE)));
}

#[test]
fn idling_ends_by_the_clock() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, HOME);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert_eq!(doing(&world, ada), Doing::Idle { until: 70.0 });

    set_time(&mut world, 69.0);
    schedule.run(&mut world);
    assert_eq!(doing(&world, ada), Doing::Idle { until: 70.0 });

    set_time(&mut world, 70.0);
    schedule.run(&mut world);
    assert_eq!(
        doing(&world, ada),
        Doing::Idle { until: 130.0 },
        "and it chooses again"
    );
}

/// A report can't end idling early: there is nothing for the game to have done.
#[test]
fn idling_can_not_be_reported_done() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, HOME);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    set_time(&mut world, 20.0);
    schedule.run(&mut world);
    assert_eq!(doing(&world, ada), Doing::Idle { until: 70.0 });
}

#[test]
fn the_timer_finishes_an_action_when_its_seconds_are_up() {
    let (mut world, mut schedule) = world_with(Loop::Whole, 1);
    let ada = npc(&mut world, MARKET);
    bakery(&mut world);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(matches!(doing(&world, ada), Doing::Acting { since, .. } if since == 10.0));

    set_time(&mut world, 10.0 + EAT_SECONDS - 1.0);
    schedule.run(&mut world);
    assert!(fed(&world, ada) < 0.21, "not yet: {}", fed(&world, ada));

    set_time(&mut world, 10.0 + EAT_SECONDS);
    schedule.run(&mut world);
    assert!(fed(&world, ada) > 0.7, "eaten: {}", fed(&world, ada));
}

#[test]
fn an_action_fails_when_its_target_is_despawned() {
    let (mut world, mut schedule) = world_with(Loop::Whole, 1);
    let ada = npc(&mut world, MARKET);
    let stall = bakery(&mut world);
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(matches!(doing(&world, ada), Doing::Acting { target, .. } if target == stall));

    world.despawn(stall);
    set_time(&mut world, 20.0);
    schedule.run(&mut world);
    assert!(
        matches!(doing(&world, ada), Doing::Idle { .. }),
        "{:?}",
        doing(&world, ada)
    );

    run_until(&mut world, &mut schedule, 1_000.0, 10.0);
    assert!(
        fed(&world, ada) < 0.21,
        "the meal never happened: {}",
        fed(&world, ada)
    );
}

// --- going ---

/// The spec's scenario: a hungry NPC goes to the food it knows of. It knows the market and the
/// bakery there; it walks, perceives the bakery on arriving, and eats.
#[test]
fn a_hungry_npc_walks_to_food_it_knows_of_and_eats() {
    let (mut world, mut schedule) = world_with(Loop::Whole, 1);
    let ada = npc(&mut world, HOME);
    bakery(&mut world);
    {
        let known = world.get_mut::<KnownEntities>(ada).unwrap();
        known.learn(EntityNumber(u32::from(MARKET.0)));
        known.learn(BAKERY);
    }

    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    // By the lane: the next region is the lane, a cost of 1, so a hundred seconds.
    assert_eq!(
        doing(&world, ada),
        Doing::Going {
            to: MARKET,
            next: LANE,
            since: 10.0,
            seconds: 100.0
        }
    );

    run_until(&mut world, &mut schedule, 100.0, 10.0);
    assert_eq!(
        world.get::<Whereabouts>(ada),
        Some(&Whereabouts(HOME)),
        "still on the way"
    );

    run_until(&mut world, &mut schedule, 1_000.0, 10.0);
    assert_eq!(world.get::<Whereabouts>(ada), Some(&Whereabouts(MARKET)));
    assert!(fed(&world, ada) > 0.5, "it has eaten: {}", fed(&world, ada));
    assert!(
        world
            .get::<KnownEntities>(ada)
            .unwrap()
            .knows(EntityNumber(u32::from(LANE.0))),
        "and learned the lane by walking it"
    );
}

/// The showcase's "paths bend around the mill".
#[test]
fn an_npc_takes_the_way_round_a_place_it_fears() {
    let (mut world, mut schedule) = world_with(Loop::Whole, 1);
    let ada = npc(&mut world, HOME);
    bakery(&mut world);
    {
        let known = world.get_mut::<KnownEntities>(ada).unwrap();
        known.learn(EntityNumber(u32::from(MARKET.0)));
        known.learn(BAKERY);
    }
    let at = geography().at(0.0);
    world
        .get_mut::<PlaceFeelings>(ada)
        .unwrap()
        .set(LANE, -1.0, at);

    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert_eq!(
        doing(&world, ada),
        Doing::Going {
            to: MARKET,
            next: FIELD,
            since: 10.0,
            seconds: 150.0
        }
    );
    run_until(&mut world, &mut schedule, 1_000.0, 10.0);
    assert_eq!(world.get::<Whereabouts>(ada), Some(&Whereabouts(MARKET)));
    assert!(
        !world
            .get::<KnownEntities>(ada)
            .unwrap()
            .knows(EntityNumber(u32::from(LANE.0))),
        "it never set foot in the lane"
    );
}

/// Without the timer, the game moves the NPC and reports arrival.
#[test]
fn the_game_may_move_an_npc_and_report_its_arrival() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    let ada = npc(&mut world, HOME);
    world
        .get_mut::<KnownEntities>(ada)
        .unwrap()
        .learn(EntityNumber(u32::from(FIELD.0)));
    let at = geography().at(0.0);
    world
        .get_mut::<PlaceFeelings>(ada)
        .unwrap()
        .set(FIELD, 0.9, at);

    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(
        matches!(doing(&world, ada), Doing::Going { to, next, .. } if to == FIELD && next == FIELD)
    );

    run_until(&mut world, &mut schedule, 5_000.0, 10.0);
    assert!(
        matches!(doing(&world, ada), Doing::Going { .. }),
        "it waits for the game"
    );

    world.get_mut::<Whereabouts>(ada).unwrap().0 = FIELD;
    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    set_time(&mut world, 5_010.0);
    schedule.run(&mut world);
    assert!(
        !matches!(doing(&world, ada), Doing::Going { to, .. } if to == FIELD),
        "arrived, it decides afresh"
    );
}

// --- pace ---

/// An NPC chooses when it finishes, not when it is ticked: an hour of idling a minute at a time
/// is sixty choices whether it is ticked every second or every minute.
#[test]
fn how_often_an_npc_is_ticked_does_not_change_how_often_it_chooses() {
    let choices = |tick: f64| -> u32 {
        let (mut world, mut schedule) = world_with(Loop::Bare, 1);
        let ada = npc(&mut world, HOME);
        let mut count = 0;
        let mut last = doing(&world, ada);
        let mut now = 0.0;
        while now < 3_600.0 {
            now += tick;
            set_time(&mut world, now);
            schedule.run(&mut world);
            if doing(&world, ada) != last {
                count += 1;
                last = doing(&world, ada);
            }
        }
        count
    };
    let (fast, slow) = (choices(1.0), choices(60.0));
    assert!((59..=61).contains(&fast), "ticked every second: {fast}");
    assert!((59..=61).contains(&slow), "ticked every minute: {slow}");
}

#[test]
fn the_same_fixed_entropy_gives_the_same_day() {
    let run = |seed: u64| -> (Vec<Whereabouts>, Vec<f32>) {
        let (mut world, mut schedule) = world_with(Loop::Whole, seed);
        // Ordinary temperatures, so the draws matter.
        let mut warm = settings();
        warm.intent_temperature = 0.5;
        warm.target_temperature = 0.8;
        world.insert_resource(warm);
        bakery(&mut world);
        let npcs: Vec<Entity> = (0..8).map(|_| npc(&mut world, HOME)).collect();
        for &npc in &npcs {
            let known = world.get_mut::<KnownEntities>(npc).unwrap();
            for number in [0, 1, 2, 3, BAKERY.0] {
                known.learn(EntityNumber(number));
            }
        }
        run_until(&mut world, &mut schedule, 4.0 * 3_600.0, 10.0);
        (
            npcs.iter()
                .map(|&npc| *world.get::<Whereabouts>(npc).unwrap())
                .collect(),
            npcs.iter().map(|&npc| fed(&world, npc)).collect(),
        )
    };
    assert_eq!(run(7), run(7));
    assert_ne!(run(7), run(8));
}

#[test]
fn a_schedule_without_the_parts_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(act);
    schedule.add(decide.after("act"));
    schedule.add(finish_on_time.before("act"));
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    for resource in [
        "GameTime",
        "DecisionSettings",
        "Affordances",
        "Geography",
        "EntityNumbers",
        "Entropy",
        "FeelingsSchema",
        "Census",
    ] {
        assert!(problems.contains(resource), "{resource}: {problems}");
    }
}

// --- what a temperament does to choices (Nov 12) ---
//
// `DECISIONS.md`, "Living Minds, what a personality trait may multiply: all twenty-six", items
// 19 to 24. Each multiplies the decisions document's own value for the NPC that is choosing.

fn temperament(multipliers: &[(Rate, f32)]) -> Temperament {
    let mut temper = Temper::NEUTRAL;
    for &(rate, value) in multipliers {
        temper = temper.with(rate, value);
    }
    Temperament::new(TraitId(0), temper)
}

/// The settings an NPC chooses by are the document's, each multiplied by its trait's multiplier
/// for it. The two lengths of time are nobody's temperament.
#[test]
fn an_npcs_settings_are_the_documents_times_its_traits_multipliers() {
    let document = DecisionSettings {
        need: 1.0,
        idle_score: 0.2,
        idle_seconds: 60.0,
        intent_temperature: 0.1,
        target_temperature: 0.2,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 100.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    };
    assert_eq!(document.tempered(None), document);
    let own = document.tempered(Some(&temperament(&[
        (Rate::Urgency, 2.0),
        (Rate::Idleness, 0.5),
        (Rate::Impulsiveness, 3.0),
        (Rate::PlacePull, 0.5),
        (Rate::TravelReluctance, 2.0),
        (Rate::RoadCaution, 0.0),
    ])));
    assert!(close(own.need, 2.0));
    assert!(close(own.idle_score, 0.1));
    assert!(close(own.intent_temperature, 0.3));
    assert!(close(own.target_temperature, 0.6));
    assert!(close(own.place, 0.5));
    assert!(close(own.travel, 0.2));
    assert_eq!(own.fear_detour, 0.0);
    assert_eq!(own.idle_seconds, 60.0);
    assert_eq!(own.seconds_per_cost, 100.0);

    // A temperature has to stay above nothing, however steady the trait.
    let steady = document.tempered(Some(&temperament(&[(Rate::Impulsiveness, 0.0)])));
    assert!(steady.intent_temperature > 0.0 && steady.target_temperature > 0.0);
    assert!(steady.intent_temperature < 0.001);
}

/// Item 24. An NPC with no caution on the road walks through the lane it fears, where another
/// goes round by the field.
#[test]
fn road_caution_scales_how_much_fear_bends_a_route() {
    let (mut world, mut schedule) = world_with(Loop::Whole, 1);
    let (careful, reckless) = (npc(&mut world, HOME), npc(&mut world, HOME));
    bakery(&mut world);
    for walker in [careful, reckless] {
        let known = world.get_mut::<KnownEntities>(walker).unwrap();
        known.learn(EntityNumber(u32::from(MARKET.0)));
        known.learn(BAKERY);
        let at = geography().at(0.0);
        world
            .get_mut::<PlaceFeelings>(walker)
            .unwrap()
            .set(LANE, -1.0, at);
    }
    assert!(set_temperament(
        &mut world,
        reckless,
        temperament(&[(Rate::RoadCaution, 0.0)])
    ));
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(
        matches!(
            doing(&world, careful),
            Doing::Going {
                to: MARKET,
                next: FIELD,
                ..
            }
        ),
        "{:?}",
        doing(&world, careful)
    );
    assert!(
        matches!(
            doing(&world, reckless),
            Doing::Going {
                to: MARKET,
                next: LANE,
                ..
            }
        ),
        "{:?}",
        doing(&world, reckless)
    );
}

/// Item 20. Where doing nothing scores a little, a very idle NPC does nothing and a plain one
/// eats.
#[test]
fn idleness_scales_how_attractive_doing_nothing_is() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    world.resource_mut::<DecisionSettings>().unwrap().idle_score = 0.05;
    let (plain, idle) = (npc(&mut world, MARKET), npc(&mut world, MARKET));
    let stall = bakery(&mut world);
    sees(&mut world, plain, stall);
    sees(&mut world, idle, stall);
    assert!(set_temperament(
        &mut world,
        idle,
        temperament(&[(Rate::Idleness, 1_000.0)])
    ));
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(matches!(doing(&world, plain), Doing::Acting { .. }));
    assert!(
        matches!(doing(&world, idle), Doing::Idle { .. }),
        "{:?}",
        doing(&world, idle)
    );
}

/// Item 19. An NPC that unmet drives hardly push does nothing where a plain one eats, at the
/// same small score for idling.
#[test]
fn urgency_scales_how_hard_unmet_drives_push() {
    let (mut world, mut schedule) = world_with(Loop::Bare, 1);
    world.resource_mut::<DecisionSettings>().unwrap().idle_score = 0.05;
    let (plain, unhurried) = (npc(&mut world, MARKET), npc(&mut world, MARKET));
    let stall = bakery(&mut world);
    sees(&mut world, plain, stall);
    sees(&mut world, unhurried, stall);
    assert!(set_temperament(
        &mut world,
        unhurried,
        temperament(&[(Rate::Urgency, 0.0)])
    ));
    set_time(&mut world, 10.0);
    schedule.run(&mut world);
    assert!(matches!(doing(&world, plain), Doing::Acting { .. }));
    assert!(
        matches!(doing(&world, unhurried), Doing::Idle { .. }),
        "{:?}",
        doing(&world, unhurried)
    );
}
