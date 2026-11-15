//! Living Minds Phase 1 step 2c: a witness's mood changes how an event lands. A mood in the
//! feelings document may say what it does to frightening and to pleasant events, and `witness`
//! scales an event's place feeling and mood changes by the witness's moods as they are when it
//! lands (`DECISIONS.md`, "Living Minds Phase 1 step 2c").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::data::{DataError, FeelingsSchema, MoodOnEvents};
use engine_minds::events::{EventKindId, EventKinds, Happened, SENSES_SET, Witnessing, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;
const WEARY: usize = 2;

/// The owner's numbers for the village (Nov 13): at full mood half as much again the like way,
/// and half the other way. Weary says nothing, so it changes nothing. Afraid fades; the others
/// are held still so a test's sums are exact.
const FEELINGS: &str = r#"{
    "drives": [ { "name": "safe", "half_life_seconds": 3600 } ],
    "moods": [
        { "name": "afraid", "half_life_seconds": 600,
          "events": { "fright": 1.5, "comfort": 0.5 } },
        { "name": "cheerful", "rate_per_second": 0,
          "events": { "fright": 0.5, "comfort": 1.5 } },
        { "name": "weary", "rate_per_second": 0 }
    ],
    "traits": []
}"#;

const EVENTS: &str = r#"{ "events": [
    { "name": "wolf_attack", "place_feeling": -0.4, "moods": { "afraid": 0.2 } },
    { "name": "fair", "place_feeling": 0.3, "moods": { "cheerful": 0.2, "afraid": -0.1 } },
    { "name": "bell", "moods": { "weary": 0.2 } }
] }"#;

const WOLF: EventKindId = EventKindId(0);
const FAIR: EventKindId = EventKindId(1);
const BELL: EventKindId = EventKindId(2);

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0e-4
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "mill" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn world() -> (World, Schedule) {
    let geography = geography();
    let schema =
        engine_minds::data::WorldSchema::parse(r#"{ "kinds": [ { "name": "beast", "max": 1 } ] }"#)
            .unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(EventKinds::parse(EVENTS, &feelings()).unwrap());
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(feelings());
    // Since hearing (Nov 15) `witness` reads the census, for the ground of a world on a map.
    world.insert_resource(engine_minds::senses::Census::default());
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A witness at the mill in these moods, settled at time 0.
fn witness_feeling(world: &mut World, afraid: f32, cheerful: f32) -> Entity {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, cheerful);
    world.spawn((
        Whereabouts(MILL),
        PlaceFeelings::default(),
        Drives::default(),
        moods,
        SettledAt(0.0),
    ))
}

fn mill_feeling(world: &World, npc: Entity) -> f32 {
    world
        .get::<PlaceFeelings>(npc)
        .unwrap()
        .feeling(MILL, geography().at(0.0))
}

fn mood(world: &World, npc: Entity, index: usize) -> f32 {
    world.get::<Moods>(npc).unwrap().get(index)
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "feelings" && error.path == path)
}

// --- the feelings document ---

#[test]
fn a_mood_may_say_what_it_does_to_events() {
    let feelings = feelings();
    assert_eq!(
        feelings.mood_on_events(AFRAID),
        MoodOnEvents {
            fright: 1.5,
            comfort: 0.5
        }
    );
    assert_eq!(
        feelings.mood_on_events(CHEERFUL),
        MoodOnEvents {
            fright: 0.5,
            comfort: 1.5
        }
    );
    // A mood that says nothing changes nothing, and neither does a mood there isn't.
    assert_eq!(feelings.mood_on_events(WEARY), MoodOnEvents::NONE);
    assert_eq!(feelings.mood_on_events(7), MoodOnEvents::NONE);
    assert_eq!(
        MoodOnEvents::NONE,
        MoodOnEvents {
            fright: 1.0,
            comfort: 1.0
        }
    );
}

