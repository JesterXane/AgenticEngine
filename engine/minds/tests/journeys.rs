//! Living Minds: a journey keeps to where it is going (`DECISIONS.md`, Nov 17, "Keep to the
//! destination"). A journey is walked a stage at a time, one link to the next place on the way;
//! a stage done short of the destination starts the next one toward it, with nothing chosen
//! again. Found scouting the walkable village's stills: a villager leaving the inn for the
//! chapel by the green chose again on reaching the green, a step away, and went back into the
//! inn, a dozen times in a row. It is the decisions document's `"keep_to_destination": true`;
//! without it a mind chooses afresh at each place it reaches, as before (decided Nov 17, "A
//! setting, on for the map").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::data::{FeelingsSchema, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, Outcome, act, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumbers, KnownEntities};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Percepts};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const LANE: RegionId = RegionId(1);
const MARKET: RegionId = RegionId(2);

/// Home, the lane and the market in a row: the market is two links from home, by the lane.
fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "lane" }, { "name": "market" } ],
             "links": [ { "between": ["home", "lane"], "cost": 1 },
                        { "between": ["lane", "market"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 2 } ] }"#).unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let start = StartState::parse(r#"{ "entities": {} }"#, &world_schema(), &geography()).unwrap();
    EntityNumbers::new(&geography(), &world_schema(), &start)
}

/// Going home is what a mind would choose afresh on the lane: home is liked, the market not.
fn settings() -> DecisionSettings {
    with_keeping(true)
}

/// The settings, keeping to the destination or not.
fn with_keeping(keep_to_destination: bool) -> DecisionSettings {
    DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 0.01,
        target_temperature: 0.01,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 10.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination,
        turn_away_seconds: 0.0,
    }
}

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(
        Affordances::parse(r#"{ "affordances": [] }"#, &world_schema(), &feelings()).unwrap(),
    );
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

/// A mind setting off from home for the market by the lane, that knows all three places, likes
/// home and dislikes the market, so that it would choose home again if it chose afresh.
fn traveller(world: &mut World) -> Entity {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    for region in [HOME, LANE, MARKET] {
        known.learn(numbers.of_region(region).unwrap());
    }
    let mut places = PlaceFeelings::default();
    let at = geography().at(0.0);
    places.set(HOME, 0.9, at);
    places.set(MARKET, -0.5, at);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    world.spawn((
        Intent::new(Doing::Going {
            to: MARKET,
            next: LANE,
            since: 0.0,
            seconds: 10.0,
        }),
        stream,
        Whereabouts(HOME),
        Percepts::default(),
        Drives::default(),
        Moods::default(),
        Traits::default(),
        SettledAt(0.0),
        Relationships::default(),
        places,
        known,
    ))
}

/// The game moves the mind to where its stage ends and reports it done; the minds' step runs.
fn arrive(world: &mut World, schedule: &mut Schedule, npc: Entity, at: RegionId, seconds: f64) {
    world.get_mut::<Whereabouts>(npc).unwrap().0 = at;
    world.get_mut::<Intent>(npc).unwrap().report(Outcome::Done);
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
    schedule.run(world);
}

/// On the lane, short of the market, it goes on to the market by the next link, from now, for
/// that link's time, choosing nothing, though home is what it would choose afresh.
#[test]
fn a_stage_done_short_of_the_destination_goes_on_to_it() {
    let (mut world, mut schedule) = world();
    let npc = traveller(&mut world);
    arrive(&mut world, &mut schedule, npc, LANE, 10.0);
    assert_eq!(
        world.get::<Intent>(npc).unwrap().doing(),
        Doing::Going {
            to: MARKET,
            next: MARKET,
            since: 10.0,
            seconds: 10.0,
        }
    );
}

/// At the destination the journey is over: it chooses afresh, and on the market it chooses to
/// go home.
#[test]
fn at_the_destination_it_chooses_afresh() {
    let (mut world, mut schedule) = world();
    let npc = traveller(&mut world);
    arrive(&mut world, &mut schedule, npc, LANE, 10.0);
    arrive(&mut world, &mut schedule, npc, MARKET, 20.0);
    assert!(
        matches!(
            world.get::<Intent>(npc).unwrap().doing(),
            Doing::Going { to: HOME, .. }
        ),
        "{:?}",
        world.get::<Intent>(npc).unwrap().doing()
    );
}

/// A stage that failed ends the journey: it chooses afresh where it is.
#[test]
fn a_failed_stage_ends_the_journey() {
    let (mut world, mut schedule) = world();
    let npc = traveller(&mut world);
    world
        .get_mut::<Intent>(npc)
        .unwrap()
        .report(Outcome::Failed);
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    assert!(
        matches!(
            world.get::<Intent>(npc).unwrap().doing(),
            Doing::Going { to: LANE, .. } | Doing::Idle { .. }
        ),
        "it chose again from home: {:?}",
        world.get::<Intent>(npc).unwrap().doing()
    );
}

/// Without the setting a mind chooses afresh at each place it reaches, as before: on the lane it
/// turns for home.
#[test]
fn without_the_setting_it_chooses_afresh_at_each_place() {
    let (mut world, mut schedule) = world();
    world.insert_resource(with_keeping(false));
    let npc = traveller(&mut world);
    arrive(&mut world, &mut schedule, npc, LANE, 10.0);
    assert!(
        matches!(
            world.get::<Intent>(npc).unwrap().doing(),
            Doing::Going { to: HOME, .. }
        ),
        "{:?}",
        world.get::<Intent>(npc).unwrap().doing()
    );
}

/// The decisions document's `keep_to_destination`: true or false, false if left out.
#[test]
fn the_document_says_whether_a_journey_keeps_to_its_destination() {
    let document = |extra: &str| {
        format!(
            r#"{{ "need": 1, "idle_score": 0, "idle_seconds": 60, "intent_temperature": 0.1,
                  "target_temperature": 0.1, "place": 1, "travel": 0.1, "fear_detour": 3,
                  "seconds_per_cost": 10{extra} }}"#
        )
    };
    assert!(
        !DecisionSettings::parse(&document(""))
            .unwrap()
            .keep_to_destination
    );
    assert!(
        DecisionSettings::parse(&document(r#", "keep_to_destination": true"#))
            .unwrap()
            .keep_to_destination
    );
    let errors =
        DecisionSettings::parse(&document(r#", "keep_to_destination": "yes""#)).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "keep_to_destination"),
        "{errors:#?}"
    );
}
