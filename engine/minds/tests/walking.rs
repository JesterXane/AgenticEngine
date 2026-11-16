//! Living Minds, the walkable village, map build 4, first part: on a map a journey is a walk
//! (decided Nov 15, `DECISIONS.md`, "map build 3, where a mind stands": villagers walk 2 tiles a
//! game second). A leg of a journey is a path on the map's open cells to the nearest open cell
//! of the next place, walked at the ground's speed; the mind's region turns to the next place
//! when it gets there.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::data::{FeelingsSchema, WorldSchema};
use engine_minds::decisions::{Doing, Intent, Outcome, finish_on_time};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, SENSES_SET, take_census};
use engine_minds::standing::{Eyes, Ground, Standing};
use engine_minds::walking::{Walking, walk};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);
/// The owner's pace (Nov 15).
const SPEED: f32 = 2.0;

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "mill" }, { "name": "market" } ],
             "links": [ { "between": ["mill", "market"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Thirty cells by twelve of grass. The mill is cells 0 to 9 and the market 20 to 29, with
/// open country between. A fence stands at cell 14, rows 0 to 9, so the way east goes round
/// its south end, rows 10 and 11.
fn map(walled_market: bool) -> Map {
    let area: Vec<String> = (0..12)
        .map(|_| format!("{}{}{}", "m".repeat(10), ".".repeat(10), "k".repeat(10)))
        .collect();
    let ground: Vec<String> = (0..12).map(|_| "g".repeat(30)).collect();
    let rows = |grid: &[String]| {
        grid.iter()
            .map(|row| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    // Walled, a second fence closes the gap at the fence's foot.
    let gap = if walled_market {
        r#", { "name": "gate", "kind": "fence", "at": [14, 10], "size": [1, 2] }"#
    } else {
        ""
    };
    let text = format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "mill", "letter": "m" }}, {{ "name": "market", "letter": "k" }} ],
             "area": [{}],
             "things": [ {{ "name": "fence", "kind": "fence", "at": [14, 0], "size": [1, 10] }}{gap} ] }}"#,
        rows(&ground),
        rows(&area)
    );
    Map::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

fn ground(walled_market: bool) -> Ground {
    let mut ground = Ground::from_map(&map(walled_market), &geography(), EYES).unwrap();
    ground.set_speed(SPEED).unwrap();
    ground
}

