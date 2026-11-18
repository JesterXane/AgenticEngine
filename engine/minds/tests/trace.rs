//! Living Minds Phase 0 step 15: the choice trace. Every NPC that carries one keeps its last four
//! choices, each with the four likeliest candidates and their chances, for the mind inspector.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    Action, Candidate, Choice, DecisionSettings, Doing, Intent, chances, decide, intent_chances,
    target_chances,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::trace::{ChoiceTrace, TRACED_CANDIDATES, TRACED_CHOICES};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const STALL: KindId = KindId(1);
const EAT: AffordanceId = AffordanceId(0);
const HAGGLE: AffordanceId = AffordanceId(1);

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 10 }, { "name": "stall", "max": 4 } ] }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap()
}

fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } },
            { "action": "haggle", "offered_by": "stall", "seconds": 60, "appeal": { "base": 0.1 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "market" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let (geography, world) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{ "entities": { "stall": ["bakery", "grocer"] },
             "homes": { "bakery": "market", "grocer": "market" } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// Both layers at a temperature of one, so chances are plain to work out.
fn settings() -> DecisionSettings {
    DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 1.0,
        target_temperature: 1.0,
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

fn entity(index: u32) -> Entity {
    let mut world = World::new();
    let mut last = world.spawn(Whereabouts(MARKET));
    for _ in 0..index {
        last = world.spawn(Whereabouts(MARKET));
    }
    last
}

fn eat(target: Entity, score: f32) -> Candidate {
    Candidate {
        choice: Choice::Do {
            affordance: EAT,
            target,
        },
        score,
    }
}

fn haggle(target: Entity, score: f32) -> Candidate {
    Candidate {
        choice: Choice::Do {
            affordance: HAGGLE,
            target,
        },
        score,
    }
}

fn idle(score: f32) -> Candidate {
    Candidate {
        choice: Choice::Idle,
        score,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

// --- a candidate's chance ---

/// A candidate's chance is its intent's chance times its own among that intent's targets.
#[test]
fn a_candidates_chance_is_its_intents_times_its_targets() {
    let (bakery, grocer) = (entity(0), entity(1));
    let candidates = [
        idle(0.0),
        eat(bakery, 1.0),
        eat(grocer, 0.5),
        haggle(bakery, 0.2),
    ];
    let (affordances, settings) = (affordances(), settings());
    let found = chances(&candidates, &affordances, &settings);
    assert_eq!(found.len(), candidates.len());

    let intents = intent_chances(&candidates, &affordances, &settings);
    let eating = intents
        .iter()
        .find(|(action, _)| *action == Action::Named("eat".to_owned()))
        .unwrap()
        .1;
    let targets = target_chances(
        &candidates,
        &Action::Named("eat".to_owned()),
        &affordances,
        &settings,
    );
    assert!(close(found[1], eating * targets[0].1));
    assert!(close(found[2], eating * targets[1].1));
    assert!(found[1] > found[2], "the better target is the likelier");
}

#[test]
fn the_chances_add_up_to_one() {
    let (bakery, grocer) = (entity(0), entity(1));
    let candidates = [
        idle(0.0),
        eat(bakery, 1.0),
        eat(grocer, 0.5),
        haggle(bakery, 0.2),
    ];
    let total: f32 = chances(&candidates, &affordances(), &settings())
        .iter()
        .sum();
    assert!(close(total, 1.0), "{total}");
}

#[test]
fn nothing_to_choose_from_has_no_chances() {
    assert!(chances(&[], &affordances(), &settings()).is_empty());
    let alone = chances(&[idle(0.3)], &affordances(), &settings());
    assert_eq!(alone, [1.0]);
}

// --- the trace ---

#[test]
fn a_new_trace_is_empty() {
    let trace = ChoiceTrace::default();
    assert!(trace.is_empty());
    assert_eq!(trace.len(), 0);
    assert_eq!(trace.iter().count(), 0);
}

#[test]
fn a_choice_is_recorded_with_its_likeliest_candidates() {
    let (bakery, grocer) = (entity(0), entity(1));
    let candidates = [
        idle(0.0),
        eat(bakery, 1.0),
        eat(grocer, 0.5),
        haggle(bakery, 0.2),
    ];
    let found = chances(&candidates, &affordances(), &settings());
    let mut trace = ChoiceTrace::default();
    trace.record(12.5, candidates[2].choice, &candidates, &found);

    assert_eq!(trace.len(), 1);
    let chosen = trace.iter().next().unwrap();
    assert_eq!(chosen.when, 12.5);
    assert_eq!(chosen.chose.choice, candidates[2].choice);
    assert!(close(chosen.chose.chance, found[2]));
    assert_eq!(chosen.candidates, 4);
    // Likeliest first.
    assert_eq!(chosen.likeliest.len(), 4);
    for pair in chosen.likeliest.windows(2) {
        assert!(pair[0].chance >= pair[1].chance);
    }
    assert_eq!(chosen.likeliest[0].choice, candidates[1].choice);
    let total: f32 = chosen
        .likeliest
        .iter()
        .map(|considered| considered.chance)
        .sum();
    assert!(close(total, 1.0), "{total}");
}

/// Only the four likeliest are kept, and what was chosen is kept even if it wasn't one of them.
#[test]
fn only_the_four_likeliest_are_kept_and_the_chosen_one_always_is() {
    let targets: Vec<Entity> = (0..6).map(entity).collect();
    let candidates: Vec<Candidate> = targets
        .iter()
        .enumerate()
        .map(|(at, &target)| eat(target, 1.0 - at as f32 * 0.5))
        .collect();
    let found = chances(&candidates, &affordances(), &settings());
    let mut trace = ChoiceTrace::default();
    // The least likely was drawn.
    trace.record(1.0, candidates[5].choice, &candidates, &found);

    let chosen = trace.iter().next().unwrap();
    assert_eq!(chosen.likeliest.len(), TRACED_CANDIDATES);
    assert_eq!(chosen.candidates, 6);
    for (at, considered) in chosen.likeliest.iter().enumerate() {
        assert_eq!(considered.choice, candidates[at].choice);
    }
    assert_eq!(chosen.chose.choice, candidates[5].choice);
    assert!(close(chosen.chose.chance, found[5]));
}

#[test]
fn a_trace_keeps_the_last_four_choices_newest_first() {
    let bakery = entity(0);
    let candidates = [idle(0.0), eat(bakery, 1.0)];
    let found = chances(&candidates, &affordances(), &settings());
    let mut trace = ChoiceTrace::default();
    for choice in 0..6_u32 {
        trace.record(
            f64::from(choice),
            candidates[choice as usize % 2].choice,
            &candidates,
            &found,
        );
    }
    assert_eq!(trace.len(), TRACED_CHOICES);
    let whens: Vec<f64> = trace.iter().map(|chosen| chosen.when).collect();
    assert_eq!(whens, [5.0, 4.0, 3.0, 2.0]);
    assert_eq!(
        trace.iter().next().unwrap().chose.choice,
        candidates[1].choice
    );
}

/// Every kind of choice comes back as it went in.
#[test]
fn each_kind_of_choice_is_kept_whole() {
    let stall = entity(3);
    let going = Choice::Go {
        to: RegionId(7),
        next: RegionId(2),
    };
    let candidates = [
        idle(0.0),
        haggle(stall, 0.1),
        Candidate {
            choice: going,
            score: 0.4,
        },
    ];
    let found = chances(&candidates, &affordances(), &settings());
    let mut trace = ChoiceTrace::default();
    trace.record(3.0, going, &candidates, &found);
    let chosen = trace.iter().next().unwrap();
    assert_eq!(chosen.chose.choice, going);
    for candidate in &candidates {
        assert!(
            chosen
                .likeliest
                .iter()
                .any(|considered| considered.choice == candidate.choice),
            "{:?} is missing",
            candidate.choice
        );
    }
}

/// The owner chose for every NPC to carry a trace, so its size is every NPC's cost. I estimated
/// about 150 bytes when asking; it is 296.
#[test]
fn a_trace_is_296_bytes() {
    assert_eq!(std::mem::size_of::<ChoiceTrace>(), 296);
}

// --- `decide` fills it ---

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(affordances());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A hungry NPC in the market, with or without a trace.
fn npc(world: &mut World, traced: bool) -> Entity {
    let mut drives = Drives::default();
    drives.set(0, 0.2);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let npc = world.spawn((
        Intent::default(),
        stream,
        Whereabouts(MARKET),
        Percepts::default(),
        drives,
        KnownEntities::new(&numbers()),
    ));
    if traced {
        world.insert(npc, ChoiceTrace::default());
    }
    npc
}

fn stall(world: &mut World, name: &str) -> Entity {
    let number = numbers().named(name).unwrap();
    world.spawn((Whereabouts(MARKET), Kind(STALL), WorldNumber(number)))
}

#[test]
fn deciding_records_the_choice_and_its_chances() {
    let (mut world, mut schedule) = world();
    let bakery = stall(&mut world, "bakery");
    let hungry = npc(&mut world, true);
    world.resource_mut::<GameTime>().unwrap().seconds = 4.0;
    schedule.run(&mut world);

    let trace = world.get::<ChoiceTrace>(hungry).unwrap();
    assert_eq!(trace.len(), 1);
    let chosen = trace.iter().next().unwrap();
    assert_eq!(chosen.when, 4.0);
    // Idle, eating and haggling at the one stall it perceives.
    assert_eq!(chosen.candidates, 3);
    assert_eq!(chosen.likeliest.len(), 3);
    let total: f32 = chosen
        .likeliest
        .iter()
        .map(|considered| considered.chance)
        .sum();
    assert!(close(total, 1.0), "{total}");
    // What the trace says was chosen is what the NPC is doing.
    let doing = world.get::<Intent>(hungry).unwrap().doing();
    match chosen.chose.choice {
        Choice::Idle => assert!(matches!(doing, Doing::Idle { .. })),
        Choice::Do { affordance, target } => {
            assert_eq!(target, bakery);
            assert!(
                matches!(doing, Doing::Acting { affordance: doing, .. } if doing == affordance)
            );
        }
        Choice::Go { .. } => panic!("there is nowhere to go"),
    }
    // Eating is likeliest: it is hungry, and the scores say so.
    assert_eq!(
        chosen.likeliest[0].choice,
        Choice::Do {
            affordance: EAT,
            target: bakery
        }
    );
}

/// The trace changes nothing about what is chosen: the same seed makes the same choice with it
/// and without.
#[test]
fn a_trace_does_not_change_the_choice() {
    let doing_with = |traced: bool| {
        let (mut world, mut schedule) = world();
        stall(&mut world, "bakery");
        stall(&mut world, "grocer");
        let hungry = npc(&mut world, traced);
        schedule.run(&mut world);
        world.get::<Intent>(hungry).unwrap().doing()
    };
    assert_eq!(doing_with(true), doing_with(false));
}

#[test]
fn an_npc_without_a_trace_still_decides() {
    let (mut world, mut schedule) = world();
    stall(&mut world, "bakery");
    let hungry = npc(&mut world, false);
    schedule.run(&mut world);
    assert_ne!(
        world.get::<Intent>(hungry).unwrap().doing(),
        Doing::Undecided
    );
    assert!(world.get::<ChoiceTrace>(hungry).is_none());
}