#[test]
fn one_side_may_be_left_out() {
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [], "traits": [],
             "moods": [ { "name": "afraid", "rate_per_second": 0, "events": { "fright": 2 } } ] }"#,
    )
    .unwrap();
    assert_eq!(
        feelings.mood_on_events(0),
        MoodOnEvents {
            fright: 2.0,
            comfort: 1.0
        }
    );
}

#[test]
fn every_problem_in_a_moods_events_is_reported() {
    let errors = FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0, "events": { "fright": 2 } } ],
            "moods": [
                { "name": "afraid", "rate_per_second": 0, "events": { "fright": -1, "comfort": "more" } },
                { "name": "cheerful", "rate_per_second": 0, "events": 3 },
                { "name": "weary", "rate_per_second": 0, "events": { "fear": 2 } }
            ],
            "traits": []
        }"#,
    )
    .unwrap_err();
    // Only a mood has them.
    assert!(has(&errors, "drives[0].events"), "{errors:#?}");
    assert!(has(&errors, "moods[0].events.fright"), "{errors:#?}");
    assert!(has(&errors, "moods[0].events.comfort"), "{errors:#?}");
    assert!(has(&errors, "moods[1].events"), "{errors:#?}");
    assert!(has(&errors, "moods[2].events.fear"), "{errors:#?}");
    assert_eq!(errors.len(), 5, "{errors:#?}");
}

// --- the scale ---

#[test]
fn the_scale_runs_evenly_from_nothing_to_the_moods_full_effect() {
    let feelings = feelings();
    let scale = |afraid: f32, cheerful: f32, frightening: bool| {
        feelings.event_scale(&[afraid, cheerful, 0.0], frightening)
    };
    // No mood, no change.
    assert_eq!(scale(0.0, 0.0, true), 1.0);
    assert_eq!(scale(0.0, 0.0, false), 1.0);
    // Full fear: half as much again of a fright, half of a comfort.
    assert!(close(scale(1.0, 0.0, true), 1.5));
    assert!(close(scale(1.0, 0.0, false), 0.5));
    // Part of the way.
    assert!(close(scale(0.4, 0.0, true), 1.2));
    assert!(close(scale(0.4, 0.0, false), 0.8));
    // Cheer is the other way round.
    assert!(close(scale(0.0, 1.0, true), 0.5));
    assert!(close(scale(0.0, 1.0, false), 1.5));
    // Two moods at once multiply: 1.25 times 0.75.
    assert!(close(scale(0.5, 0.5, true), 0.9375));
    // A mood that says nothing never counts, however strong.
    assert_eq!(feelings.event_scale(&[0.0, 0.0, 1.0], true), 1.0);
    // A mood past its ends is taken at its end.
    assert!(close(scale(3.0, 0.0, true), 1.5));
    assert!(close(scale(-1.0, 0.0, true), 1.0));
}

// --- witnessing ---

#[test]
fn a_calm_witness_takes_an_event_as_it_is() {
    let (mut world, mut schedule) = world();
    let calm = witness_feeling(&mut world, 0.0, 0.0);
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, calm), -0.4));
    assert!(close(mood(&world, calm, AFRAID), 0.2));
}

#[test]
fn fear_heightens_a_fright_and_cheer_dulls_it() {
    let (mut world, mut schedule) = world();
    // Afraid is held at 0.5 by witnessing at time 0, before it fades.
    let afraid = witness_feeling(&mut world, 0.5, 0.0);
    let cheerful = witness_feeling(&mut world, 0.0, 1.0);
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    // 1.25 times: the mill is feared more, and the fear grows by more.
    assert!(close(mill_feeling(&world, afraid), -0.5));
    assert!(close(mood(&world, afraid, AFRAID), 0.5 + 0.25));
    // Half: a cheerful witness comes away half as shaken.
    assert!(close(mill_feeling(&world, cheerful), -0.2));
    assert!(close(mood(&world, cheerful, AFRAID), 0.1));
    assert!(close(mood(&world, cheerful, CHEERFUL), 1.0));
}

