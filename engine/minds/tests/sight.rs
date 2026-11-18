//! Living Minds Phase 1 step 2d, build 1: what one villager sees of another. Anyone in the same
//! region can tell another's moods and unmet needs (the owner's choice, Nov 13), so an action's
//! appeal can read them: `their_moods` and `their_needs`. The census carries what each mind
//! shows, and `decide` scores with it (`DECISIONS.md`, "organic events: the build order").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doer, Doing, Intent, decide, nearby, score, score_seeing,
};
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
const COMFORT: AffordanceId = AffordanceId(0);
const FEED: AffordanceId = AffordanceId(1);
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;
const FED: usize = 0;
const RESTED: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "rested", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "stall", "max": 2 } ] }"#,
    )
    .unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Comforting pulls by the other's fear, feeding by the other's hunger. Each is a little
/// unwelcome in itself, so nobody does either without a reason.
const AFFORDANCES: &str = r#"{ "affordances": [
    { "action": "comfort", "offered_by": "villager", "seconds": 10,
      "appeal": { "base": -0.5, "their_moods": { "afraid": 1.0 } } },
    { "action": "feed", "offered_by": "villager", "seconds": 10,
      "appeal": { "base": -0.5, "their_needs": { "fed": 2.0 }, "their_moods": { "cheerful": -0.25 } } }
] }"#;

fn affordances() -> Affordances {
    Affordances::parse(AFFORDANCES, &world_schema(), &feelings()).unwrap()
}

/// Temperatures so low the best choice is certain.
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
    (a - b).abs() <= 1.0e-5
}

fn nobody<'a>() -> Doer<'a> {
    Doer {
        drives: None,
        moods: None,
        traits: None,
        relationships: None,
    }
}

/// What a villager this afraid, cheerful and fed shows; it is fully rested.
fn showing(afraid: f32, cheerful: f32, fed: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.moods[AFRAID] = afraid;
    shown.moods[CHEERFUL] = cheerful;
    shown.drives[FED] = fed;
    shown.drives[RESTED] = 1.0;
    shown
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "affordances" && error.path == path)
}

// --- the affordances document ---

#[test]
fn an_appeal_may_read_the_one_it_is_done_to() {
    let affordances = affordances();
    let comfort = affordances.get(COMFORT).unwrap();
    assert_eq!(comfort.appeal.their_moods[AFRAID], 1.0);
    assert_eq!(comfort.appeal.their_moods[CHEERFUL], 0.0);
    assert_eq!(comfort.appeal.their_needs, [0.0; 8]);
    let feed = affordances.get(FEED).unwrap();
    assert_eq!(feed.appeal.their_needs[FED], 2.0);
    assert_eq!(feed.appeal.their_needs[RESTED], 0.0);
    assert_eq!(feed.appeal.their_moods[CHEERFUL], -0.25);
    assert!(affordances.reads_others());
}

#[test]
fn an_appeal_that_reads_nobody_says_so() {
    let plain = Affordances::parse(
        r#"{ "affordances": [
            { "action": "talk", "offered_by": "villager", "seconds": 6,
              "appeal": { "affection": 0.3 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    assert!(!plain.reads_others());
    assert_eq!(plain.get(COMFORT).unwrap().appeal.their_moods, [0.0; 8]);
}

#[test]
fn every_problem_in_what_an_appeal_reads_of_the_other_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "comfort", "offered_by": "villager", "seconds": 10,
              "appeal": { "their_moods": { "fed": 1, "afraid": "very" },
                          "their_needs": { "afraid": 1, "rested": true } } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    // A drive is not a mood, nor a mood a need, and a pull is a number.
    assert!(
        has(&errors, "affordances[0].appeal.their_moods.fed"),
        "{errors:#?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.their_moods.afraid"),
        "{errors:#?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.their_needs.afraid"),
        "{errors:#?}"
    );
    assert!(
        has(&errors, "affordances[0].appeal.their_needs.rested"),
        "{errors:#?}"
    );
    assert_eq!(errors.len(), 4, "{errors:#?}");
}

