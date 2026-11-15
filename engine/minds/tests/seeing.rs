//! Living Minds, the walkable village, map build 3, third part: in a world on a map a mind
//! perceives what its eyes see, not what shares its region (decided Nov 15, `DECISIONS.md`, "map
//! build 3, where a mind stands" and "trees block sight": 120 degrees ahead to 12 tiles, 2 tiles
//! all round, and what can't be seen through blocks). The census carries the map's ground.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::data::{KindId, WorldSchema};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::standing::{Eyes, Ground, Standing};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);
const NPC: KindId = KindId(0);
const STALL: KindId = KindId(1);

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "mill" }, { "name": "market" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Regions are numbers 0 and 1. NPCs take 2 to 21. Stalls take 22 on, the bakery 22.
fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 20 }, { "name": "stall", "max": 4 } ] }"#,
    )
    .unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada"], "stall": ["bakery"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// Thirty cells by twelve of grass: the mill is the west half and the market the east. A house
/// stands at cells 10 and 11, rows 2 to 4; the bakery's stall at cells 20 to 22, rows 7 and 8;
/// and a little wood at cells 4 to 6, row 10, which can't be seen through.
fn map() -> Map {
    let mut ground = vec![vec!['g'; 30]; 12];
    for cell in ground[10].iter_mut().skip(4).take(3) {
        *cell = 't';
    }
    let area: Vec<String> = (0..12)
        .map(|_| format!("{}{}", "m".repeat(15), "k".repeat(15)))
        .collect();
    let rows = |grid: Vec<String>| {
        grid.iter()
            .map(|row| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let text = format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }},
                          {{ "name": "trees", "letter": "t", "walk": false, "rank": 1,
                             "see_through": false }} ],
             "ground": [{}],
             "areas": [ {{ "name": "mill", "letter": "m" }}, {{ "name": "market", "letter": "k" }} ],
             "area": [{}],
             "things": [ {{ "name": "house", "kind": "house", "at": [10, 2], "size": [2, 3] }},
                         {{ "name": "bakery", "kind": "stall", "at": [20, 7], "size": [3, 2] }} ] }}"#,
        rows(
            ground
                .into_iter()
                .map(|row| row.into_iter().collect())
                .collect()
        ),
        rows(area)
    );
    Map::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

fn world() -> (World, Schedule) {
    let ground = Ground::from_map(&map(), &geography(), EYES).unwrap();
    let mut world = World::new();
    world.insert_resource(numbers());
    world.insert_resource(Census::with_ground(ground));
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

const EAST: (f32, f32) = (1.0, 0.0);

/// An NPC with a number, a region and a standing, that perceives.
fn npc(world: &mut World, number: u32, region: RegionId, at: (f32, f32)) -> Entity {
    let entity = world.spawn((
        Whereabouts(region),
        Kind(NPC),
        WorldNumber(EntityNumber(number)),
        Percepts::default(),
        Relationships::default(),
        KnownEntities::new(&numbers()),
    ));
    world.insert(entity, Standing::new(at, EAST));
    entity
}

fn seen_by(world: &World, npc: Entity) -> Vec<Entity> {
    let mut seen: Vec<Entity> = world
        .get::<Percepts>(npc)
        .unwrap()
        .iter()
        .map(|percept| percept.entity)
        .collect();
    seen.sort_unstable();
    seen
}

fn sorted(mut entities: Vec<Entity>) -> Vec<Entity> {
    entities.sort_unstable();
    entities
}

#[test]
fn a_mind_on_a_map_perceives_what_its_eyes_see() {
    let (mut world, mut schedule) = world();
    // Ada in the mill, facing east.
    let ada = npc(&mut world, 2, MILL, (5.5, 3.5));
    // Three ahead: seen.
    let bob = npc(&mut world, 3, MILL, (8.5, 3.5));
    // Behind the house, eight ahead: not seen.
    let cid = npc(&mut world, 4, MILL, (13.5, 3.5));
    // A step and a half behind her: seen, as close by.
    let dot = npc(&mut world, 5, MILL, (4.0, 3.5));
    // Six to the south, ninety degrees round: not seen.
    let eve = npc(&mut world, 6, MILL, (5.5, 9.5));
    // Across into the market, eleven away and a little south of ahead, past the house's foot:
    // seen. Regions no longer decide what is seen.
    let gus = npc(&mut world, 7, MARKET, (15.5, 8.0));
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), sorted(vec![bob, dot, gus]));
    // And seeing teaches: she knows Gus now.
    assert!(
        world
            .get::<KnownEntities>(ada)
            .unwrap()
            .knows(EntityNumber(7))
    );
    // Bob, also facing east, sees Cid past the house? No: the house is between them too.
    assert!(!seen_by(&world, bob).contains(&cid));
    let _ = eve;
}

#[test]
fn a_thing_is_seen_by_its_near_side() {
    let (mut world, mut schedule) = world();
    // The bakery stands at its stall's middle, inside its own solid cells.
    let bakery = world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(EntityNumber(22)),
    ));
    world.insert(bakery, Standing::new((21.5, 8.0), EAST));
    let hal = npc(&mut world, 8, MARKET, (17.5, 8.0));
    // Far off in the mill, with its back turned to nothing in particular: out of reach.
    let ada = npc(&mut world, 2, MILL, (3.5, 3.5));
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, hal), vec![bakery]);
    assert!(!seen_by(&world, ada).contains(&bakery));
}

#[test]
fn a_wood_hides_what_is_beyond_it() {
    let (mut world, mut schedule) = world();
    // Ada looks east along row 10, across the wood.
    let ada = npc(&mut world, 2, MILL, (2.5, 10.5));
    let beyond = npc(&mut world, 3, MILL, (9.5, 10.5));
    // North-east of her, the line from her passes north of the wood's corner.
    let above = npc(&mut world, 4, MILL, (9.5, 7.5));
    schedule.run(&mut world);
    assert_eq!(seen_by(&world, ada), vec![above]);
    let _ = beyond;
}

#[test]
fn what_has_no_standing_is_not_seen_on_a_map_and_a_mind_with_none_goes_by_its_region() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, 2, MILL, (5.5, 3.5));
    // A bystander with a region and no standing, right where Ada is looking.
    let ghost = world.spawn((Whereabouts(MILL), Kind(NPC)));
    // A mind with no standing perceives as before: everything in its region.
    let ivy = world.spawn((
        Whereabouts(MILL),
        Kind(NPC),
        WorldNumber(EntityNumber(9)),
        Percepts::default(),
        Relationships::default(),
        KnownEntities::new(&numbers()),
    ));
    schedule.run(&mut world);
    assert!(!seen_by(&world, ada).contains(&ghost));
    assert_eq!(seen_by(&world, ivy), sorted(vec![ada, ghost]));
}

#[test]
fn a_census_with_no_ground_is_the_census_as_before() {
    assert!(Census::default().ground().is_none());
    let ground = Ground::from_map(&map(), &geography(), EYES).unwrap();
    assert_eq!(Census::with_ground(ground.clone()).ground(), Some(&ground));
}
