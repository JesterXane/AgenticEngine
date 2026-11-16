//! Living Minds, the walkable village, map build 3, second part: a world built on a map
//! (`DECISIONS.md`, 2026-11-15, "map build 3, where a mind stands"). The showcase village's
//! documents, on the map the owner kept, build a world in which every mind and every named
//! thing stands somewhere on the map, in its home's named place; and the world holds the map as
//! the minds read it. A world built without a map is as it was.

use engine_ecs::query::Query;
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;
use engine_map::Map;
use engine_minds::entropy::FixedEntropy;
use engine_minds::places::Whereabouts;
use engine_minds::senses::Census;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings};
use engine_minds::standing::{Eyes, Standing};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn village() -> Loaded {
    let documents = Documents {
        world: include_str!("../../../examples/minds-village/data/world.json"),
        geography: include_str!("../../../examples/minds-village/data/geography.json"),
        feelings: include_str!("../../../examples/minds-village/data/feelings.json"),
        personalities: include_str!("../../../examples/minds-village/data/personalities.json"),
        affordances: include_str!("../../../examples/minds-village/data/affordances.json"),
        events: include_str!("../../../examples/minds-village/data/events.json"),
        gossip: include_str!("../../../examples/minds-village/data/gossip.json"),
        decisions: include_str!("../../../examples/minds-village/data/decisions.json"),
        tiers: include_str!("../../../examples/minds-village/data/tiers.json"),
        episodes: include_str!("../../../examples/minds-village/data/episodes.json"),
        start: include_str!("../../../examples/minds-village/data/start.json"),
    };
    Loaded::parse(&documents).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// The map the owner kept for the village (Nov 15).
const KEPT: &str = include_str!("../../../examples/minds-village/map/village.map.json");

fn kept() -> Map {
    Map::parse(KEPT).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// The owner's eyes (Nov 15).
const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

/// The owner's pace (Nov 15), tiles a game second.
const SPEED: f32 = 2.0;

/// The four insides the owner kept (Nov 16), by the names the village's buildings give them.
fn insides() -> Vec<(&'static str, Map)> {
    [
        (
            "inn",
            include_str!("../../../examples/minds-village/map/insides/inn.map.json"),
        ),
        (
            "farmhouse",
            include_str!("../../../examples/minds-village/map/insides/farmhouse.map.json"),
        ),
        (
            "almshouse",
            include_str!("../../../examples/minds-village/map/insides/almshouse.map.json"),
        ),
        (
            "forge",
            include_str!("../../../examples/minds-village/map/insides/forge.map.json"),
        ),
    ]
    .into_iter()
    .map(|(name, text)| {
        (
            name,
            Map::parse(text).unwrap_or_else(|errors| panic!("{name}: {errors:#?}")),
        )
    })
    .collect()
}

/// Puts `loaded` on the village map `village` and the four insides (since Nov 16 the village's
/// four big buildings have their insides on maps of their own).
fn place(loaded: &mut Loaded, village: &Map) -> Result<(), String> {
    let insides = insides();
    let mut maps: Vec<(&str, &Map)> = vec![("village", village)];
    maps.extend(insides.iter().map(|(name, map)| (*name, map)));
    loaded.on_maps(&maps, EYES, SPEED)
}

fn built_on_map() -> Built {
    let mut loaded = village();
    place(&mut loaded, &kept()).unwrap_or_else(|error| panic!("{error}"));
    loaded
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap()
}

/// Every entity with a whereabouts, where it is and where it stands.
#[derive(Default)]
struct Placed(Vec<(Whereabouts, Option<Standing>)>);

fn note(mut placed: ResMut<Placed>, mut things: Query<(&Whereabouts, Option<&Standing>)>) {
    things.for_each(|(whereabouts, standing)| placed.0.push((*whereabouts, standing.copied())));
}

/// Every entity with a whereabouts: where it is, and where it stands.
fn placed(world: &mut World) -> Vec<(Whereabouts, Option<Standing>)> {
    world.insert_resource(Placed::default());
    let mut schedule = Schedule::new();
    schedule.add(note);
    schedule.build(world).unwrap();
    schedule.run(world);
    world.remove_resource::<Placed>().unwrap().0
}

#[test]
fn a_world_built_on_a_map_holds_the_map_as_the_minds_read_it() {
    let Built { world, .. } = built_on_map();
    // The census carries it, for perceiving.
    let ground = world
        .resource::<Census>()
        .unwrap()
        .ground()
        .expect("the world has the ground");
    assert_eq!((ground.cols(), ground.rows()), (256, 192));
    assert_eq!(ground.eyes(), EYES);
}

#[test]
fn every_mind_stands_on_open_ground_in_its_home() {
    let Built { world, minds } = built_on_map();
    let ground = world.resource::<Census>().unwrap().ground().unwrap();
    assert_eq!(minds.len(), 50);
    let mut cells = Vec::new();
    for mind in &minds {
        let standing = world
            .get::<Standing>(mind.entity)
            .unwrap_or_else(|| panic!("{} has no standing", mind.name));
        let home = world.get::<Whereabouts>(mind.entity).unwrap().0;
        let (x, y) = standing.at();
        assert_eq!(
            ground.place_at((x, y)),
            Some(home),
            "{} at {x}, {y}",
            mind.name
        );
        assert!(
            ground.walkable(x as u32, y as u32),
            "{} at {x}, {y}",
            mind.name
        );
        // In the middle of its cell.
        assert_eq!((x.fract(), y.fract()), (0.5, 0.5), "{}", mind.name);
        cells.push((x as u32, y as u32));
    }
    // No two on one cell.
    cells.sort_unstable();
    cells.dedup();
    assert_eq!(cells.len(), 50);
}

#[test]
fn a_named_thing_stands_where_the_map_has_it_and_the_rest_in_their_home() {
    let Built { mut world, .. } = built_on_map();
    let everything = placed(&mut world);
    let map = kept();
    // Everything with a whereabouts stands somewhere, in its home's named place.
    assert!(everything.len() > 50, "{}", everything.len());
    for (whereabouts, standing) in &everything {
        let standing = standing.expect("everything placed stands somewhere");
        let ground = world
            .resource::<Census>()
            .unwrap()
            .ground_of(standing.map())
            .unwrap();
        assert_eq!(
            ground.place_at(standing.at()),
            Some(whereabouts.0),
            "{standing:?}"
        );
    }
    // The bakery stands in the middle of the stall the map has for it.
    let bakery = &map.things()[map.thing_named("bakery").unwrap()];
    let middle = (
        bakery.at.0 as f32 + bakery.size.0 as f32 / 2.0,
        bakery.at.1 as f32 + bakery.size.1 as f32 / 2.0,
    );
    assert!(
        everything
            .iter()
            .any(|(_, standing)| standing.is_some_and(|standing| standing.at() == middle)),
        "nothing stands at the bakery's middle, {middle:?}"
    );
}

#[test]
fn the_same_documents_and_map_place_everyone_the_same_whatever_the_seed() {
    let spots = |seed: u64| -> Vec<(f32, f32)> {
        let mut loaded = village();
        place(&mut loaded, &kept()).unwrap();
        let Built { world, minds } = loaded
            .build(FixedEntropy::new(seed), &WorldSettings::default())
            .unwrap();
        minds
            .iter()
            .map(|mind| world.get::<Standing>(mind.entity).unwrap().at())
            .collect()
    };
    assert_eq!(spots(1), spots(2));
}

#[test]
fn a_world_built_without_a_map_has_no_ground_and_nobody_stands_anywhere() {
    let Built { mut world, .. } = village()
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    assert!(world.resource::<Census>().unwrap().ground().is_none());
    assert!(
        placed(&mut world)
            .iter()
            .all(|(_, standing)| standing.is_none())
    );
}

#[test]
fn a_map_that_has_no_room_for_someone_s_home_is_refused() {
    // Without the orchard marked, those whose home is the orchard have nowhere to stand.
    let mut map = kept();
    let orchard = map.area_named("orchard").unwrap();
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            if map.area_at(x, y) == Some(orchard) {
                map.set_area(x, y, None);
            }
        }
    }
    let error = place(&mut village(), &map).unwrap_err();
    assert!(error.contains("orchard"), "{error}");
    // Nor can a map mark a place the geography doesn't have.
    let mut strange = kept();
    strange.add_area("moon", 'Q').unwrap();
    strange.set_area(0, 0, Some(strange.area_named("moon").unwrap()));
    let error = place(&mut village(), &strange).unwrap_err();
    assert!(error.contains("moon"), "{error}");
}

