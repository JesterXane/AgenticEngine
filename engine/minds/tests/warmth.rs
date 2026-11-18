//! The walkable village, map build 8: a need that falls only outdoors (`DECISIONS.md`, Nov 16,
//! "map build 8, warmth and privacy": warmth falls anywhere outside a building and holds still
//! inside one; "In the engine, as data"). A drive in the feelings document may say
//! `"outdoors": true`; the `shelter` step marks each mind standing indoors, on a building's floor
//! or on an inside's map, and such a drive doesn't fade for a sheltered mind.

use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_map::Map;
use engine_minds::data::FeelingsSchema;
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::{Drives, GameTime, SettledAt, fade_outdoors, settle_to};
use engine_minds::pace::Pace;
use engine_minds::senses::Census;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
use engine_minds::standing::{Eyes, Standing};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FEELINGS: &str = r#"{
  "drives": [
    { "name": "fed", "half_life_seconds": 300 },
    { "name": "warmth", "half_life_seconds": 300, "outdoors": true }
  ],
  "moods": [ { "name": "afraid", "half_life_seconds": 120 } ],
  "traits": []
}"#;

fn schema() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// A drive may say it falls only outdoors; a mood may not, and the flag is true or false.
#[test]
fn a_drive_may_fall_only_outdoors() {
    let schema = schema();
    assert!(!schema.drives()[0].outdoors);
    assert!(schema.drives()[1].outdoors);
    assert!(!schema.moods()[0].outdoors);
    let mood = FEELINGS.replace(
        r#"{ "name": "afraid", "half_life_seconds": 120 }"#,
        r#"{ "name": "afraid", "half_life_seconds": 120, "outdoors": true }"#,
    );
    let errors = FeelingsSchema::parse(&mood).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "moods[0].outdoors"),
        "{errors:#?}"
    );
    let word = FEELINGS.replace(r#""outdoors": true"#, r#""outdoors": "yes""#);
    let errors = FeelingsSchema::parse(&word).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "drives[1].outdoors"),
        "{errors:#?}"
    );
}

/// The general settling leaves an outdoors drive alone; the shelter step's fade moves it out in
/// the open, as any drive at its rate, and holds it still under a roof.
#[test]
fn an_outdoors_drive_fades_only_in_the_open() {
    let schema = schema();
    let mut drives = Drives::default();
    drives.set(0, 1.0);
    drives.set(1, 1.0);
    let mut settled = SettledAt(0.0);
    settle_to(
        300.0,
        &schema,
        Pace::STEADY,
        &mut settled,
        Some(&mut drives),
        None,
    );
    assert!((drives.get(0) - 0.5).abs() < 0.02, "fed {}", drives.get(0));
    assert_eq!(
        drives.get(1),
        1.0,
        "settling leaves warmth to the shelter step"
    );
    let mut sheltered = drives.clone();
    fade_outdoors(&mut sheltered, &schema, Pace::STEADY, 0.0, 300.0, true);
    assert_eq!(sheltered.get(1), 1.0, "under a roof it holds");
    assert_eq!(sheltered.get(0), drives.get(0), "and nothing else moves");
    fade_outdoors(&mut drives, &schema, Pace::STEADY, 0.0, 300.0, false);
    assert!(
        (drives.get(1) - 0.5).abs() < 0.02,
        "out in the open {}",
        drives.get(1)
    );
}

const VILLAGE_MAP: &str = include_str!("../../../examples/minds-village/map/village.map.json");
const INN: &str = include_str!("../../../examples/minds-village/map/insides/inn.map.json");
const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

fn maps() -> Vec<(&'static str, Map)> {
    [
        ("village", VILLAGE_MAP),
        ("inn", INN),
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
            Map::parse(text).unwrap_or_else(|e| panic!("{name}: {e:#?}")),
        )
    })
    .collect()
}