// --- the score ---

#[test]
fn the_others_mood_pulls_by_how_strongly_it_is_felt() {
    let affordances = affordances();
    let comfort = affordances.get(COMFORT).unwrap();
    let with = |shown: &Shown| score_seeing(comfort, &nobody(), None, Some(shown), &settings());
    assert!(close(with(&showing(0.0, 0.0, 1.0)), -0.5));
    assert!(close(with(&showing(0.6, 0.0, 1.0)), 0.1));
    assert!(close(with(&showing(1.0, 0.0, 1.0)), 0.5));
    // Hunger is nothing to a comforter.
    assert!(close(with(&showing(0.6, 0.0, 0.0)), 0.1));
}

#[test]
fn the_others_need_pulls_by_how_unmet_it_is() {
    let affordances = affordances();
    let feed = affordances.get(FEED).unwrap();
    let with = |shown: &Shown| score_seeing(feed, &nobody(), None, Some(shown), &settings());
    // Fed: no pull. Half fed: half of it. Starving: all of it.
    assert!(close(with(&showing(0.0, 0.0, 1.0)), -0.5));
    assert!(close(with(&showing(0.0, 0.0, 0.5)), 0.5));
    assert!(close(with(&showing(0.0, 0.0, 0.0)), 1.5));
    // And a pull may be away: the cheerful seem less in want.
    assert!(close(with(&showing(0.0, 1.0, 0.0)), 1.25));
}

#[test]
fn what_is_not_seen_pulls_nothing() {
    let affordances = affordances();
    for id in [COMFORT, FEED] {
        let affordance = affordances.get(id).unwrap();
        assert!(close(
            score_seeing(affordance, &nobody(), None, None, &settings()),
            -0.5
        ));
        // The score a caller asks for without sight is the same.
        assert!(close(score(affordance, &nobody(), None, &settings()), -0.5));
    }
}

#[test]
fn nothing_shown_is_calm_and_in_want_of_nothing() {
    let affordances = affordances();
    assert_eq!(Shown::NOTHING.moods, [0.0; 8]);
    assert_eq!(Shown::NOTHING.drives, [1.0; 8]);
    for id in [COMFORT, FEED] {
        let affordance = affordances.get(id).unwrap();
        assert!(close(
            score_seeing(
                affordance,
                &nobody(),
                None,
                Some(&Shown::NOTHING),
                &settings()
            ),
            -0.5
        ));
    }
}

// --- the census ---

/// A world that takes the census, perceives and decides.
fn world() -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(affordances());
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A villager in a region, this afraid and this fed, fully rested, with nothing in hand.
fn villager(world: &mut World, region: RegionId, afraid: f32, fed: f32) -> Entity {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    let mut drives = Drives::default();
    drives.set(FED, fed);
    drives.set(RESTED, 1.0);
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

#[test]
fn the_census_carries_what_each_mind_shows() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.7, 0.3);
    let bob = villager(&mut world, AWAY, 0.0, 1.0);
    // A stall has no moods and no drives, so it shows nothing.
    let stall = world.spawn((Whereabouts(HOME), Kind(KindId(1))));
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    let ada_shows = census.shown(ada).expect("ada shows her state");
    assert_eq!(ada_shows.moods[AFRAID], 0.7);
    assert_eq!(ada_shows.drives[FED], 0.3);
    assert_eq!(ada_shows.drives[RESTED], 1.0);
    assert_eq!(census.shown(bob).unwrap().moods[AFRAID], 0.0);
    assert_eq!(census.shown(stall), None);
    assert_eq!(census.showing().len(), 2);
}

