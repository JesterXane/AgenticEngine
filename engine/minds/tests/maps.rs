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
fn yard_map() -> Map {
    let rows = |row: &str| {
        (0..10)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    Map::parse(&format!(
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
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn yard() -> Ground {
    let mut ground = Ground::from_map(&yard_map(), &geography(), EYES).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

/// The inn's room: ten cells by eight of floor inside a wall a cell thick, all of it the inn,
/// with a pillar at cell 4 of row 4 and its entrance at cell 4 of row 6, gone out by the south.
fn room_map() -> Map {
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
    Map::parse(&format!(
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
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn room() -> Ground {
    let mut ground = Ground::from_map(&room_map(), &geography(), EYES).unwrap();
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

// --- crossing between maps by a door (map build 5; `docs/design/minds-village-map.md`, "Map
// build 5, the rest", step 5) ---

use engine_map::Side;
use engine_minds::decisions::{Doing, Intent, Outcome, finish_on_time};
use engine_minds::feelings::GameTime;
use engine_minds::standing::{Link, link_maps};
use engine_minds::walking::{Walking, walk};

/// The yard and the inn's room, linked: their grounds and the link by the inn's door.
fn linked() -> (Vec<Ground>, Vec<Link>) {
    let (yard, room) = (yard_map(), room_map());
    let (mut grounds, links) =
        link_maps(&[("village", &yard), ("inn", &room)], &geography(), EYES).unwrap();
    for ground in &mut grounds {
        ground.set_speed(2.0).unwrap();
    }
    (grounds, links)
}

#[test]
fn a_building_whose_inside_is_another_map_links_the_two() {
    let (grounds, links) = linked();
    assert_eq!(grounds.len(), 2);
    // The inn's door is in its south side three along: from cell 9 of row 6, out to row 7.
    assert_eq!(
        links,
        vec![Link {
            building: "inn".into(),
            outside: (OUTSIDE, (9, 7)),
            inside: (INSIDE, (4, 6)),
            sides: (Side::South, Side::South),
        }]
    );
    // A building whose inside's map isn't given, or a map without an entrance, is refused.
    let (yard, room) = (yard_map(), room_map());
    assert!(link_maps(&[("village", &yard)], &geography(), EYES).is_err());
    let doorless = Map::parse(&room.to_text().replace(
        ",\n  \"entrance\": { \"at\": [4, 6], \"side\": \"south\" }",
        "",
    ))
    .unwrap();
    assert!(
        link_maps(
            &[("village", &yard), ("inn", &doorless)],
            &geography(),
            EYES
        )
        .is_err()
    );
}

fn walking_world(open: bool) -> (World, Schedule) {
    use engine_minds::affordances::Affordances;
    use engine_minds::data::FeelingsSchema;
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap();
    let schema = WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 4 }, { "name": "door", "max": 4 } ] }"#,
    )
    .unwrap();
    let acts = Affordances::parse(
        r#"{ "affordances": [ { "action": "open_door", "offered_by": "door", "seconds": 2,
                                "door": "open" } ] }"#,
        &schema,
        &feelings,
    )
    .unwrap();
    let (grounds, links) = linked();
    let mut census = Census::with_maps(grounds, links);
    census
        .ground_of_mut(OUTSIDE)
        .unwrap()
        .set_door_open("inn", open);
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(census);
    world.insert_resource(acts);
    let decisions = engine_minds::Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(walk.in_set(decisions).after("take_census"));
    schedule.add(finish_on_time.in_set(decisions).after("walk"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A walker in the yard west of the inn, setting off for the inn at game time 0.
fn to_the_inn(world: &mut World) -> Entity {
    let entity = world.spawn((
        Whereabouts(YARD),
        Standing::new((2.5, 8.5), (1.0, 0.0)),
        Walking::default(),
    ));
    world.insert(
        entity,
        Intent::new(Doing::Going {
            to: INN,
            next: INN,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    entity
}

/// Plays a step a tenth of a second until the walker is there, or `seconds` pass.
fn arrives(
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
fn a_walker_goes_through_the_door_onto_the_other_map() {
    let (mut world, mut schedule) = walking_world(true);
    let walker = to_the_inn(&mut world);
    let open = arrives(&mut world, &mut schedule, walker, 30.0).expect("it gets in");
    let standing = *world.get::<Standing>(walker).unwrap();
    assert_eq!(standing.map(), INSIDE);
    assert_eq!(world.get::<Whereabouts>(walker), Some(&Whereabouts(INN)));
    // Just inside, at the entrance.
    assert_eq!(standing.at(), (4.5, 6.5));
    // Through the closed door it opens it on the way, which takes the act's two seconds.
    let (mut world, mut schedule) = walking_world(false);
    let walker = to_the_inn(&mut world);
    let shut = arrives(&mut world, &mut schedule, walker, 30.0).expect("it gets in");
    assert!((shut - open - 2.0).abs() < 0.25, "{open} then {shut}");
    let census = world.resource::<Census>().unwrap();
    assert_eq!(
        census.ground_of(OUTSIDE).unwrap().door_open("inn"),
        Some(true)
    );
}

#[test]
fn a_walker_goes_out_by_the_door_it_came_in_by() {
    let (mut world, mut schedule) = walking_world(true);
    let walker = world.spawn((
        Whereabouts(INN),
        Standing::on(INSIDE, (7.5, 2.5), (0.0, 1.0)),
        Walking::default(),
    ));
    world.insert(
        walker,
        Intent::new(Doing::Going {
            to: YARD,
            next: YARD,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    arrives(&mut world, &mut schedule, walker, 30.0).expect("it gets out");
    let standing = *world.get::<Standing>(walker).unwrap();
    assert_eq!(standing.map(), OUTSIDE);
    assert_eq!(standing.at(), (9.5, 7.5), "in front of the inn's door");
    assert_eq!(world.get::<Whereabouts>(walker), Some(&Whereabouts(YARD)));
}

/// One who comes through a door faces on into the room, and one who goes out faces away from the
/// door, whichever way it was walking up to it (a bug found Nov 17, scouting the walkable
/// village's stills: a villager walking along the inn's front came in facing the wall, saw
/// nothing of the room and went straight out again).
#[test]
fn through_a_door_one_faces_on_the_way_it_went() {
    // In, walking west along the inn's front to its door: facing north into the room.
    let (mut world, mut schedule) = walking_world(true);
    let walker = to_the_inn(&mut world);
    world
        .get_mut::<Standing>(walker)
        .unwrap()
        .stand((16.5, 7.5));
    arrives(&mut world, &mut schedule, walker, 30.0).expect("it gets in");
    let standing = *world.get::<Standing>(walker).unwrap();
    assert_eq!(standing.map(), INSIDE);
    assert_eq!(standing.facing(), (0.0, -1.0));
    // Out, walking east along the room's south wall to its entrance: facing south, away.
    let (mut world, mut schedule) = walking_world(true);
    let walker = world.spawn((
        Whereabouts(INN),
        Standing::on(INSIDE, (1.5, 6.5), (1.0, 0.0)),
        Walking::default(),
    ));
    world.insert(
        walker,
        Intent::new(Doing::Going {
            to: YARD,
            next: YARD,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    arrives(&mut world, &mut schedule, walker, 30.0).expect("it gets out");
    let standing = *world.get::<Standing>(walker).unwrap();
    assert_eq!(standing.map(), OUTSIDE);
    assert_eq!(standing.facing(), (0.0, 1.0));
}

/// A trip to a place on another map is weighed by its walk too (decided Nov 15, "what a trip
/// costs on a map"): to the door, through, and on to the place.
#[test]
fn the_walk_to_a_place_on_another_map_goes_by_its_door() {
    let (grounds, links) = linked();
    let census = Census::with_maps(grounds, links);
    let outside = Standing::new((2.5, 8.5), (1.0, 0.0));
    // To the cell in front of the inn's door, and no further: just inside is the inn.
    let to_door = census
        .ground_of(OUTSIDE)
        .unwrap()
        .walk_to_cell((2.5, 8.5), (9, 7))
        .unwrap();
    let walk = census.walk_to(&outside, INN).unwrap();
    assert!((walk - to_door).abs() < 1.0e-4, "{walk} against {to_door}");
    assert!(walk > 6.0);
    // On its own map a place's walk is the map's own.
    assert_eq!(census.walk_to(&outside, YARD), Some(0.0));
    // From inside, out to the yard: to the entrance, through, and there.
    let inside = Standing::on(INSIDE, (7.5, 2.5), (0.0, 1.0));
    let out = census.walk_to(&inside, YARD).unwrap();
    let to_entrance = census
        .ground_of(INSIDE)
        .unwrap()
        .walk_to_cell((7.5, 2.5), (4, 6))
        .unwrap();
    assert!(
        (out - to_entrance).abs() < 1.0e-4,
        "{out} against {to_entrance}"
    );
    // The route: one door each way.
    assert_eq!(census.route(OUTSIDE, INN), Some(vec![0]));
    assert_eq!(census.route(INSIDE, YARD), Some(vec![0]));
    assert_eq!(census.route(OUTSIDE, YARD), Some(vec![]));
}

// --- seeing and hearing through a door between maps (decided Nov 15, `DECISIONS.md`: a closed
// door is heard through and not seen through; through an open one the eyes see as far as they
// reach, onto the other map too) ---

fn linked_census(open: bool) -> Census {
    let (grounds, links) = linked();
    let mut census = Census::with_maps(grounds, links);
    census
        .ground_of_mut(OUTSIDE)
        .unwrap()
        .set_door_open("inn", open);
    census
}

#[test]
fn through_an_open_door_one_sees_onto_the_other_map() {
    let census = linked_census(true);
    // In the yard two cells south of the cell in front of the inn's door, looking north at it.
    let looking_in = Standing::new((9.5, 9.5), (0.0, -1.0));
    // In the room, three cells in from the entrance and one to the east.
    let within = (INSIDE, (5.5, 3.5));
    assert!(census.sees(&looking_in, within));
    // Not through a closed door; not looking away; not far past the eyes' reach.
    assert!(!linked_census(false).sees(&looking_in, within));
    let looking_away = Standing::new((9.5, 9.5), (0.0, 1.0));
    assert!(!census.sees(&looking_away, within));
    // From inside, looking out through the open door at someone in the yard.
    let looking_out = Standing::on(INSIDE, (4.5, 5.5), (0.0, 1.0));
    assert!(census.sees(&looking_out, (OUTSIDE, (9.5, 9.5))));
    assert!(!linked_census(false).sees(&looking_out, (OUTSIDE, (9.5, 9.5))));
    // Not through the inn's wall, beside the door: off to the side of the doorway.
    let beside = Standing::new((5.5, 7.5), (1.0, 0.0));
    assert!(!census.sees(&beside, within));
    // On the same map the census sees as the ground does.
    assert!(census.sees(&looking_in, (OUTSIDE, (9.5, 8.5))));
}

#[test]
fn a_loud_thing_is_heard_through_a_door_between_maps() {
    let census = linked_census(false);
    let spot = (INSIDE, (5.5, 3.5));
    // From the sound to the entrance, a cell through the door, and on to the hearer.
    let near = Standing::new((9.5, 9.5), (-1.0, 0.0));
    let (far, clear) = census.heard_through(&near, spot).unwrap();
    assert!(
        (far - (10.0_f32.sqrt() + 1.0 + 2.0)).abs() < 1.0e-3,
        "{far}"
    );
    assert!(!clear, "the door is shut");
    // Through the open door, with nothing in the way either side, it is clear.
    let (_, clear) = linked_census(true).heard_through(&near, spot).unwrap();
    assert!(clear);
    // From the same map it is no business of this.
    assert!(
        census
            .heard_through(&Standing::on(INSIDE, (1.5, 1.5), (1.0, 0.0)), spot)
            .is_none()
    );
}

#[test]
fn one_in_the_yard_perceives_one_in_the_inn_through_its_open_door() {
    let census = |open: bool| linked_census(open);
    for open in [true, false] {
        let mut world = World::new();
        world.insert_resource(numbers());
        world.insert_resource(census(open));
        let mut schedule = Schedule::new();
        schedule.add(take_census.in_set(SENSES_SET));
        schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
        schedule.build(&mut world).unwrap();
        let ada = npc(&mut world, 2, YARD, Standing::new((9.5, 9.5), (0.0, -1.0)));
        let bob = npc(
            &mut world,
            3,
            INN,
            Standing::on(INSIDE, (5.5, 3.5), (0.0, 1.0)),
        );
        schedule.run(&mut world);
        assert_eq!(seen_by(&world, ada).contains(&bob), open, "open: {open}");
        assert_eq!(seen_by(&world, bob).contains(&ada), open, "open: {open}");
    }
}

#[test]
fn a_brawl_in_the_inn_is_heard_in_the_yard_through_its_shut_door() {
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
    world.insert_resource(linked_census(false));
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.add(hear.in_set(SENSES_SET).after("witness"));
    schedule.build(&mut world).unwrap();
    let listener = |world: &mut World, at: (f32, f32)| {
        world.spawn((
            Whereabouts(YARD),
            Standing::new(at, (-1.0, 0.0)),
            Percepts::default(),
            Moods::default(),
            SettledAt(0.0),
        ))
    };
    // About six tiles by way of the door; and about fourteen, past the twelve a shut door lets a
    // sound carry.
    let near = listener(&mut world, (9.5, 9.5));
    let far = listener(&mut world, (19.5, 9.5));
    world.send_message(Happened::of_kind(EventKindId(0), INN).at_spot_on(INSIDE, (5.5, 3.5)));
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    let afraid = |world: &World, who: Entity| world.get::<Moods>(who).unwrap().get(0);
    assert!(
        (afraid(&world, near) - 0.2).abs() < 1.0e-4,
        "{}",
        afraid(&world, near)
    );
    assert_eq!(afraid(&world, far), 0.0);
    // It turns to the door the sound came through.
    assert_eq!(world.get::<Standing>(near).unwrap().facing(), (0.0, -1.0));
}
