//! Living Minds, the walkable village, map build 5: minds on several maps (decided Nov 15,
//! `DECISIONS.md`, "map build 5, insides": an inside on "a map document of its own, and the
//! engine learns to hold several maps at once"; `docs/design/minds-village-map.md`, "Map build
//! 5, the rest", step 5). A standing says which map it is on; the census holds a ground for each
//! map; and seeing, reach and walking compare places on the same map only. Crossing between maps
//! by a door comes next.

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

const YARD: RegionId = RegionId(0);
const INN: RegionId = RegionId(1);
const NPC: KindId = KindId(0);
/// The map each is on: the yard first, the inn's room second.
const OUTSIDE: u8 = 0;
const INSIDE: u8 = 1;

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "yard" }, { "name": "inn" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

/// Twenty cells by ten of grass, the yard, with the inn, eight by six at cells 6 to 13, rows 1
/// to 6, its inside on the map "inn" and its door in its south side.
fn yard() -> Ground {
    let rows = |row: &str| {
        (0..10)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "yard", "letter": "y" }} ],
             "area": [{}],
             "things": [ {{ "name": "inn", "kind": "hearth", "at": [6, 1], "size": [8, 6],
                           "inside": {{ "door": ["south", 3], "map": "inn" }} }} ] }}"#,
        rows(&"g".repeat(20)),
        rows(&"y".repeat(20))
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let mut ground = Ground::from_map(&map, &geography(), EYES).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

/// The inn's room: ten cells by eight of floor inside a wall a cell thick, all of it the inn,
/// with a pillar at cell 4 of row 4 and its entrance at cell 4 of row 6, gone out by the south.
fn room() -> Ground {
    let ground = [
        "wwwwwwwwww",
        "wffffffffw",
        "wffffffffw",
        "wffffffffw",
        "wfffpffffw",
        "wffffffffw",
        "wffffffffw",
        "wwwwwwwwww",
    ];
    let rows = |grid: &[&str]| {
        grid.iter()
            .map(|row| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let area: Vec<&str> = (0..8).map(|_| "iiiiiiiiii").collect();
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "floor", "letter": "f", "walk": true, "rank": 0 }},
                          {{ "name": "wall", "letter": "w", "walk": false, "rank": 1,
                             "see_through": false }},
                          {{ "name": "pillar", "letter": "p", "walk": false, "rank": 2,
                             "see_through": false }} ],
             "ground": [{}],
             "areas": [ {{ "name": "inn", "letter": "i" }} ],
             "area": [{}],
             "entrance": {{ "at": [4, 6], "side": "south" }} }}"#,
        rows(&ground),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let mut ground = Ground::from_map(&map, &geography(), EYES).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

fn census() -> Census {
    Census::with_grounds(vec![yard(), room()])
}

#[test]
fn a_standing_says_which_map_it_is_on() {
    let outside = Standing::new((3.5, 8.5), (1.0, 0.0));
    assert_eq!(outside.map(), OUTSIDE);
    let inside = Standing::on(INSIDE, (3.5, 3.5), (1.0, 0.0));
    assert_eq!(inside.map(), INSIDE);
    assert_eq!(inside.at(), (3.5, 3.5));
}

#[test]
fn the_census_holds_a_ground_for_each_map() {
    let census = census();
    assert_eq!(census.grounds().len(), 2);
    assert_eq!(
        census.ground_of(INSIDE).unwrap().place_at((3.5, 3.5)),
        Some(INN)
    );
    assert_eq!(
        census.ground_of(OUTSIDE).unwrap().place_at((3.5, 3.5)),
        Some(YARD)
    );
    assert!(census.ground_of(2).is_none());
    // The first map's is the ground of a world on one map, as before.
    assert_eq!(census.ground(), census.ground_of(OUTSIDE));
}

/// Regions are numbers 0 and 1; NPCs take 2 to 5.
fn numbers() -> EntityNumbers {
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 4 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &world, &geography()).unwrap();
    EntityNumbers::new(&geography(), &world, &start)
}