fn world(walled_market: bool) -> (World, Schedule) {
    let schema =
        WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap();
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Census::with_ground(ground(walled_market)));
    world.insert_resource(
        Affordances::parse(r#"{ "affordances": [] }"#, &schema, &feelings).unwrap(),
    );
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

const START: (f32, f32) = (4.5, 5.5);

/// A villager at the start, in the mill, setting off for the market at game time 0. The leg's
/// own `seconds` is one: the timer would have it there in a second, which on a map it isn't.
fn walker(world: &mut World) -> Entity {
    let entity = world.spawn((
        Whereabouts(MILL),
        Standing::new(START, (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Going {
            to: MARKET,
            next: MARKET,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    entity
}

/// Plays to game time `seconds`, a step a tenth of a second.
fn play_to(world: &mut World, schedule: &mut Schedule, seconds: f64) {
    let now = world.resource::<GameTime>().unwrap().seconds;
    let mut step = (now * 10.0).round() as u32;
    while f64::from(step) / 10.0 < seconds - 1.0e-9 {
        step += 1;
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 10.0;
        schedule.run(world);
    }
}

fn at(world: &World, entity: Entity) -> (f32, f32) {
    world.get::<Standing>(entity).unwrap().at()
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (across, down) = (a.0 - b.0, a.1 - b.1);
    engine_core::math::sqrt(f64::from(across * across + down * down)) as f32
}

// --- the way ---

#[test]
fn the_way_to_a_place_goes_round_what_cannot_be_walked() {
    let ground = ground(false);
    let way = ground
        .path_to(START, MARKET, &[])
        .expect("a way to the market");
    // It starts where the walker stands and ends in the middle of the market's open cell nearest
    // on foot, round the fence's foot: cell 20 of row 10. Until the owner's answer of Nov 15
    // ("nearest on foot") it was the cell nearest in a straight line, cell 20 of the walker's row.
    assert_eq!(way.first(), Some(&START));
    assert_eq!(way.last(), Some(&(20.5, 10.5)));
    // Every point is on open ground, and it passes the fence below its foot.
    for &(x, y) in &way {
        assert!(ground.walkable(x as u32, y as u32), "{x}, {y}");
    }
    assert!(
        way.iter().any(|&(x, y)| x as u32 == 14 && y as u32 >= 10),
        "{way:?}"
    );
    // Its length is the sum of its steps.
    let length: f32 = way.windows(2).map(|pair| distance(pair[0], pair[1])).sum();
    assert!((Walking::length_of(&way) - length).abs() < 1.0e-4);
    // Where nothing is open there is no way.
    assert_eq!(self::ground(true).path_to(START, MARKET, &[]), None);
}

// --- the walk ---

#[test]
fn a_journey_on_a_map_is_walked_at_the_grounds_pace() {
    let (mut world, mut schedule) = world(false);
    let walker = walker(&mut world);
    play_to(&mut world, &mut schedule, 1.0);
    // A second in, two tiles along a straight first stretch.
    let after_one = at(&world, walker);
    assert!(
        (distance(START, after_one) - 2.0).abs() < 0.01,
        "{after_one:?}"
    );
    // Facing the way it goes.
    let (fx, fy) = world.get::<Standing>(walker).unwrap().facing();
    let way = (after_one.0 - START.0, after_one.1 - START.1);
    let along = (fx * way.0 + fy * way.1) / distance(START, after_one);
    assert!(along > 0.999, "{fx}, {fy} against {way:?}");
    // Still on the way, not where the timer's one second would have put it; still counted in
    // the mill.
    assert_eq!(world.get::<Whereabouts>(walker).unwrap().0, MILL);
    assert_eq!(world.get::<Intent>(walker).unwrap().outcome(), None);
}

#[test]
fn it_gets_there_when_the_way_is_walked_and_is_then_in_the_next_place() {
    let (mut world, mut schedule) = world(false);
    let walker = walker(&mut world);
    play_to(&mut world, &mut schedule, 0.1);
    let length = world.get::<Walking>(walker).unwrap().length();
    let arrives = f64::from(length / SPEED);
    // Just before, still on the way.
    play_to(&mut world, &mut schedule, arrives - 0.15);
    assert_eq!(world.get::<Intent>(walker).unwrap().outcome(), None);
    assert_eq!(world.get::<Whereabouts>(walker).unwrap().0, MILL);
    // Then there.
    play_to(&mut world, &mut schedule, arrives + 0.1);
    assert_eq!(
        world.get::<Intent>(walker).unwrap().outcome(),
        Some(Outcome::Done)
    );
    // At the cell nearest on foot (since Nov 15; it was cell 20 of row 5 before).
    assert_eq!(at(&world, walker), (20.5, 10.5));
    assert_eq!(world.get::<Whereabouts>(walker).unwrap().0, MARKET);
    // Standing still once there, however long the leg is left unfinished.
    play_to(&mut world, &mut schedule, arrives + 3.0);
    assert_eq!(at(&world, walker), (20.5, 10.5));
}

#[test]
fn a_leg_with_no_way_fails_and_the_walker_stays_put() {
    let (mut world, mut schedule) = world(true);
    let walker = walker(&mut world);
    play_to(&mut world, &mut schedule, 0.1);
    assert_eq!(
        world.get::<Intent>(walker).unwrap().outcome(),
        Some(Outcome::Failed)
    );
    assert_eq!(at(&world, walker), START);
    assert_eq!(world.get::<Whereabouts>(walker).unwrap().0, MILL);
}

#[test]
fn a_ground_walks_at_a_pace_that_makes_sense() {
    let mut ground = ground(false);
    assert_eq!(ground.speed(), SPEED);
    for wrong in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(ground.set_speed(wrong).is_err(), "{wrong}");
    }
    assert_eq!(ground.speed(), SPEED);
}

#[test]
fn without_a_ground_nobody_walks() {
    // A census with no ground: the walk leaves everyone alone, and the timer does its work.
    let schema =
        WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap();
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Census::default());
    world.insert_resource(
        Affordances::parse(r#"{ "affordances": [] }"#, &schema, &feelings).unwrap(),
    );
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(walk.in_set(decisions).after("take_census"));
    schedule.add(finish_on_time.in_set(decisions).after("walk"));
    schedule.build(&mut world).unwrap();
    let walker = world.spawn((
        Whereabouts(MILL),
        Intent::new(Doing::Going {
            to: MARKET,
            next: MARKET,
            since: 0.0,
            seconds: 1.0,
        }),
    ));
    play_to(&mut world, &mut schedule, 1.0);
    assert_eq!(world.get::<Whereabouts>(walker).unwrap().0, MARKET);
    assert_eq!(
        world.get::<Intent>(walker).unwrap().outcome(),
        Some(Outcome::Done)
    );
}

// --- stepping round each other (decided Nov 15, `DECISIONS.md`, "map builds 3 and 4":
// villagers steer round one another and don't stop on an occupied cell) ---

#[test]
fn a_way_goes_round_taken_cells_and_ends_on_a_free_one() {
    let ground = ground(false);
    // Someone stands three cells along the walker's row.
    let way = ground.path_to(START, MARKET, &[(7, 5)]).unwrap();
    assert!(
        way.iter().all(|&(x, y)| (x as u32, y as u32) != (7, 5)),
        "{way:?}"
    );
    // With the market's nearest cell on foot taken, the way ends on the next nearest, cells 20
    // of rows 9 and 11, each 18.4 tiles: the first of the two in reading order.
    let way = ground.path_to(START, MARKET, &[(20, 10)]).unwrap();
    assert_eq!(way.last(), Some(&(20.5, 9.5)));
}

/// A walker at a spot, setting off for the market at game time 0.
fn walker_at(world: &mut World, at: (f32, f32)) -> Entity {
    let entity = world.spawn((
        Whereabouts(MILL),
        Standing::new(at, (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Going {
            to: MARKET,
            next: MARKET,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    entity
}

#[test]
fn two_walkers_to_one_place_stop_on_different_cells() {
    let (mut world, mut schedule) = world(false);
    // Side by side, so the market's nearest cell is the same for both.
    let ada = walker_at(&mut world, (4.5, 5.5));
    let bob = walker_at(&mut world, (5.5, 5.5));
    play_to(&mut world, &mut schedule, 20.0);
    for walker in [ada, bob] {
        assert_eq!(
            world.get::<Intent>(walker).unwrap().outcome(),
            Some(Outcome::Done)
        );
    }
    assert_ne!(at(&world, ada), at(&world, bob));
}

#[test]
fn a_walker_goes_round_one_standing_in_its_way() {
    let (mut world, mut schedule) = world(false);
    // Cid stands in the gap at the fence's foot, the nearer of its two cells.
    let cid = world.spawn((Whereabouts(MILL), Standing::new((14.5, 10.5), (0.0, 1.0))));
    let walker = walker(&mut world);
    play_to(&mut world, &mut schedule, 0.1);
    let way = world.get::<Walking>(walker).unwrap().way().to_vec();
    let cids = at(&world, cid);
    assert!(
        way.iter()
            .all(|&(x, y)| (x as u32, y as u32) != (cids.0 as u32, cids.1 as u32)),
        "{way:?}"
    );
}

// --- how far a walk is, for weighing a trip (decided Nov 15, `DECISIONS.md`, "what a trip
// costs on a map": the link cost plus a smaller weight per tile walked) ---

#[test]
fn the_walk_to_a_place_is_as_long_as_its_way() {
    let ground = ground(false);
    let way = ground.path_to(START, MARKET, &[]).unwrap();
    let walk = ground.walk_to(START, MARKET).expect("a walk to the market");
    // Read from a field worked out once: a straight step 1, a diagonal 1.4. The nearest market
    // cell on foot is round the fence's foot, cell 20 of row 10: five diagonals and eleven
    // straight steps, 18 tiles. A walker's way still heads for the cell nearest in a straight
    // line, cell 20 of row 5, and is the longer for it.
    assert!((walk - 18.0).abs() < 1.0e-4, "{walk}");
    assert!(
        walk < Walking::length_of(&way),
        "{walk} against {}",
        Walking::length_of(&way)
    );
    // From inside the place, nothing; from where there is no way, no walk.
    assert_eq!(ground.walk_to((25.5, 5.5), MARKET), Some(0.0));
    assert_eq!(self::ground(true).walk_to(START, MARKET), None);
}

/// Walkers head for the cell nearest on foot (decided Nov 15, `DECISIONS.md`, "map build 5,
/// insides": "Yes, nearest on foot"), so a way is as long as the walk a trip is costed by.
#[test]
fn a_way_ends_at_the_places_cell_nearest_on_foot() {
    let ground = ground(false);
    let way = ground.path_to(START, MARKET, &[]).unwrap();
    let walk = ground.walk_to(START, MARKET).unwrap();
    let length = Walking::length_of(&way);
    // The way starts at the walker's spot, the middle of its cell, so it measures as the field,
    // but for a diagonal: 1.4 in the field and the square root of 2 on the way.
    assert!((length - walk).abs() < 0.1, "{length} against {walk}");
    let &(x, y) = way.last().unwrap();
    assert_eq!(ground.place_at((x, y)), Some(MARKET));
    // Round the fence's foot: five diagonals and eleven straight steps to cell 20 of row 10.
    assert_eq!((x, y), (20.5, 10.5));
}