#[test]
fn a_mind_with_only_one_part_shows_that_part() {
    let (mut world, mut schedule) = world();
    let mut moods = Moods::default();
    moods.set(AFRAID, 0.4);
    let moody = world.spawn((Whereabouts(HOME), Kind(VILLAGER), moods));
    let mut drives = Drives::default();
    drives.set(FED, 0.2);
    let hungry = world.spawn((Whereabouts(HOME), Kind(VILLAGER), drives));
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    // No drives to read: in want of nothing. No moods to read: calm.
    assert_eq!(census.shown(moody).unwrap().moods[AFRAID], 0.4);
    assert_eq!(census.shown(moody).unwrap().drives, [1.0; 8]);
    assert_eq!(census.shown(hungry).unwrap().drives[FED], 0.2);
    assert_eq!(census.shown(hungry).unwrap().moods, [0.0; 8]);
}

#[test]
fn the_census_shows_each_step_afresh() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.7, 1.0);
    schedule.run(&mut world);
    world.get_mut::<Moods>(ada).unwrap().set(AFRAID, 0.1);
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.shown(ada).unwrap().moods[AFRAID], 0.1);
    assert_eq!(census.showing().len(), 1);
}

// --- deciding ---

fn doing(world: &World, npc: Entity) -> Doing {
    world.get::<Intent>(npc).unwrap().doing()
}

#[test]
fn a_villager_comforts_one_it_sees_afraid() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    let bob = villager(&mut world, HOME, 0.9, 1.0);
    // One step: the census is taken, each perceives the other, and each decides.
    schedule.run(&mut world);
    match doing(&world, ada) {
        Doing::Acting {
            affordance, target, ..
        } => {
            assert_eq!(affordance, COMFORT);
            assert_eq!(target, bob);
        }
        other => panic!("ada did not comfort bob: {other:?}"),
    }
    // Bob sees nobody afraid or hungry, and does nothing.
    assert!(matches!(doing(&world, bob), Doing::Idle { .. }));
}

#[test]
fn nobody_comforts_the_calm_or_feeds_the_fed() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    let bob = villager(&mut world, HOME, 0.2, 0.9);
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    for npc in [ada, bob] {
        assert!(
            matches!(doing(&world, npc), Doing::Idle { .. }),
            "{:?}",
            doing(&world, npc)
        );
    }
}

#[test]
fn a_villager_feeds_the_hungriest_it_sees() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    let peckish = villager(&mut world, HOME, 0.0, 0.6);
    let starving = villager(&mut world, HOME, 0.0, 0.1);
    schedule.run(&mut world);
    // Feeding the peckish one scores 0.3 and the starving one 1.3.
    match doing(&world, ada) {
        Doing::Acting {
            affordance, target, ..
        } => {
            assert_eq!(affordance, FEED);
            assert_eq!(target, starving);
            assert_ne!(target, peckish);
        }
        other => panic!("ada fed nobody: {other:?}"),
    }
}

#[test]
fn what_is_out_of_sight_moves_nobody() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    // Afraid and starving, but in another region.
    villager(&mut world, AWAY, 1.0, 0.0);
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    assert!(
        matches!(doing(&world, ada), Doing::Idle { .. }),
        "{:?}",
        doing(&world, ada)
    );
}

#[test]
fn candidates_without_sight_score_as_they_always_did() {
    // `nearby` is what a caller without a census uses: the other's state adds nothing.
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    villager(&mut world, HOME, 1.0, 0.0);
    schedule.run(&mut world);
    let percepts = world.get::<Percepts>(ada).unwrap();
    let candidates = nearby(percepts, &affordances(), &nobody(), &settings());
    assert_eq!(candidates.len(), 2);
    for candidate in candidates {
        assert!(close(candidate.score, -0.5), "{candidate:?}");
    }
}

#[test]
fn without_the_system_that_shows_minds_nobody_sees_anything() {
    // The schedule every game had before: the census, perceiving and deciding.
    let (mut world, _) = world();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.build(&mut world).unwrap();
    let ada = villager(&mut world, HOME, 0.0, 1.0);
    let bob = villager(&mut world, HOME, 1.0, 0.0);
    for _ in 0..3 {
        schedule.run(&mut world);
    }
    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.shown(bob), None);
    assert!(census.showing().is_empty());
    assert!(
        matches!(doing(&world, ada), Doing::Idle { .. }),
        "{:?}",
        doing(&world, ada)
    );
}
