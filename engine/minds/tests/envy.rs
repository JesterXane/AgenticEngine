//! Living Minds Phase 1 step 2d, build 3, third part: envy's change to mood. Each time a
//! villager chooses what to do it loses cheer by a cost times its gap to the one it sees most
//! better off (the owner's rule and number, Nov 14; `DECISIONS.md`, "organic events, build 3:
//! envy's cost").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Intent, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::Whereabouts;
use engine_minds::senses::{
    Census, Kind, Percepts, SENSES_SET, Shown, perceive, show_minds, take_census,
};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const FED: usize = 0;
const RESTED: usize = 1;
const COMPANY: usize = 3;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "rested", "rate_per_second": 0 },
                        { "name": "busy", "rate_per_second": 0 },
                        { "name": "company", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 6 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// The village's envy as the owner chose it: 0.05 of cheer for the gap to the one most better
/// off, in how fed, how rested and how cheerful. Nothing is offered, so every villager idles.
const VILLAGE_ENVY: &str = r#"{ "affordances": [],
    "envy": { "mood": "cheerful", "cost": 0.05,
              "drives": { "fed": 1, "rested": 1 }, "moods": { "cheerful": 1 } } }"#;

fn parsed(text: &str) -> Affordances {
    Affordances::parse(text, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn settings() -> DecisionSettings {
    DecisionSettings {
        need: 1.4,
        idle_score: 0.15,
        idle_seconds: 6.0,
        intent_temperature: 0.01,
        target_temperature: 0.01,
        place: 1.0,
        travel: 0.15,
        fear_detour: 8.0,
        seconds_per_cost: 12.0,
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

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "affordances" && error.path == path)
}

fn drives(fed: f32, rested: f32) -> Drives {
    let mut drives = Drives::default();
    drives.set(FED, fed);
    drives.set(RESTED, rested);
    drives.set(2, 1.0);
    drives.set(COMPANY, 1.0);
    drives
}

fn moods(afraid: f32, cheerful: f32) -> Moods {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, cheerful);
    moods
}

fn shown(fed: f32, rested: f32, cheerful: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.drives[FED] = fed;
    shown.drives[RESTED] = rested;
    shown.moods[CHEERFUL] = cheerful;
    shown
}

// --- the document ---

#[test]
fn the_affordances_document_may_say_what_envy_costs() {
    let acts = parsed(VILLAGE_ENVY);
    let envy = acts.envy().expect("the village's envy");
    assert_eq!(envy.mood, CHEERFUL);
    assert_eq!(envy.cost, 0.05);
    assert_eq!(envy.drives[FED], 1.0);
    assert_eq!(envy.drives[RESTED], 1.0);
    assert_eq!(envy.drives[COMPANY], 0.0);
    assert_eq!(envy.moods[CHEERFUL], 1.0);
    assert_eq!(envy.moods[AFRAID], 0.0);
    // Envy looks at others, so their state has to be seen.
    assert!(acts.reads_others());
}

#[test]
fn a_document_that_says_nothing_of_envy_has_none() {
    let acts = parsed(r#"{ "affordances": [] }"#);
    assert!(acts.envy().is_none());
    assert!(!acts.reads_others());
}

#[test]
fn every_problem_in_envy_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [],
             "envy": { "mood": "fed", "cost": -1, "drives": { "cheerful": 1 },
                       "moods": { "afraid": "yes" }, "traits": {} } }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "envy.mood",
        "envy.cost",
        "envy.drives.cheerful",
        "envy.moods.afraid",
        "envy.traits",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 5, "{errors:#?}");
    // The mood and the cost have to be given, and envy has to be an object.
    let errors = Affordances::parse(
        r#"{ "affordances": [], "envy": {} }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    assert!(
        has(&errors, "envy.mood") && has(&errors, "envy.cost"),
        "{errors:#?}"
    );
    let errors = Affordances::parse(
        r#"{ "affordances": [], "envy": 3 }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    assert!(has(&errors, "envy"), "{errors:#?}");
}

// --- the gap ---

#[test]
fn the_gap_is_how_much_better_off_the_other_is() {
    let acts = parsed(VILLAGE_ENVY);
    let envy = acts.envy().unwrap();
    let (worn, flat) = (drives(0.3, 0.3), moods(0.0, 0.0));
    let gap = |theirs: Shown| envy.gap(Some(&worn), Some(&flat), &theirs);
    // The owner's example: 0.7 better fed, 0.7 better rested, 0.8 more cheerful.
    assert!(close(gap(shown(1.0, 1.0, 0.8)), 2.2));
    // An equal, and someone worse off: no gap. Being worse off in one thing takes nothing
    // from being better off in another.
    assert!(close(gap(shown(0.3, 0.3, 0.0)), 0.0));
    assert!(close(gap(shown(0.1, 0.0, 0.0)), 0.0));
    assert!(close(gap(shown(1.0, 0.0, 0.0)), 0.7));
    // What the document doesn't list doesn't count: the other's company, the other's fear.
    let mut lonely = worn.clone();
    lonely.set(COMPANY, 0.0);
    let mut afraid_other = shown(0.3, 0.3, 0.0);
    afraid_other.moods[AFRAID] = 1.0;
    assert!(close(
        envy.gap(Some(&lonely), Some(&flat), &afraid_other),
        0.0
    ));
    // A doer with no drives or no moods has nothing to compare there.
    assert!(close(
        envy.gap(None, Some(&flat), &shown(1.0, 1.0, 0.8)),
        0.8
    ));
    assert!(close(
        envy.gap(Some(&worn), None, &shown(1.0, 1.0, 0.8)),
        1.4
    ));
}