/// Minds on a map walk (map build 4): a world built on a map gives every mind a way to walk, its
/// ground the pace, and the schedule the walk; and over a game minute the village's villagers
/// walk its map, never off open ground, each standing in its region when it isn't on its way.
#[test]
fn the_village_walks_its_map() {
    use engine_ecs::schedule::Schedule;
    use engine_minds::decisions::{Doing, Intent};
    use engine_minds::feelings::GameTime;
    use engine_minds::setup::add_systems;
    use engine_minds::walking::Walking;
    let Built { mut world, minds } = built_on_map();
    assert_eq!(
        world
            .resource::<Census>()
            .unwrap()
            .ground()
            .unwrap()
            .speed(),
        SPEED
    );
    for mind in &minds {
        assert!(world.get::<Walking>(mind.entity).is_some(), "{}", mind.name);
    }
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    let starts: Vec<(f32, f32)> = minds
        .iter()
        .map(|mind| world.get::<Standing>(mind.entity).unwrap().at())
        .collect();
    // A game minute, six steps a second.
    for step in 1..=360 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 6.0;
        schedule.run(&mut world);
        let census = world.resource::<Census>().unwrap();
        for mind in &minds {
            let standing = *world.get::<Standing>(mind.entity).unwrap();
            let (x, y) = standing.at();
            // Its own map's ground: the village's, or an inside's.
            let ground = census.ground_of(standing.map()).unwrap();
            assert!(
                ground.walkable(x as u32, y as u32),
                "{} at {x}, {y}",
                mind.name
            );
            let going = matches!(
                world.get::<Intent>(mind.entity).unwrap().doing(),
                Doing::Going { .. }
            );
            // One not on a journey that stands in a named place is counted there. Since map
            // build 4's third part a mind walks up to the one it acts on, across open country
            // too, and there (no place, decided Nov 15) it keeps the last place it was in.
            if !going && let Some(place) = ground.place_at((x, y)) {
                assert_eq!(
                    place,
                    world.get::<Whereabouts>(mind.entity).unwrap().0,
                    "{} at {x}, {y} at step {step}",
                    mind.name
                );
            }
        }
    }
    // Some have gone some way.
    let moved = minds
        .iter()
        .zip(&starts)
        .filter(|(mind, start)| {
            let (x, y) = world.get::<Standing>(mind.entity).unwrap().at();
            (x - start.0).abs() + (y - start.1).abs() > 10.0
        })
        .count();
    assert!(moved >= 5, "{moved} moved");
}

