//! Living Minds, the walkable village, map build 4, third part: acts face to face (decided Nov
//! 15, `DECISIONS.md`, "map builds 3 and 4": "Walk up to them first"; and a thing is used from a
//! cell beside it). On a map a mind that has chosen to do something to someone, or at a thing,
//! first walks to a cell beside them; the act's own time begins when it gets there.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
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
const COMFORT: AffordanceId = AffordanceId(0);
const EAT: AffordanceId = AffordanceId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "mill" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Thirty cells by twelve of grass, all of it the mill. A stall stands at cells 20 to 22, rows
/// 4 and 5, and a well at cell 25 of row 9; and, walled, a ring of fence round cell 10 of row 5 keeps anyone from it.
fn map(ring: bool) -> Map {
    let rows = |row: String| {
        (0..12)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let fence = if ring {
        r#", { "name": "n", "kind": "fence", "at": [9, 4], "size": [3, 1] },
             { "name": "s", "kind": "fence", "at": [9, 6], "size": [3, 1] },
             { "name": "w", "kind": "fence", "at": [9, 5] },
             { "name": "e", "kind": "fence", "at": [11, 5] }"#
    } else {
        ""
    };
    let text = format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "mill", "letter": "m" }} ],
             "area": [{}],
             "things": [ {{ "name": "bakery", "kind": "stall", "at": [20, 4], "size": [3, 2] }},
                         {{ "name": "well", "kind": "well", "at": [25, 9] }}{fence} ] }}"#,
        rows("g".repeat(30)),
        rows("m".repeat(30))
    );
    Map::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn world(ring: bool) -> (World, Schedule) {
    let schema = WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "stall", "max": 2 } ] }"#,
    )
    .unwrap();
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap();
    let acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "comfort", "offered_by": "villager", "seconds": 8,
              "to_them": { "moods": { "afraid": -0.3 } } },
            { "action": "eat", "offered_by": "stall", "seconds": 20, "drives": { "fed": 0.7 } }
        ] }"#,
        &schema,
        &feelings,
    )
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let mut ground = Ground::from_map(
        &map(ring),
        &geography(),
        Eyes {
            degrees: 120.0,
            reach: 12.0,
            near: 2.0,
        },
    )
    .unwrap();
    ground.set_speed(2.0).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Census::with_ground(ground));
    world.insert_resource(acts);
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

/// Someone standing at a spot, with nothing in hand.
fn bystander(world: &mut World, at: (f32, f32)) -> Entity {
    world.spawn((Whereabouts(MILL), Standing::new(at, (0.0, 1.0))))
}