#[test]
fn cheer_heightens_a_comfort_and_fear_dulls_it() {
    let (mut world, mut schedule) = world();
    let cheerful = witness_feeling(&mut world, 0.0, 0.5);
    let afraid = witness_feeling(&mut world, 1.0, 0.0);
    world.send_message(Happened::of_kind(FAIR, MILL));
    schedule.run(&mut world);
    // 1.25 times the fair, all of it: the place, the cheer, and the fear it takes away.
    assert!(close(mill_feeling(&world, cheerful), 0.375));
    assert!(close(mood(&world, cheerful, CHEERFUL), 0.5 + 0.25));
    // Half.
    assert!(close(mill_feeling(&world, afraid), 0.15));
    assert!(close(mood(&world, afraid, CHEERFUL), 0.1));
    assert!(close(mood(&world, afraid, AFRAID), 1.0 - 0.05));
}

#[test]
fn an_event_that_changes_no_place_feeling_lands_as_it_is() {
    // It is neither a fright nor a comfort, so no mood scales it.
    let (mut world, mut schedule) = world();
    let afraid = witness_feeling(&mut world, 1.0, 1.0);
    world.send_message(Happened::of_kind(BELL, MILL));
    schedule.run(&mut world);
    assert!(close(mood(&world, afraid, WEARY), 0.2));
    assert_eq!(mill_feeling(&world, afraid), 0.0);
}

#[test]
fn the_mood_counts_as_it_is_when_the_event_lands() {
    let (mut world, mut schedule) = world();
    let witness = witness_feeling(&mut world, 1.0, 0.0);
    // One half-life of fear later it is 0.5, so a fright is 1.25 times, not 1.5.
    world.resource_mut::<GameTime>().unwrap().seconds = 600.0;
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, witness), -0.5));
    assert!(close(mood(&world, witness, AFRAID), 0.5 + 0.25));
}

#[test]
fn a_second_event_meets_the_mood_the_first_left() {
    let (mut world, mut schedule) = world();
    let witness = witness_feeling(&mut world, 0.0, 0.0);
    world.send_message(Happened::of_kind(WOLF, MILL));
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    // The first lands as it is and leaves fear at 0.2; the second is 1.1 times.
    assert!(close(mill_feeling(&world, witness), -0.4 - 0.44));
    assert!(close(mood(&world, witness, AFRAID), 0.2 + 0.22));
}

#[test]
fn a_one_off_event_is_scaled_like_any_other() {
    let (mut world, mut schedule) = world();
    let witness = witness_feeling(&mut world, 1.0, 0.0);
    world.send_message(Happened::one_off(
        MILL,
        Witnessing {
            place_feeling: -0.2,
            ..Witnessing::default()
        },
    ));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, witness), -0.3));
}

#[test]
fn a_witness_without_moods_takes_an_event_as_it_is() {
    let (mut world, mut schedule) = world();
    let moodless = world.spawn((Whereabouts(MILL), PlaceFeelings::default()));
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, moodless), -0.4));
}

#[test]
fn a_feelings_document_that_says_nothing_changes_nothing() {
    // The same witnesses and events with the moods' `events` left out.
    let plain = FEELINGS
        .replace(r#""events": { "fright": 1.5, "comfort": 0.5 } }"#, "}")
        .replace(r#""events": { "fright": 0.5, "comfort": 1.5 } }"#, "}")
        .replace("600,\n", "600\n")
        .replace("0,\n", "0\n");
    let (mut world, mut schedule) = world();
    world.insert_resource(FeelingsSchema::parse(&plain).unwrap());
    let afraid = witness_feeling(&mut world, 0.5, 0.0);
    world.send_message(Happened::of_kind(WOLF, MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, afraid), -0.4));
    assert!(close(mood(&world, afraid, AFRAID), 0.7));
}
