//! Living Minds, the walkable village, map build 6: the player character (decided Nov 15–16,
//! `DECISIONS.md`: "A character you walk around"; "Walk, look, open minds"; keys and click to
//! walk, 2 tiles a second as a villager, walking into a door opens it and E opens or shuts one
//! beside, and the player is blocked by villagers). The game fills a `PlayerControl` from its
//! keys and clicks; `move_player` walks the player on the minds' ground.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::places::Whereabouts;
use engine_minds::player::{PlayerControl, move_player};
use engine_minds::senses::{Census, Player, SENSES_SET, take_census};
use engine_minds::standing::{Eyes, Standing, link_maps};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const YARD: RegionId = RegionId(0);
const COTTAGE: RegionId = RegionId(1);
const INN: RegionId = RegionId(2);
const OUTSIDE: u8 = 0;
const INSIDE: u8 = 1;

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "yard" }, { "name": "cottage" }, { "name": "inn" } ],
             "links": [], "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn rows(grid: &[String]) -> String {
    grid.iter()
        .map(|row| format!("\"{row}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Twenty cells by twelve of grass, the yard; a cottage of four by three at cells 2 to 5, rows 2
/// to 4, its own place, its door in the south one along (from cell 3 of row 4 out to row 5);
/// and the inn, six by four at cells 10 to 15, rows 1 to 4, its inside the map "inn", its door in
/// the south two along (from cell 12 of row 4 out to row 5).
fn yard() -> Map {
    let area: Vec<String> = (0..12)
        .map(|y| {
            (0..20)
                .map(|x| {
                    if (2..6).contains(&x) && (2..5).contains(&y) {
                        'c'
                    } else {
                        'y'
                    }
                })
                .collect()
        })
        .collect();
    let ground: Vec<String> = (0..12).map(|_| "g".repeat(20)).collect();
    Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "yard", "letter": "y" }}, {{ "name": "cottage", "letter": "c" }} ],
             "area": [{}],
             "things": [
               {{ "name": "cottage", "kind": "house", "at": [2, 2], "size": [4, 3],
                  "inside": {{ "door": ["south", 1] }} }},
               {{ "name": "inn", "kind": "hearth", "at": [10, 1], "size": [6, 4],
                  "inside": {{ "door": ["south", 2], "map": "inn" }} }} ] }}"#,
        rows(&ground),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// The inn's room: eight by six, floor inside a wall, its entrance at cell 3 of row 4, out by
