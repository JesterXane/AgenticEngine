//! Living Minds Phase 0 step 9: events. The events document's kinds, the `Happened` message a game
//! sends, and the `witness` system that applies an event to every awake NPC in its region.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::events::{EventKindId, EventKinds, Happened, SENSES_SET, Witnessing, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);

/// Ten game minutes.
const AFRAID_HALF_LIFE: f64 = 600.0;

const FEELINGS: &str = r#"{
    "drives": [ { "name": "safe", "half_life_seconds": 3600 } ],
    "moods": [
        { "name": "afraid", "half_life_seconds": 600 },
        { "name": "cheerful", "rate_per_second": 0 }
    ],
    "traits": []
}"#;

const EVENTS: &str = r#"{
    "events": [
        { "name": "wolf_attack", "place_feeling": -0.8, "moods": { "afraid": 0.9 }, "makes_known": true },
        { "name": "fair", "place_feeling": 0.3, "moods": { "cheerful": 0.4, "afraid": -0.2 } },
        { "name": "bell" }
    ]
}"#;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0e-4
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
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

/// Regions are numbers 0 and 1; the wolf is number 2.
fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "beast", "max": 4 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "beast": ["wolf"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

fn kinds() -> EventKinds {
    EventKinds::parse(EVENTS, &feelings()).unwrap()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

// --- the events document ---

#[test]
fn an_event_kind_says_what_witnessing_it_does() {
    let kinds = kinds();
    assert_eq!(kinds.kinds().len(), 3);
    assert_eq!(kinds.kind("wolf_attack"), Some(EventKindId(0)));
    assert_eq!(kinds.kind("flood"), None);
    let wolf = kinds.get(EventKindId(0)).unwrap();
    assert_eq!(wolf.name, "wolf_attack");
    assert_eq!(wolf.effects.place_feeling, -0.8);
    // In the feelings document's order: afraid, cheerful.
    assert_eq!(wolf.effects.moods[..2], [0.9, 0.0]);
    assert!(wolf.effects.makes_known);
    assert!(kinds.get(EventKindId(3)).is_none());
}

/// Anything an event kind leaves out has no effect.
#[test]
fn an_event_kind_may_do_nothing() {
    let kinds = kinds();
    assert_eq!(
        kinds.get(EventKindId(2)).unwrap().effects,
        Witnessing::default()
    );
    let fair = kinds.get(EventKindId(1)).unwrap();
    assert!(!fair.effects.makes_known);
    assert_eq!(fair.effects.moods[..2], [-0.2, 0.4]);
}

#[test]
fn every_problem_in_an_events_document_is_reported_at_once() {
    let errors = EventKinds::parse(
        r#"{
            "events": [
                { "name": "wolf_attack", "place_feeling": -1.5 },
                { "name": "wolf_attack" },
                { "name": "fair", "moods": { "bold": 0.2, "afraid": 3 }, "makes_known": "yes", "noisy": true }
            ]
        }"#,
        &feelings(),
    )
    .unwrap_err();
    assert!(
        has(&errors, "events[0].place_feeling", "-1 to 1"),
        "{errors:?}"
    );
    assert!(has(&errors, "events[1].name", "already"), "{errors:?}");
    assert!(
        has(&errors, "events[2].moods.bold", "isn't a mood"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "events[2].moods.afraid", "-1 to 1"),
        "{errors:?}"
    );
    assert!(
        has(&errors, "events[2].makes_known", "true or false"),
        "{errors:?}"
    );
    // An unknown key. Until Nov 15 the test used `loud`, which hearing then made a key.
    assert!(has(&errors, "events[2].noisy", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 6, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "events"));
}

#[test]
fn an_events_document_needs_its_list_and_may_have_none() {
    let errors = EventKinds::parse("{}", &feelings()).unwrap_err();
    assert!(has(&errors, "events", "missing"), "{errors:?}");
    assert!(
        EventKinds::parse(r#"{ "events": [] }"#, &feelings())
            .unwrap()
            .kinds()
            .is_empty()
    );
}

// --- witnessing ---

/// A world with the resources `witness` needs and the system, at game time 0.
fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    // Since hearing (Nov 15) `witness` reads the census, for the ground of a world on a map.
    world.insert_resource(engine_minds::senses::Census::default());
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// An NPC in `region` with every component an event can touch, knowing nothing, settled at 0.
fn npc(world: &mut World, region: RegionId) -> Entity {
    world.spawn((
        Whereabouts(region),
        PlaceFeelings::default(),
        KnownEntities::new(&numbers()),
        Drives::default(),
        Moods::default(),
        SettledAt(0.0),
    ))
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

/// Effects that change one mood and nothing else.
fn mood_change(index: usize, change: f32) -> Witnessing {
    let mut moods = [0.0; 8];
    moods[index] = change;
    Witnessing {
        moods,
        ..Witnessing::default()
    }
}

fn wolf_attack(region: RegionId) -> Happened {
    Happened::of_kind(EventKindId(0), region).about(EntityNumber(2))
}

fn mill_feeling(world: &World, npc: Entity) -> f32 {
    world
        .get::<PlaceFeelings>(npc)
        .unwrap()
        .feeling(MILL, geography().at(0.0))
}

fn afraid(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(0)
}

fn knows(world: &World, npc: Entity, number: u32) -> bool {
    world
        .get::<KnownEntities>(npc)
        .unwrap()
        .knows(EntityNumber(number))
}

/// The showcase's trigger: a wolf attack at the mill.
#[test]
fn an_event_changes_every_awake_npc_in_its_region() {
    let (mut world, mut schedule) = world();
    let (ada, bob) = (npc(&mut world, MILL), npc(&mut world, MILL));
    world.send_message(wolf_attack(MILL));
    schedule.run(&mut world);
    for witness in [ada, bob] {
        assert!(close(mill_feeling(&world, witness), -0.8));
        assert!(close(afraid(&world, witness), 0.9));
        assert!(knows(&world, witness, 0), "the mill becomes known");
        assert!(knows(&world, witness, 2), "and so does the wolf");
    }
}

#[test]
fn an_npc_elsewhere_witnesses_nothing() {
    let (mut world, mut schedule) = world();
    let away = npc(&mut world, MARKET);
    world.send_message(wolf_attack(MILL));
    schedule.run(&mut world);
    assert_eq!(mill_feeling(&world, away), 0.0);
    assert_eq!(afraid(&world, away), 0.0);
    assert!(!knows(&world, away, 0) && !knows(&world, away, 2));
}

/// A Far mind sleeps through it. Whether an event should wake one is asked with tiers.
#[test]
fn a_sleeping_npc_witnesses_nothing() {
    let (mut world, mut schedule) = world();
    let sleeper = npc(&mut world, MILL);
    world.sleep(sleeper);
    world.send_message(wolf_attack(MILL));
    schedule.run(&mut world);
    assert_eq!(mill_feeling(&world, sleeper), 0.0);
    assert_eq!(afraid(&world, sleeper), 0.0);
}

#[test]
fn an_event_is_witnessed_once() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.send_message(Happened::of_kind(EventKindId(1), MILL));
    schedule.run(&mut world);
    schedule.run(&mut world);
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, ada), 0.3));
}

