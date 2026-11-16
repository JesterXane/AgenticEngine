//! The walkable village, map build 8: a mood that rises among a crowd (`DECISIONS.md`, Nov 16,
//! "map build 8, warmth and privacy": being crowded raises the want of privacy; "Five or more"
//! others in sight, rising more the more there are past five; "In the engine, as data").
//!
//! A mood in the feelings document may say `"crowded": { "from": 5, "per_second": 0.01 }`: while
//! a mind sees `from` or more others (minds or the player; not things), the mood rises by
//! `per_second` × (how many − `from` + 1) each second.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::catching::Crowding;
use engine_minds::data::FeelingsSchema;
use engine_minds::feelings::{GameTime, Moods};
use engine_minds::senses::{Percept, Percepts};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FEELINGS: &str = r#"{
  "drives": [ { "name": "fed", "half_life_seconds": 300 } ],
  "moods": [
    { "name": "afraid", "half_life_seconds": 120 },
    { "name": "private", "half_life_seconds": 240, "crowded": { "from": 5, "per_second": 0.01 } }
  ],
  "traits": []
}"#;

fn schema() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// A mood may say how a crowd raises it; a drive may not, and the numbers are checked.
#[test]
fn a_mood_may_rise_in_a_crowd() {
    let schema = schema();
    assert_eq!(schema.mood_crowd(0), None);
    let crowd = schema.mood_crowd(1).expect("private rises in a crowd");
    assert_eq!(crowd.from, 5);
    assert_eq!(crowd.per_second, 0.01);
    assert!(schema.moods_crowd());
    for (bad, path) in [
        (
            r#""crowded": { "from": 0, "per_second": 0.01 }"#,
            "moods[1].crowded.from",
        ),
        (
            r#""crowded": { "from": 2.5, "per_second": 0.01 }"#,
            "moods[1].crowded.from",
        ),
        (
            r#""crowded": { "from": 5, "per_second": -1 }"#,
            "moods[1].crowded.per_second",
        ),
        (r#""crowded": { "from": 5 }"#, "moods[1].crowded.per_second"),
        (
            r#""crowded": { "from": 5, "per_second": 0.01, "loud": 1 }"#,
            "moods[1].crowded.loud",
        ),
    ] {
        let text = FEELINGS.replace(r#""crowded": { "from": 5, "per_second": 0.01 }"#, bad);
        let errors = FeelingsSchema::parse(&text).unwrap_err();
        assert!(
            errors.iter().any(|error| error.path == path),
            "{bad}: {errors:#?}"
        );
    }
    let drive = FEELINGS.replace(
        r#"{ "name": "fed", "half_life_seconds": 300 }"#,
        r#"{ "name": "fed", "half_life_seconds": 300, "crowded": { "from": 5, "per_second": 0.01 } }"#,
    );
    let errors = FeelingsSchema::parse(&drive).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "drives[0].crowded"),
        "{errors:#?}"
    );
}

/// A world of one mind seeing `minds` other minds, `players` players and `things` things.
fn seeing(minds: usize, players: usize, things: usize) -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(schema());
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Crowding::default());
    let mut seen = Vec::new();
    for _ in 0..minds {
        let other = world.spawn((Moods::default(),));
        seen.push(Percept {
            entity: other,
            number: None,
            kind: None,
            player: false,
        });
    }
    for _ in 0..players {
        let player = world.spawn(());
        seen.push(Percept {
            entity: player,
            number: None,
            kind: None,
            player: true,
        });
    }
    for _ in 0..things {
        let thing = world.spawn(());
        seen.push(Percept {
            entity: thing,
            number: None,
            kind: None,
            player: false,
        });
    }
    let me = world.spawn((Moods::default(), Percepts::from_percepts(seen)));
    (world, me)
}

/// How much `private` the mind feels after ten seconds among them.
fn after_ten_seconds(minds: usize, players: usize, things: usize) -> f32 {
    let (mut world, me) = seeing(minds, players, things);
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::catching::crowd);
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    world.resource_mut::<GameTime>().unwrap().seconds = 10.0;
    schedule.run(&mut world);
    world.get::<Moods>(me).unwrap().get(1)
}

/// Four others are no crowd; five raise the mood at its rate; seven at three times it.
#[test]
fn the_more_past_five_the_faster_it_rises() {
    assert_eq!(after_ten_seconds(4, 0, 0), 0.0);
    assert!((after_ten_seconds(5, 0, 0) - 0.1).abs() < 1.0e-6);
    assert!((after_ten_seconds(7, 0, 0) - 0.3).abs() < 1.0e-6);
}

/// The player counts as one of the crowd; things seen don't.
#[test]
fn the_player_counts_and_things_do_not() {
    assert!((after_ten_seconds(4, 1, 0) - 0.1).abs() < 1.0e-6);
    assert_eq!(after_ten_seconds(4, 0, 3), 0.0);
}

/// The step runs in the minds' schedule after they perceive.
#[test]
fn the_crowd_step_is_in_the_schedule_after_perceiving() {
    let systems = engine_minds::setup::SYSTEMS;
    let at = |name: &str| systems.iter().position(|listed| *listed == name).unwrap();
    assert_eq!(at("crowd"), at("perceive") + 1);
}