/// Doors are things (map build 5): a world on a map whose world document has a kind called
/// `door` is given a door at each doorway, standing in it; without the kind, none.
#[test]
fn a_world_with_a_door_kind_is_given_its_doors() {
    let world_text = include_str!("../../../examples/minds-village/data/world.json").replace(
        r#"{ "name": "beast", "max": 2 }"#,
        r#"{ "name": "beast", "max": 2 },
    { "name": "door", "max": 40 }"#,
    );
    let documents = Documents {
        world: &world_text,
        geography: include_str!("../../../examples/minds-village/data/geography.json"),
        feelings: include_str!("../../../examples/minds-village/data/feelings.json"),
        personalities: include_str!("../../../examples/minds-village/data/personalities.json"),
        affordances: include_str!("../../../examples/minds-village/data/affordances.json"),
        events: include_str!("../../../examples/minds-village/data/events.json"),
        gossip: include_str!("../../../examples/minds-village/data/gossip.json"),
        decisions: include_str!("../../../examples/minds-village/data/decisions.json"),
        tiers: include_str!("../../../examples/minds-village/data/tiers.json"),
        episodes: include_str!("../../../examples/minds-village/data/episodes.json"),
        start: include_str!("../../../examples/minds-village/data/start.json"),
    };
    let mut loaded = Loaded::parse(&documents).unwrap_or_else(|errors| panic!("{errors:#?}"));
    place(&mut loaded, &kept()).unwrap();
    let door = loaded.world.kind_id("door").unwrap();
    let Built { mut world, .. } = loaded
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    // The seventeen small buildings each have one, of the door kind, standing at its doorway
    // in the named place marked there.
    let ground = world
        .resource::<Census>()
        .unwrap()
        .ground()
        .unwrap()
        .clone();
    let doors = doors_in(&mut world);
    // Seventeen small buildings' and, since Nov 16, the four big buildings' doors.
    assert_eq!(doors.len(), 21);
    for (name, kind, whereabouts, at) in &doors {
        assert_eq!(*kind, engine_minds::senses::Kind(door), "{name}");
        let doorway = ground
            .doorways()
            .find(|(building, _)| building == name)
            .map(|(_, at)| at);
        assert_eq!(doorway, Some(*at), "{name}");
        assert_eq!(ground.place_at(*at), Some(whereabouts.0), "{name}");
    }
    // And none in the village as it is, which has no door kind.
    let Built { mut world, .. } = built_on_map();
    assert!(doors_in(&mut world).is_empty());
}

