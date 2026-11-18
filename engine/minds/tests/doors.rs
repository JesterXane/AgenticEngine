//! Living Minds, the walkable village, map build 5: doors villagers act on (decided Nov 15,
//! `DECISIONS.md`, "what opens and shuts a door": "An act villagers choose";
//! `docs/design/minds-village-map.md`, "Map build 5, the rest", steps 2 and 3). A world on a map
//! whose world document has a kind called `door` gives each doorway a door, a thing standing in
//! the doorway's inside cell; an affordance may say `"door": "open"` or `"close"`, is on offer
//! only where it would change something, and when done on a door makes it so.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, Outcome, act, decide, land_acts};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumbers, KnownEntities};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percept, Percepts, SENSES_SET, take_census};
use engine_minds::standing::{DoorOf, Eyes, Ground, Standing, spawn_doors};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const YARD: RegionId = RegionId(0);
const COTTAGE: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const DOOR: KindId = KindId(1);
const OPEN: AffordanceId = AffordanceId(0);
const CLOSE: AffordanceId = AffordanceId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "yard" }, { "name": "cottage" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "door", "max": 4 } ] }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap()
}

/// Opening and closing, each wanted for its own sake by the test (a base appeal above idling's).
const ACTS: &str = r#"{ "affordances": [
    { "action": "open_door", "offered_by": "door", "seconds": 2, "door": "open",
      "appeal": { "base": 1 } },
    { "action": "close_door", "offered_by": "door", "seconds": 2, "door": "close",
      "appeal": { "base": 1 } }
] }"#;

fn affordances(text: &str) -> Result<Affordances, Vec<DataError>> {
    Affordances::parse(text, &world_schema(), &feelings())
}

/// The cottage of `tests/walls.rs`: twelve cells by nine, the cottage at cells 4 to 7, rows 3
/// to 5, its own place, its door in its south side one along (cell 5 of row 5), closed.
fn ground() -> Ground {
    let area: Vec<String> = (0..9)
        .map(|y| {
            (0..12)
                .map(|x| {
                    if (4..8).contains(&x) && (3..6).contains(&y) {
                        'c'
                    } else {
                        'y'
                    }
                })
                .collect()
        })
        .collect();
    let rows = |grid: &[String]| {
        grid.iter()
            .map(|row| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let ground: Vec<String> = (0..9).map(|_| "g".repeat(12)).collect();
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "yard", "letter": "y" }}, {{ "name": "cottage", "letter": "c" }} ],
             "area": [{}],
             "things": [ {{ "name": "cottage", "kind": "house", "at": [4, 3], "size": [4, 3],
                           "inside": {{ "door": ["south", 1] }} }} ] }}"#,
        rows(&ground),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    let mut ground = Ground::from_map(&map, &geography(), eyes).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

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

