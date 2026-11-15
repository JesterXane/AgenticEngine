//! Living Minds, the walkable village: hearing (decided Nov 15, `DECISIONS.md`, "map build 3,
//! where a mind stands": loud things are heard within a distance in any direction, less far
//! through walls, telling that and roughly where but never who, and turning the hearer to look;
//! "trees block sight, what is loud": a quarrel and the wolf's attack to about 20 tiles, 12
//! through walls, each event kind saying in the data whether it is loud; "what hearing does":
//! about half the event's mood and no memory, and loud things wake those who hear them).

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::events::{EventKindId, EventKinds, Happened, Loud, hear, witness};
use engine_minds::feelings::{GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, Percepts, SENSES_SET};
use engine_minds::standing::{Eyes, Ground, Standing};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GREEN: RegionId = RegionId(0);
const AFRAID: usize = 0;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap()
}

/// A loud brawl, and a quiet chat, each of which frightens a little.
const EVENTS: &str = r#"{ "events": [
    { "name": "brawl", "moods": { "afraid": 0.4 }, "salience": 0.5,
      "loud": { "tiles": 20, "through_walls": 12 } },
    { "name": "chat", "moods": { "afraid": 0.4 } }
] }"#;
const BRAWL: EventKindId = EventKindId(0);
const CHAT: EventKindId = EventKindId(1);

fn kinds() -> EventKinds {
    EventKinds::parse(EVENTS, &feelings()).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "events" && error.path == path)
}

// --- the events document ---

#[test]
fn an_event_kind_may_say_it_is_loud_and_how_far_it_carries() {
    let kinds = kinds();
    assert_eq!(
        kinds.get(BRAWL).unwrap().loud,
        Some(Loud {
            tiles: 20.0,
            through_walls: 12.0
        })
    );
    assert_eq!(kinds.get(CHAT).unwrap().loud, None);
}

#[test]
fn every_problem_in_how_loud_an_event_is_is_reported() {
    let errors = EventKinds::parse(
        r#"{ "events": [
            { "name": "a", "loud": { "tiles": 0, "through_walls": 0 } },
            { "name": "b", "loud": { "tiles": 10, "through_walls": 12 } },
            { "name": "c", "loud": { "tiles": 10, "through_walls": -1, "far": 3 } },
            { "name": "d", "loud": 20 },
            { "name": "e", "loud": { "through_walls": 2 } }
        ] }"#,
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "events[0].loud.tiles",
        "events[1].loud.through_walls",
        "events[2].loud.through_walls",
        "events[2].loud.far",
        "events[3].loud",
        "events[4].loud.tiles",
    ] {
        assert!(has(&errors, path), "{path}: {errors:#?}");
    }
}

// --- hearing on a map ---

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "green" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Forty cells by twenty of grass, all of it the green, with a long house at cells 24 and 25,
/// rows 5 to 15.
fn ground() -> Ground {
    let rows = |row: String| {
        (0..20)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "green", "letter": "e" }} ],
             "area": [{}],
             "things": [ {{ "name": "house", "kind": "house", "at": [24, 5], "size": [2, 11] }} ] }}"#,
        rows("g".repeat(40)),
        rows("e".repeat(40))
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    Ground::from_map(&map, &geography(), eyes).unwrap()
}

fn world() -> (World, Schedule) {
    let schema =
        WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 8 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography()).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(feelings());
    world.insert_resource(EntityNumbers::new(&geography(), &schema, &start));
    world.insert_resource(geography());
    world.insert_resource(Census::with_ground(ground()));
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.add(hear.in_set(SENSES_SET).after("witness"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// Where the brawl breaks out.
const SPOT: (f32, f32) = (20.5, 10.5);

/// A calm villager on the green, standing at a spot and facing a way.
fn villager(world: &mut World, at: (f32, f32), facing: (f32, f32)) -> Entity {
    world.spawn((
        Whereabouts(GREEN),
        Standing::new(at, facing),
        Percepts::default(),
        Moods::default(),
        SettledAt(0.0),
    ))
}

fn afraid(world: &World, entity: Entity) -> f32 {
    world.get::<Moods>(entity).unwrap().get(AFRAID)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

fn happens(world: &mut World, schedule: &mut Schedule, kind: EventKindId) {
    world.send_message(Happened::of_kind(kind, GREEN).at_spot(SPOT));
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(world);
}

const WEST: (f32, f32) = (-1.0, 0.0);
const EAST: (f32, f32) = (1.0, 0.0);

#[test]
fn one_who_hears_a_loud_thing_turns_to_look_and_takes_half_its_fright() {
    let (mut world, mut schedule) = world();
    // Ten tiles west of it, looking further west.
    let ada = villager(&mut world, (10.5, 10.5), WEST);
    happens(&mut world, &mut schedule, BRAWL);
    assert_eq!(world.get::<Standing>(ada).unwrap().facing(), EAST);
    assert!(close(afraid(&world, ada), 0.2), "{}", afraid(&world, ada));
}

#[test]
fn a_loud_thing_is_heard_less_far_through_walls_and_not_past_its_reach() {
    let (mut world, mut schedule) = world();
    // Ten tiles east, the house between: within the twelve through walls.
    let dot = villager(&mut world, (30.5, 10.5), EAST);
    // Fourteen tiles east, the house between: past them.
    let cid = villager(&mut world, (34.5, 10.5), EAST);
    // Twenty-two tiles off in the open: past the twenty.
    let bob = villager(&mut world, (0.5, 0.5), WEST);
    happens(&mut world, &mut schedule, BRAWL);
    assert!(close(afraid(&world, dot), 0.2), "{}", afraid(&world, dot));
    assert_eq!(world.get::<Standing>(dot).unwrap().facing(), WEST);
    for unhearing in [cid, bob] {
        assert!(close(afraid(&world, unhearing), 0.0));
    }
    assert_eq!(world.get::<Standing>(cid).unwrap().facing(), EAST);
}

#[test]
fn one_who_sees_it_takes_it_whole_and_does_not_hear_it_as_well() {
    let (mut world, mut schedule) = world();
    // Five tiles west of it, looking at it.
    let eve = villager(&mut world, (15.5, 10.5), EAST);
    happens(&mut world, &mut schedule, BRAWL);
    assert!(close(afraid(&world, eve), 0.4), "{}", afraid(&world, eve));
}

#[test]
fn a_quiet_thing_is_not_heard() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, (10.5, 10.5), WEST);
    happens(&mut world, &mut schedule, CHAT);
    assert_eq!(world.get::<Standing>(ada).unwrap().facing(), WEST);
    assert!(close(afraid(&world, ada), 0.0));
}

#[test]
fn a_loud_thing_wakes_a_sleeper_who_hears_it_and_a_quiet_one_does_not() {
    let (mut world, mut schedule) = world();
    let fay = villager(&mut world, (12.5, 12.5), WEST);
    world.sleep(fay);
    happens(&mut world, &mut schedule, CHAT);
    assert!(world.is_asleep(fay));
    happens(&mut world, &mut schedule, BRAWL);
    assert!(!world.is_asleep(fay));
}

#[test]
fn off_a_map_nothing_is_heard() {
    let (mut world, mut schedule) = world();
    world.insert_resource(Census::default());
    let ada = villager(&mut world, (10.5, 10.5), WEST);
    // In the green, so it witnesses the brawl by region as before: the whole of it.
    happens(&mut world, &mut schedule, BRAWL);
    assert!(close(afraid(&world, ada), 0.4), "{}", afraid(&world, ada));
    assert_eq!(world.get::<Standing>(ada).unwrap().facing(), WEST);
}