/// the south.
fn room() -> Map {
    let ground: Vec<String> = [
        "wwwwwwww", "wffffffw", "wffffffw", "wffffffw", "wffffffw", "wwwwwwww",
    ]
    .iter()
    .map(|row| (*row).to_owned())
    .collect();
    let area: Vec<String> = (0..6).map(|_| "i".repeat(8)).collect();
    Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "floor", "letter": "f", "walk": true, "rank": 0 }},
                          {{ "name": "wall", "letter": "w", "walk": false, "rank": 1,
                             "see_through": false }} ],
             "ground": [{}],
             "areas": [ {{ "name": "inn", "letter": "i" }} ],
             "area": [{}],
             "entrance": {{ "at": [3, 4], "side": "south" }} }}"#,
        rows(&ground),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn world() -> (World, Schedule) {
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    let (yard, room) = (yard(), room());
    let (mut grounds, links) =
        link_maps(&[("village", &yard), ("inn", &room)], &geography(), eyes).unwrap();
    for ground in &mut grounds {
        ground.set_speed(2.0).unwrap();
    }
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Census::with_maps(grounds, links));
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(move_player.after("take_census"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// A player standing at `at`. The first step after it is put down only notes the time, as the
/// minds' systems do; the pace test runs that step first.
fn player(world: &mut World, at: (f32, f32)) -> Entity {
    world.spawn((
        Player,
        Whereabouts(YARD),
        Standing::new(at, (0.0, 1.0)),
        PlayerControl::default(),
    ))
}

/// Plays `seconds` more, a step a tenth of a second.
fn play(world: &mut World, schedule: &mut Schedule, seconds: f64) {
    let from = world.resource::<GameTime>().unwrap().seconds;
    let steps = (seconds * 10.0).round() as u32;
    for step in 1..=steps {
        world.resource_mut::<GameTime>().unwrap().seconds = from + f64::from(step) / 10.0;
        schedule.run(world);
    }
}

fn at(world: &World, who: Entity) -> Standing {
    *world.get::<Standing>(who).unwrap()
}

fn control(world: &mut World, who: Entity) -> &mut PlayerControl {
    world.get_mut::<PlayerControl>(who).unwrap()
}

fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05
}

fn door_open(world: &World, building: &str) -> Option<bool> {
    world
        .resource::<Census>()
        .unwrap()
        .ground_of(OUTSIDE)
        .unwrap()
        .door_open(building)
}

#[test]
fn keys_walk_the_player_at_a_villagers_pace() {
    let (mut world, mut schedule) = world();
    let me = player(&mut world, (1.5, 8.5));
    play(&mut world, &mut schedule, 0.1);
    control(&mut world, me).hold((1.0, 0.0));
    play(&mut world, &mut schedule, 1.0);
    assert!(
        close(at(&world, me).at(), (3.5, 8.5)),
        "{:?}",
        at(&world, me)
    );
    assert_eq!(at(&world, me).facing(), (1.0, 0.0));
    // Let go, and it stands.
    control(&mut world, me).hold((0.0, 0.0));
    play(&mut world, &mut schedule, 1.0);
    assert!(close(at(&world, me).at(), (3.5, 8.5)));
}

#[test]
fn it_slides_along_a_wall_it_walks_into() {
    let (mut world, mut schedule) = world();
    // West of the cottage's west wall, walking north-east into it.
    let me = player(&mut world, (1.5, 3.5));
    control(&mut world, me).hold((1.0, -1.0));
    play(&mut world, &mut schedule, 0.5);
    let standing = at(&world, me);
    assert!(standing.at().0 < 2.0, "through the wall: {standing:?}");
    assert!(standing.at().1 < 3.2, "it didn't slide north: {standing:?}");
}

#[test]
fn a_villager_in_the_way_blocks_the_player() {
    let (mut world, mut schedule) = world();
    world.spawn((Whereabouts(YARD), Standing::new((3.5, 8.5), (0.0, 1.0))));
    let me = player(&mut world, (1.5, 8.5));
    control(&mut world, me).hold((1.0, 0.0));
    play(&mut world, &mut schedule, 2.0);
    assert!(at(&world, me).at().0 < 3.0, "{:?}", at(&world, me));
}

#[test]
fn walking_into_a_closed_door_opens_it_and_e_shuts_it() {
    let (mut world, mut schedule) = world();
    assert_eq!(door_open(&world, "cottage"), Some(false));
    // South of the cottage's door, walking north into it.
    let me = player(&mut world, (3.5, 6.5));
    control(&mut world, me).hold((0.0, -1.0));
    // Two tiles north: through the doorway into the cell inside it.
    play(&mut world, &mut schedule, 1.0);
    assert_eq!(door_open(&world, "cottage"), Some(true));
    let standing = at(&world, me);
    assert!(standing.at().1 < 5.0, "it went in: {standing:?}");
    assert_eq!(world.get::<Whereabouts>(me), Some(&Whereabouts(COTTAGE)));
    // Beside the door, E shuts it, and again opens it.
    control(&mut world, me).hold((0.0, 0.0));
    play(&mut world, &mut schedule, 0.1);
    control(&mut world, me).press_door();
    play(&mut world, &mut schedule, 0.1);
    assert_eq!(door_open(&world, "cottage"), Some(false));
    control(&mut world, me).press_door();
    play(&mut world, &mut schedule, 0.1);
    assert_eq!(door_open(&world, "cottage"), Some(true));
}

#[test]
fn a_click_walks_the_player_there_and_a_key_cancels_it() {
    let (mut world, mut schedule) = world();
    let me = player(&mut world, (1.5, 8.5));
    control(&mut world, me).click((7, 9));
    play(&mut world, &mut schedule, 5.0);
    assert!(
        close(at(&world, me).at(), (7.5, 9.5)),
        "{:?}",
        at(&world, me)
    );
    // Clicked far off, then a key: it walks by the key, the click forgotten.
    control(&mut world, me).click((18, 10));
    play(&mut world, &mut schedule, 0.5);
    control(&mut world, me).hold((0.0, -1.0));
    play(&mut world, &mut schedule, 0.1);
    control(&mut world, me).hold((0.0, 0.0));
    let stopped = at(&world, me).at();
    play(&mut world, &mut schedule, 2.0);
    assert!(close(at(&world, me).at(), stopped), "the click carried on");
}

#[test]
fn walking_into_the_inns_door_goes_inside_and_out_again() {
    let (mut world, mut schedule) = world();
    // In front of the inn's door, walking north into it.
    let me = player(&mut world, (12.5, 6.5));
    control(&mut world, me).hold((0.0, -1.0));
    play(&mut world, &mut schedule, 2.0);
    let inside = at(&world, me);
    assert_eq!(inside.map(), INSIDE, "{inside:?}");
    assert_eq!(world.get::<Whereabouts>(me), Some(&Whereabouts(INN)));
    assert_eq!(door_open(&world, "inn"), Some(true));
    // And south, out by the entrance, back to the cell in front of the door.
    control(&mut world, me).hold((0.0, 1.0));
    play(&mut world, &mut schedule, 2.0);
    let outside = at(&world, me);
    assert_eq!(outside.map(), OUTSIDE, "{outside:?}");
    assert_eq!(world.get::<Whereabouts>(me), Some(&Whereabouts(YARD)));
}

/// Villagers step round the player as round each other: it stands on a cell, counted.
#[test]
fn villagers_walk_round_the_player() {
    use engine_minds::affordances::Affordances;
    use engine_minds::data::{FeelingsSchema, WorldSchema};
    use engine_minds::decisions::{Doing, Intent};
    use engine_minds::walking::{Walking, walk};
    let (mut world, _) = world();
    let schema = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 4 } ] }"#).unwrap();
    let feelings = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ], "moods": [], "traits": [] }"#,
    )
    .unwrap();
    world.insert_resource(
        Affordances::parse(r#"{ "affordances": [] }"#, &schema, &feelings).unwrap(),
    );
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(walk.after("take_census"));
    schedule.build(&mut world).unwrap();
    // The player stands on the walker's straight way north to the inn's door.
    player(&mut world, (12.5, 7.5));
    let walker = world.spawn((
        Whereabouts(YARD),
        Standing::new((12.5, 10.5), (0.0, -1.0)),
        Walking::default(),
    ));
    world.insert(
        walker,
        Intent::new(Doing::Going {
            to: INN,
            next: INN,
            since: 0.0,
            seconds: 1.0,
        }),
    );
    world.resource_mut::<GameTime>().unwrap().seconds = 0.1;
    schedule.run(&mut world);
    let way = world.get::<Walking>(walker).unwrap().way().to_vec();
    assert!(
        way.iter().all(|&(x, y)| (x as u32, y as u32) != (12, 7)),
        "{way:?}"
    );
    // And it is bound for the inn's door, round the player.
    assert_eq!(way.last(), Some(&(12.5, 5.5)), "{way:?}");
}