#[test]
fn two_events_in_one_step_both_count() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.send_message(Happened::of_kind(EventKindId(1), MILL));
    world.send_message(Happened::of_kind(EventKindId(1), MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, ada), 0.6));
}

/// An event kind that doesn't make anything known leaves the witness's knowledge alone.
#[test]
fn only_an_event_that_makes_known_teaches_what_it_is_about() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.send_message(Happened::of_kind(EventKindId(1), MILL).about(EntityNumber(2)));
    schedule.run(&mut world);
    assert!(!knows(&world, ada, 0) && !knows(&world, ada, 2));
}

/// Both: a named kind, with effects of the message's own added.
#[test]
fn a_message_may_add_effects_of_its_own() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    let extra = Witnessing {
        place_feeling: -0.1,
        makes_known: true,
        ..mood_change(1, 0.25)
    };
    world.send_message(
        Happened::of_kind(EventKindId(1), MILL)
            .about(EntityNumber(2))
            .with_extra(extra),
    );
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, ada), 0.2));
    assert!(close(world.get::<Moods>(ada).unwrap().get(1), 0.65));
    assert!(knows(&world, ada, 2));
}

/// A one-off: no kind from the document, only what the message carries.
#[test]
fn a_one_off_event_carries_all_its_effects() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MARKET);
    world.send_message(Happened::one_off(MARKET, mood_change(0, 0.5)));
    schedule.run(&mut world);
    assert!(close(afraid(&world, ada), 0.5));
    assert_eq!(mill_feeling(&world, ada), 0.0);
}

#[test]
fn an_event_of_a_kind_the_document_lacks_does_only_its_own_effects() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.send_message(Happened::of_kind(EventKindId(99), MILL));
    schedule.run(&mut world);
    assert_eq!(mill_feeling(&world, ada), 0.0);
    assert_eq!(afraid(&world, ada), 0.0);
}

/// A mind that hasn't been settled for a while (it slept, or sits in a slow tier) is brought up to
/// now before a mood is added, so the new fear isn't faded for time before it was felt.
#[test]
fn a_mood_from_an_event_is_not_faded_for_time_before_it() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    set_time(&mut world, 10.0 * AFRAID_HALF_LIFE);
    world.send_message(wolf_attack(MILL));
    schedule.run(&mut world);
    assert!(close(afraid(&world, ada), 0.9), "{}", afraid(&world, ada));
    assert_eq!(
        world.get::<SettledAt>(ada),
        Some(&SettledAt(10.0 * AFRAID_HALF_LIFE))
    );
}

/// An old fear is faded up to now first, and the new fear added on top.
#[test]
fn an_old_mood_is_faded_before_the_new_one_is_added() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.get_mut::<Moods>(ada).unwrap().set(0, 0.4);
    set_time(&mut world, AFRAID_HALF_LIFE);
    world.send_message(Happened::one_off(MILL, mood_change(0, 0.3)));
    schedule.run(&mut world);
    assert!(
        close(afraid(&world, ada), 0.2 + 0.3),
        "{}",
        afraid(&world, ada)
    );
}

/// An NPC built from only some parts takes what it can.
#[test]
fn an_npc_with_only_some_parts_takes_what_it_has() {
    let (mut world, mut schedule) = world();
    let only_places = world.spawn((Whereabouts(MILL), PlaceFeelings::default()));
    let only_moods = world.spawn((Whereabouts(MILL), Moods::default()));
    let only_known = world.spawn((Whereabouts(MILL), KnownEntities::new(&numbers())));
    world.send_message(wolf_attack(MILL));
    schedule.run(&mut world);
    assert!(close(mill_feeling(&world, only_places), -0.8));
    assert!(close(world.get::<Moods>(only_moods).unwrap().get(0), 0.9));
    assert!(knows(&world, only_known, 2));
}

#[test]
fn a_schedule_without_the_systems_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    for resource in [
        "GameTime",
        "EventKinds",
        "Geography",
        "EntityNumbers",
        "FeelingsSchema",
    ] {
        assert!(problems.contains(resource), "{resource}: {problems}");
    }
}