// --- choosing ---

fn world(acts: &str, with_sight: bool) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(parsed(acts));
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    if with_sight {
        schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
        schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    } else {
        schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    }
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

fn villager(world: &mut World, region: RegionId, drives: Drives, moods: Moods) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    world.spawn((
        Whereabouts(region),
        Kind(VILLAGER),
        Intent::default(),
        Percepts::default(),
        stream,
        moods,
        drives,
    ))
}

fn cheer(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(CHEERFUL)
}

#[test]
fn a_villager_loses_cheer_to_the_one_most_better_off_when_it_chooses() {
    let (mut world, mut schedule) = world(VILLAGE_ENVY, true);
    let ada = villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    // Bob is fed, rested and 0.8 cheerful: a gap of 0.7 + 0.7 + 0.3. Cat is as worn as Ada but
    // a little more cheerful: a gap of 0.1. Only the bigger one counts.
    let bob = villager(&mut world, HOME, drives(1.0, 1.0), moods(0.0, 0.8));
    let cat = villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.6));
    schedule.run(&mut world);
    assert!(
        close(cheer(&world, ada), 0.5 - 0.05 * 1.7),
        "{}",
        cheer(&world, ada)
    );
    // Bob is nobody's inferior and loses nothing. Cat loses to Bob: 0.7 + 0.7 + 0.2.
    assert!(close(cheer(&world, bob), 0.8));
    assert!(
        close(cheer(&world, cat), 0.6 - 0.05 * 1.6),
        "{}",
        cheer(&world, cat)
    );
}

#[test]
fn it_is_once_a_choice_not_once_a_step() {
    let (mut world, mut schedule) = world(VILLAGE_ENVY, true);
    let ada = villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    villager(&mut world, HOME, drives(1.0, 1.0), moods(0.0, 0.5));
    // She chooses on the first step, to idle for six seconds, and nothing ends the idling here:
    // five more steps at the same moment take no more cheer.
    for _ in 0..6 {
        schedule.run(&mut world);
    }
    assert!(
        close(cheer(&world, ada), 0.5 - 0.05 * 1.4),
        "{}",
        cheer(&world, ada)
    );
}

#[test]
fn equals_and_the_worse_off_and_the_unseen_cost_nothing() {
    let (mut world, mut schedule) = world(VILLAGE_ENVY, true);
    let ada = villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    villager(&mut world, HOME, drives(0.1, 0.1), moods(0.0, 0.2));
    // Someone far better off, but in another region.
    villager(&mut world, AWAY, drives(1.0, 1.0), moods(0.0, 1.0));
    schedule.run(&mut world);
    assert!(close(cheer(&world, ada), 0.5));
}

#[test]
fn cheer_does_not_fall_below_nothing() {
    let (mut world, mut schedule) = world(VILLAGE_ENVY, true);
    let ada = villager(&mut world, HOME, drives(0.0, 0.0), moods(0.0, 0.05));
    villager(&mut world, HOME, drives(1.0, 1.0), moods(0.0, 1.0));
    schedule.run(&mut world);
    assert_eq!(cheer(&world, ada), 0.0);
}

#[test]
fn without_envy_in_the_document_or_sight_of_others_nothing_is_lost() {
    // No envy in the document.
    let (mut world, mut schedule) = world(r#"{ "affordances": [] }"#, true);
    let ada = villager(&mut world, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    villager(&mut world, HOME, drives(1.0, 1.0), moods(0.0, 0.8));
    schedule.run(&mut world);
    assert!(close(cheer(&world, ada), 0.5));
    // Envy in the document, but no system showing minds.
    let (mut blind, mut blind_schedule) = unseeing();
    let ada = villager(&mut blind, HOME, drives(0.3, 0.3), moods(0.0, 0.5));
    villager(&mut blind, HOME, drives(1.0, 1.0), moods(0.0, 0.8));
    blind_schedule.run(&mut blind);
    assert!(close(cheer(&blind, ada), 0.5));
}

/// The village's envy in a world whose schedule has no system showing minds.
fn unseeing() -> (World, Schedule) {
    world(VILLAGE_ENVY, false)
}