fn perceiving() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(numbers());
    world.insert_resource(census());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn npc(world: &mut World, number: u32, region: RegionId, standing: Standing) -> Entity {
    let entity = world.spawn((
        Whereabouts(region),
        Kind(NPC),
        WorldNumber(EntityNumber(number)),
        Percepts::default(),
        Relationships::default(),
        KnownEntities::new(&numbers()),
    ));
    world.insert(entity, standing);
    entity
}

fn seen_by(world: &World, npc: Entity) -> Vec<Entity> {
    world
        .get::<Percepts>(npc)
        .unwrap()
        .iter()
        .map(|percept| percept.entity)
        .collect()
}

#[test]
fn minds_on_different_maps_do_not_see_each_other_whatever_their_places() {
    let (mut world, mut schedule) = perceiving();
    // Ada in the yard and Bob in the inn's room, at the same numbers and facing each other.
    let ada = npc(&mut world, 2, YARD, Standing::new((3.5, 3.5), (1.0, 0.0)));
    let bob = npc(
        &mut world,
        3,
        INN,
        Standing::on(INSIDE, (4.5, 3.5), (-1.0, 0.0)),
    );
    // Cid in the room with Bob, three cells off and in his sight.
    let cid = npc(
        &mut world,
        4,
        INN,
        Standing::on(INSIDE, (1.5, 3.5), (1.0, 0.0)),
    );
    schedule.run(&mut world);
    assert!(seen_by(&world, ada).is_empty());
    assert_eq!(seen_by(&world, bob), vec![cid]);
    assert!(seen_by(&world, cid).contains(&bob));
}

#[test]
fn a_way_is_found_on_the_walkers_own_map() {
    let census = census();
    // In the room, round its pillar; the yard has no pillar there.
    let room = census.ground_of(INSIDE).unwrap();
    let way = room.path_to((4.5, 2.5), INN, &[]).unwrap();
    assert_eq!(way.len(), 2, "already in the inn: {way:?}");
    let walk = room.walk_to((4.5, 2.5), INN).unwrap();
    assert_eq!(walk, 0.0);
    assert!(!room.walkable(4, 4));
    assert!(census.ground_of(OUTSIDE).unwrap().walkable(4, 4));
}

#[test]
fn a_loud_thing_on_one_map_is_not_heard_on_another_yet() {
    use engine_minds::data::FeelingsSchema;
    use engine_minds::events::{EventKindId, EventKinds, Happened, hear, witness};
    use engine_minds::feelings::{GameTime, Moods, SettledAt};
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap();
    let kinds = EventKinds::parse(
        r#"{ "events": [ { "name": "brawl", "moods": { "afraid": 0.4 },
                           "loud": { "tiles": 20, "through_walls": 12 } } ] }"#,
        &feelings,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds);
    world.insert_resource(feelings);
    world.insert_resource(numbers());
    world.insert_resource(geography());
    world.insert_resource(census());
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.add(hear.in_set(SENSES_SET).after("witness"));
    schedule.build(&mut world).unwrap();
    // One in the yard and one in the room, each three cells from the brawl's spot on the room's
    // map, facing away from it.
    let listener = |world: &mut World, map: u8, region: RegionId| {
        world.spawn((
            Whereabouts(region),
            Standing::on(map, (1.5, 3.5), (-1.0, 0.0)),
            Percepts::default(),
            Moods::default(),
            SettledAt(0.0),
        ))
    };
    let outside = listener(&mut world, OUTSIDE, YARD);
    let inside = listener(&mut world, INSIDE, INN);
    world.send_message(Happened::of_kind(EventKindId(0), INN).at_spot_on(INSIDE, (4.5, 3.5)));
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    let afraid = |world: &World, who: Entity| world.get::<Moods>(who).unwrap().get(0);
    assert!((afraid(&world, inside) - 0.2).abs() < 1.0e-4);
    assert_eq!(afraid(&world, outside), 0.0);
}