/// Every door in a world: its building, kind, place and spot.
#[derive(Default)]
struct Doors(Vec<(String, engine_minds::senses::Kind, Whereabouts, (f32, f32))>);

fn note_doors(
    mut doors: ResMut<Doors>,
    mut found: Query<(
        &engine_minds::standing::DoorOf,
        &engine_minds::senses::Kind,
        &Whereabouts,
        &Standing,
    )>,
) {
    found.for_each(|(door, kind, whereabouts, standing)| {
        doors
            .0
            .push((door.0.clone(), *kind, *whereabouts, standing.at()));
    });
}

fn doors_in(
    world: &mut World,
) -> Vec<(String, engine_minds::senses::Kind, Whereabouts, (f32, f32))> {
    world.insert_resource(Doors::default());
    let mut schedule = Schedule::new();
    schedule.add(note_doors);
    schedule.build(world).unwrap();
    schedule.run(world);
    world.remove_resource::<Doors>().unwrap().0
}

/// A world on several maps (map build 5): the kept village map and the four insides, linked by
/// the big buildings' doors, and everyone placed on the map that has their home.
#[test]
fn a_world_may_be_built_on_several_maps_joined_by_doors() {
    let Built { world, minds } = built_on_map();
    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.grounds().len(), 5);
    assert_eq!(census.links().len(), 4);
    // Each into the entrance of its inside's map.
    for (index, link) in census.links().iter().enumerate() {
        assert_eq!(link.outside.0, 0, "{}", link.building);
        assert!(link.inside.0 >= 1, "{} {index}", link.building);
    }
    // Everyone's home is on the village map: nobody lives inside yet.
    for mind in &minds {
        assert_eq!(
            world.get::<Standing>(mind.entity).unwrap().map(),
            0,
            "{}",
            mind.name
        );
    }
    // The village map alone is refused: its buildings' insides are missing.
    assert!(
        village()
            .on_maps(&[("village", &kept())], EYES, SPEED)
            .is_err()
    );
}