fn world() -> (World, Schedule) {
    let start = StartState::parse(r#"{ "entities": {} }"#, &world_schema(), &geography()).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(affordances(ACTS).unwrap());
    world.insert_resource(feelings());
    world.insert_resource(EntityNumbers::new(&geography(), &world_schema(), &start));
    world.insert_resource(geography());
    world.insert_resource(Census::with_ground(ground()));
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(act.in_set(decisions).after("take_census"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    schedule.add(decide.in_set(decisions).after("land_acts"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager standing outside the door, looking at it, with nothing in hand.
fn villager(world: &mut World, door: Entity) -> Entity {
    let numbers = world.resource::<EntityNumbers>().unwrap().clone();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(YARD).unwrap());
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let entity = world.spawn((
        Intent::default(),
        stream,
        Whereabouts(YARD),
        Percepts::from_percepts([Percept {
            entity: door,
            number: None,
            kind: Some(DOOR),
            player: false,
        }]),
        Drives::default(),
        Moods::default(),
        Traits::default(),
        SettledAt(0.0),
        Relationships::default(),
        PlaceFeelings::default(),
        known,
    ));
    world.insert(entity, Kind(VILLAGER));
    world.insert(entity, Standing::new((5.5, 6.5), (0.0, -1.0)));
    entity
}

fn door_open(world: &World) -> Option<bool> {
    world
        .resource::<Census>()
        .unwrap()
        .ground()
        .unwrap()
        .door_open("cottage")
}

// --- doors are things ---

#[test]
fn each_doorway_is_given_a_door_standing_in_it() {
    let (mut world, _) = world();
    let doors = spawn_doors(&mut world, DOOR);
    assert_eq!(doors.len(), 1);
    let door = doors[0];
    assert_eq!(world.get::<DoorOf>(door), Some(&DoorOf("cottage".into())));
    assert_eq!(world.get::<Kind>(door), Some(&Kind(DOOR)));
    assert_eq!(world.get::<Standing>(door).unwrap().at(), (5.5, 5.5));
    assert_eq!(world.get::<Whereabouts>(door), Some(&Whereabouts(COTTAGE)));
}

// --- the affordances document ---

#[test]
fn an_act_may_open_or_close_a_door() {
    let acts = affordances(ACTS).unwrap();
    assert_eq!(acts.get(OPEN).unwrap().door, Some(true));
    assert_eq!(acts.get(CLOSE).unwrap().door, Some(false));
    let errors = affordances(&ACTS.replace(r#""door": "close""#, r#""door": "slam""#)).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "affordances[1].door"),
        "{errors:#?}"
    );
}

// --- choosing and doing ---

#[test]
fn a_closed_door_is_opened_and_an_open_one_is_not_opened_again() {
    let (mut world, mut schedule) = world();
    let door = spawn_doors(&mut world, DOOR)[0];
    let ada = villager(&mut world, door);
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    // The door is closed: opening is the only act on offer at it.
    assert_eq!(
        world.get::<Intent>(ada).unwrap().doing(),
        Doing::Acting {
            affordance: OPEN,
            target: door,
            since: 1.0
        }
    );
    // Done, it opens the door.
    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    world.resource_mut::<GameTime>().unwrap().seconds = 3.0;
    schedule.run(&mut world);
    assert_eq!(door_open(&world), Some(true));
    // Now closing is what is on offer.
    assert!(
        matches!(
            world.get::<Intent>(ada).unwrap().doing(),
            Doing::Acting {
                affordance: CLOSE,
                ..
            }
        ),
        "{:?}",
        world.get::<Intent>(ada).unwrap().doing()
    );
    world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
    world.resource_mut::<GameTime>().unwrap().seconds = 5.0;
    schedule.run(&mut world);
    assert_eq!(door_open(&world), Some(false));
}

// --- going through a closed door opens it on the way (decided Nov 15, "what opens and shuts a
// door", as I read it: going somewhere includes opening the door on the way) ---

use engine_minds::decisions::finish_on_time;
use engine_minds::walking::{Walking, walk};

fn walking_world() -> (World, Schedule) {
    let (mut world, _) = world();
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(walk.in_set(decisions).after("take_census"));
    schedule.add(finish_on_time.in_set(decisions).after("walk"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A walker in the yard north of the cottage, setting off into it at game time 0.
fn walker(world: &mut World) -> Entity {
    let entity = world.spawn((
        Whereabouts(YARD),
        Standing::new((5.5, 1.5), (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Going {
            to: COTTAGE,
            next: COTTAGE,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    entity
}

/// Plays to `seconds`, a step a tenth of a second; the game time it got there, if it did.
fn arrival(
    world: &mut World,
    schedule: &mut Schedule,
    walker: Entity,
    seconds: f64,
) -> Option<f64> {
    for step in 1..=(seconds * 10.0) as u32 {
        let now = f64::from(step) / 10.0;
        world.resource_mut::<GameTime>().unwrap().seconds = now;
        schedule.run(world);
        if world.get::<Intent>(walker).unwrap().outcome() == Some(Outcome::Done) {
            return Some(now);
        }
    }
    None
}

#[test]
fn a_walker_opens_a_closed_door_on_its_way_and_takes_the_acts_time() {
    // Through the open door first, for the time the walk takes.
    let (mut world, mut schedule) = walking_world();
    world
        .resource_mut::<Census>()
        .unwrap()
        .ground_mut()
        .unwrap()
        .set_door_open("cottage", true);
    let open = walker(&mut world);
    let through_open = arrival(&mut world, &mut schedule, open, 30.0).expect("it gets in");
    // Then through the closed door: it gets in, the door is open after, and it took the opening
    // act's two seconds longer.
    let (mut world, mut schedule) = walking_world();
    let shut = walker(&mut world);
    let through_shut = arrival(&mut world, &mut schedule, shut, 30.0).expect("it gets in");
    assert_eq!(door_open(&world), Some(true));
    assert!(
        (through_shut - through_open - 2.0).abs() < 0.15,
        "{through_open} then {through_shut}"
    );
}

/// A door stands in its doorway as a thing, but doesn't take the cell from walkers: one goes in
/// through it, and one inside comes out (a bug found scouting the map's stills, Nov 17: every
/// house's door was spawned standing in its doorway, and walkers kept clear of the cell, so
/// nobody went in or out of a house).
#[test]
fn a_door_standing_in_its_doorway_does_not_block_walkers() {
    // In, through the closed door, with the door spawned.
    let (mut world, mut schedule) = walking_world();
    spawn_doors(&mut world, DOOR);
    let going_in = walker(&mut world);
    assert!(
        arrival(&mut world, &mut schedule, going_in, 30.0).is_some(),
        "it gets in past the door"
    );
    // Out, from inside the cottage to the yard.
    let (mut world, mut schedule) = walking_world();
    spawn_doors(&mut world, DOOR);
    let entity = world.spawn((
        Whereabouts(COTTAGE),
        Standing::new((6.5, 4.5), (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Going {
            to: YARD,
            next: YARD,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    assert!(
        arrival(&mut world, &mut schedule, entity, 30.0).is_some(),
        "it gets out past the door"
    );
    assert_eq!(world.get::<Whereabouts>(entity), Some(&Whereabouts(YARD)));
}

// --- warmth from shutting a door, only for one inside (map build 8; decided Nov 16, "Hearths,
// and shutting from inside") ---

use engine_minds::feelings::shelter;

/// Closing gives `fed` (the fixture's one drive) only to one standing indoors.
const INDOOR_ACTS: &str = r#"{ "affordances": [
    { "action": "open_door", "offered_by": "door", "seconds": 2, "door": "open",
      "appeal": { "base": 1 } },
    { "action": "close_door", "offered_by": "door", "seconds": 2, "door": "close",
      "drives_indoors": { "fed": 0.4 }, "appeal": { "base": 1 } }
] }"#;

/// An act may say what it does to its doer's drives only when the doer stands indoors.
#[test]
fn an_act_may_give_drives_only_indoors() {
    let acts = affordances(INDOOR_ACTS).unwrap();
    assert_eq!(acts.get(CLOSE).unwrap().drives_indoors[0], 0.4);
    assert_eq!(acts.get(OPEN).unwrap().drives_indoors[0], 0.0);
    let errors =
        affordances(&INDOOR_ACTS.replace(r#"{ "fed": 0.4 }"#, r#"{ "warmth": 0.4 }"#)).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "affordances[1].drives_indoors.warmth"),
        "{errors:#?}"
    );
}

/// The shelter step marks a standing indoors on a building's floor and not outside it.
#[test]
fn the_shelter_step_marks_a_standing_indoors() {
    let (mut world, _) = world();
    let inside = world.spawn((Drives::default(), SettledAt(0.0)));
    world.insert(inside, Standing::new((5.5, 4.5), (0.0, 1.0)));
    let outside = world.spawn((Drives::default(), SettledAt(0.0)));
    world.insert(outside, Standing::new((5.5, 6.5), (0.0, -1.0)));
    let mut schedule = Schedule::new();
    schedule.add(shelter);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert!(world.get::<Standing>(inside).unwrap().indoors());
    assert!(!world.get::<Standing>(outside).unwrap().indoors());
}

/// Shutting the door gives its indoor drive to one standing indoors, and nothing to one outside.
#[test]
fn shutting_a_door_warms_only_one_inside() {
    for indoors in [false, true] {
        let (mut world, mut schedule) = world();
        world.insert_resource(affordances(INDOOR_ACTS).unwrap());
        let door = spawn_doors(&mut world, DOOR)[0];
        world
            .resource_mut::<Census>()
            .unwrap()
            .ground_mut()
            .unwrap()
            .set_door_open("cottage", true);
        let ada = villager(&mut world, door);
        world.get_mut::<Standing>(ada).unwrap().set_indoors(indoors);
        world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
        schedule.run(&mut world);
        assert!(matches!(
            world.get::<Intent>(ada).unwrap().doing(),
            Doing::Acting {
                affordance: CLOSE,
                ..
            }
        ));
        world.get_mut::<Intent>(ada).unwrap().report(Outcome::Done);
        world.resource_mut::<GameTime>().unwrap().seconds = 3.0;
        schedule.run(&mut world);
        assert_eq!(door_open(&world), Some(false));
        let fed = world.get::<Drives>(ada).unwrap().get(0);
        assert_eq!(fed, if indoors { 0.4 } else { 0.0 }, "indoors {indoors}");
    }
}