/// A walker at a spot, that began this act on this target at game time 0.
fn doer(world: &mut World, at: (f32, f32), affordance: AffordanceId, target: Entity) -> Entity {
    let entity = world.spawn((
        Whereabouts(MILL),
        Standing::new(at, (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Acting {
            affordance,
            target,
            since: 0.0,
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

fn outcome(world: &World, entity: Entity) -> Option<Outcome> {
    world.get::<Intent>(entity).unwrap().outcome()
}

#[test]
fn a_mind_walks_up_to_the_one_it_comforts_and_then_takes_its_time() {
    let (mut world, mut schedule) = world(false);
    let bob = bystander(&mut world, (10.5, 5.5));
    let ada = doer(&mut world, (4.5, 5.5), COMFORT, bob);
    play_to(&mut world, &mut schedule, 1.0);
    let after_one = at(&world, ada);
    assert!(
        (after_one.0 - 6.5).abs() < 0.01 && (after_one.1 - 5.5).abs() < 0.01,
        "{after_one:?}"
    );
    // Five tiles to the cell beside him take two and a half seconds; there she stops, facing him.
    play_to(&mut world, &mut schedule, 3.0);
    assert_eq!(at(&world, ada), (9.5, 5.5));
    assert_eq!(world.get::<Standing>(ada).unwrap().facing(), (1.0, 0.0));
    play_to(&mut world, &mut schedule, 5.0);
    assert_eq!(at(&world, ada), (9.5, 5.5));
    // The comfort's eight seconds begin when she gets there: done at 10.5, not at 8.
    play_to(&mut world, &mut schedule, 10.2);
    assert_eq!(outcome(&world, ada), None);
    play_to(&mut world, &mut schedule, 10.8);
    assert_eq!(outcome(&world, ada), Some(Outcome::Done));
    // He was never moved.
    assert_eq!(at(&world, bob), (10.5, 5.5));
}

#[test]
fn a_mind_eats_from_a_cell_beside_the_stall() {
    let (mut world, mut schedule) = world(false);
    // The bakery stands at its stall's middle.
    let bakery = bystander(&mut world, (21.5, 5.0));
    let ada = doer(&mut world, (4.5, 5.5), EAT, bakery);
    // The nearest cell beside the stall is cell 19 of row 5, fifteen tiles off.
    play_to(&mut world, &mut schedule, 8.0);
    assert_eq!(at(&world, ada), (19.5, 5.5));
    play_to(&mut world, &mut schedule, 27.3);
    assert_eq!(outcome(&world, ada), None);
    play_to(&mut world, &mut schedule, 27.8);
    assert_eq!(outcome(&world, ada), Some(Outcome::Done));
}

#[test]
fn a_mind_already_beside_the_other_starts_at_once() {
    let (mut world, mut schedule) = world(false);
    let bob = bystander(&mut world, (10.5, 5.5));
    let ada = doer(&mut world, (9.5, 6.5), COMFORT, bob);
    play_to(&mut world, &mut schedule, 7.9);
    assert_eq!(outcome(&world, ada), None);
    assert_eq!(at(&world, ada), (9.5, 6.5));
    play_to(&mut world, &mut schedule, 8.1);
    assert_eq!(outcome(&world, ada), Some(Outcome::Done));
}

#[test]
fn an_act_on_someone_out_of_reach_fails() {
    let (mut world, mut schedule) = world(true);
    // Bob is fenced in all round.
    let bob = bystander(&mut world, (10.5, 5.5));
    let ada = doer(&mut world, (4.5, 5.5), COMFORT, bob);
    play_to(&mut world, &mut schedule, 0.2);
    assert_eq!(outcome(&world, ada), Some(Outcome::Failed));
    assert_eq!(at(&world, ada), (4.5, 5.5));
}

#[test]
fn an_act_on_something_with_no_standing_runs_on_time_as_before() {
    let (mut world, mut schedule) = world(false);
    let ghost = world.spawn((Whereabouts(MILL),));
    let ada = doer(&mut world, (4.5, 5.5), COMFORT, ghost);
    play_to(&mut world, &mut schedule, 8.1);
    assert_eq!(outcome(&world, ada), Some(Outcome::Done));
    assert_eq!(at(&world, ada), (4.5, 5.5));
}

// --- stepping round each other (decided Nov 15: no two stop on one cell; a thing is used by as
// many as fit round it, and one who finds no room chooses again) ---

#[test]
fn a_mind_stops_beside_the_other_on_a_cell_nobody_stands_on() {
    let (mut world, mut schedule) = world(false);
    let bob = bystander(&mut world, (10.5, 5.5));
    // Cid already stands on the cell beside Bob nearest Ada.
    let cid = bystander(&mut world, (9.5, 5.5));
    let ada = doer(&mut world, (4.5, 5.5), COMFORT, bob);
    play_to(&mut world, &mut schedule, 4.0);
    let hers = at(&world, ada);
    assert_ne!(hers, at(&world, cid));
    // Beside Bob all the same, on the nearest free cell: the first in reading order of the two.
    assert_eq!(hers, (9.5, 4.5));
}

#[test]
fn one_who_finds_no_room_round_a_thing_does_not_go() {
    let (mut world, mut schedule) = world(false);
    // The well stands at its own cell; all eight round it are taken.
    let well = bystander(&mut world, (25.5, 9.5));
    for (x, y) in [
        (24, 8),
        (25, 8),
        (26, 8),
        (24, 9),
        (26, 9),
        (24, 10),
        (25, 10),
        (26, 10),
    ] {
        bystander(&mut world, (x as f32 + 0.5, y as f32 + 0.5));
    }
    let ada = doer(&mut world, (4.5, 5.5), EAT, well);
    play_to(&mut world, &mut schedule, 0.2);
    assert_eq!(outcome(&world, ada), Some(Outcome::Failed));
    assert_eq!(at(&world, ada), (4.5, 5.5));
}