/// The showcase village's documents, with warmth added to its drives.
fn village_with_warmth() -> Built {
    let feelings = include_str!("../../../examples/minds-village/data/feelings.json").replace(
        // The village's company line, its half-life 8 times Phase 0's since routines build 2.
        r#"{ "name": "company", "half_life_seconds": 1200 }"#,
        r#"{ "name": "company", "half_life_seconds": 1200 },
    { "name": "warmth", "half_life_seconds": 300, "outdoors": true }"#,
    );
    // Every class starts warm.
    let personalities = include_str!("../../../examples/minds-village/data/personalities.json")
        .replace(r#""fed": ["#, r#""warmth": [0.8, 1.0], "fed": ["#);
    let documents = Documents {
        world: include_str!("../../../examples/minds-village/data/world.json"),
        geography: include_str!("../../../examples/minds-village/data/geography.json"),
        feelings: &feelings,
        personalities: &personalities,
        affordances: include_str!("../../../examples/minds-village/data/affordances.json"),
        events: include_str!("../../../examples/minds-village/data/events.json"),
        gossip: include_str!("../../../examples/minds-village/data/gossip.json"),
        decisions: include_str!("../../../examples/minds-village/data/decisions.json"),
        tiers: include_str!("../../../examples/minds-village/data/tiers.json"),
        episodes: include_str!("../../../examples/minds-village/data/episodes.json"),
        start: include_str!("../../../examples/minds-village/data/start.json"),
    };
    let mut loaded = Loaded::parse(&documents).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let maps = maps();
    let named: Vec<(&str, &Map)> = maps.iter().map(|(name, map)| (*name, map)).collect();
    loaded
        .on_maps(&named, EYES, 2.0)
        .unwrap_or_else(|why| panic!("{why}"));
    loaded
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap()
}

/// Indoors is a building's floor on the village's map, and anywhere on an inside's map.
#[test]
fn indoors_is_a_buildings_floor_or_an_insides_map() {
    let Built { world, .. } = village_with_warmth();
    let census = world.resource::<Census>().unwrap();
    let village = Map::parse(VILLAGE_MAP).unwrap();
    let house = village
        .things()
        .iter()
        .find(|thing| thing.kind == "house")
        .unwrap();
    let ground = census.ground_of(0).unwrap();
    assert!(ground.indoors((house.at.0 as f32 + 0.5, house.at.1 as f32 + 0.5)));
    // The cell just outside its door is out of doors.
    let (x, y) = house.door_cell().unwrap();
    let outside = match house.inside.unwrap().side {
        engine_map::Side::North => (x as f32 + 0.5, y as f32 - 0.5),
        engine_map::Side::South => (x as f32 + 0.5, y as f32 + 1.5),
        engine_map::Side::West => (x as f32 - 0.5, y as f32 + 0.5),
        engine_map::Side::East => (x as f32 + 1.5, y as f32 + 0.5),
    };
    assert!(!ground.indoors(outside));
    // Every cell of the inn's map is indoors.
    let inn = census.ground_of(1).unwrap();
    let inn_map = Map::parse(INN).unwrap();
    for y in 0..inn_map.rows() {
        for x in 0..inn_map.cols() {
            assert!(inn.indoors((x as f32 + 0.5, y as f32 + 0.5)), "{x}, {y}");
        }
    }
}

/// Over a game minute the shelter step marks who stands indoors: one stood on a house's floor or
/// in the inn keeps its warmth, and one stood out in the market loses some.
#[test]
fn warmth_falls_outdoors_and_holds_indoors() {
    let Built { mut world, minds } = village_with_warmth();
    let village = Map::parse(VILLAGE_MAP).unwrap();
    let house = village
        .things()
        .iter()
        .find(|thing| thing.kind == "house")
        .unwrap();
    let warmth = 4;
    let (outside, in_house, in_inn) = (minds[0].entity, minds[1].entity, minds[2].entity);
    let market = {
        let census = world.resource::<Census>().unwrap();
        let ground = census.ground_of(0).unwrap();
        let market = engine_minds::geography::Geography::parse(include_str!(
            "../../../examples/minds-village/data/geography.json"
        ))
        .unwrap()
        .region("market")
        .unwrap();
        ground.middle_of(market).unwrap()
    };
    let inn_entrance = {
        let census = world.resource::<Census>().unwrap();
        census
            .links()
            .iter()
            .find(|link| link.building == "inn")
            .unwrap()
            .inside
    };
    for (who, standing) in [
        (outside, Standing::on(0, market, (0.0, 1.0))),
        (
            in_house,
            Standing::on(
                0,
                (house.at.0 as f32 + 0.5, house.at.1 as f32 + 0.5),
                (0.0, 1.0),
            ),
        ),
        (
            in_inn,
            Standing::on(
                inn_entrance.0,
                (inn_entrance.1.0 as f32 + 0.5, inn_entrance.1.1 as f32 + 0.5),
                (0.0, 1.0),
            ),
        ),
    ] {
        *world.get_mut::<Standing>(who).unwrap() = standing;
        world.get_mut::<Drives>(who).unwrap().set(warmth, 1.0);
    }
    // Only the shelter step and the settling: walking would carry them off.
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::feelings::shelter);
    schedule.add(engine_minds::feelings::settle_feelings.after("shelter"));
    schedule.build(&mut world).unwrap();
    for step in 1..=60 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step);
        schedule.run(&mut world);
    }
    let held = |who| world.get::<Drives>(who).unwrap().get(warmth);
    assert_eq!(held(in_house), 1.0);
    assert_eq!(held(in_inn), 1.0);
    // A minute of a five-minute half life, at the mind's own pace (its temperament's multiplier on
    // its drives).
    let pace = world.get::<Pace>(outside).copied().unwrap_or_default();
    let mut alone = Drives::default();
    alone.set(warmth, 1.0);
    fade_outdoors(
        &mut alone,
        world.resource::<FeelingsSchema>().unwrap(),
        pace,
        0.0,
        60.0,
        false,
    );
    let expected = alone.get(warmth);
    // Settled sixty times a step apart against once: the same to rounding.
    assert!(
        (held(outside) - expected).abs() < 1.0e-6,
        "{} {expected}",
        held(outside)
    );
    assert!(expected < 0.9 && expected > 0.8, "{expected}");
    let _ = add_systems;
}

/// The shelter step runs in the minds' schedule, after the player walks and before feelings
/// settle.
#[test]
fn the_shelter_step_is_in_the_schedule() {
    let systems = engine_minds::setup::SYSTEMS;
    let at = |name: &str| systems.iter().position(|listed| *listed == name).unwrap();
    assert_eq!(at("shelter"), at("move_player") + 1);
    assert!(at("shelter") < at("settle_feelings"));
}
