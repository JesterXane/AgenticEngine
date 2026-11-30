//! A stock that regrows (`DECISIONS.md`, Nov 30, the wolf as a mind: "A stock that regrows"): a
//! world kind may hold a stock, `"stock": { "most": 2, "regrows_seconds": 100 }`, which each of
//! its things starts full of; an act that `"takes": 1` is possible only while the target holds
//! that much, takes it when done, and the stock regrows a unit every `regrows_seconds`.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::affordances::AffordanceId;
use engine_minds::decisions::{Doing, Intent, Knowledge, Outcome, act};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::senses::Census;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings};
use engine_minds::stocks::Stock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WORLD: &str = r#"{ "kinds": [ { "name": "villager", "max": 2 },
    { "name": "game", "max": 2, "stock": { "most": 2, "regrows_seconds": 100 } } ] }"#;

fn documents(world: &'static str) -> Documents<'static> {
    Documents {
        world,
        geography: r#"{ "regions": [ { "name": "wood" } ], "links": [],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{ "drives": [ { "name": "fed", "half_life_seconds": 1440 } ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 } ], "traits": ["bold"] }"#,
        personalities: r#"{ "classes": [ { "name": "villager", "traits": { "bold": [0.5, 0.5] },
            "drives": { "fed": [0.2, 0.2] } } ] }"#,
        affordances: r#"{ "affordances": [
            { "action": "hunt_game", "offered_by": "game", "seconds": 10, "takes": 1,
              "drives": { "fed": 0.5 } } ] }"#,
        events: r#"{ "events": [] }"#,
        gossip: r#"{ "chats_per_hour": 0, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{ "entities": { "villager": ["alice"], "game": ["deer"] },
            "homes": { "alice": "wood", "deer": "wood" }, "knows": { "villager": ["wood", "deer"] } }"#,
    }
}

#[test]
fn a_kind_holds_a_stock_and_an_act_takes_from_it() {
    let loaded = Loaded::parse(&documents(WORLD)).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(loaded.world.kind("game").unwrap().stock, Some((2, 100)));
    assert_eq!(loaded.world.kind("villager").unwrap().stock, None);
    let hunt = &loaded.affordances.all()[0];
    assert_eq!(hunt.takes, 1);
    let with = |left: f32| Knowledge {
        target_stock: Some(left),
        ..Knowledge::default()
    };
    assert!(hunt.possible(&with(1.0)));
    assert!(!hunt.possible(&with(0.5)));
    assert!(
        !hunt.possible(&Knowledge::default()),
        "nothing known of its stock"
    );
    for (written, wanted) in [
        (
            WORLD.replace(r#""most": 2"#, r#""most": 0"#),
            "world kinds[1].stock.most: has to be a whole number, 1 or more",
        ),
        (
            WORLD.replace(r#", "regrows_seconds": 100"#, ""),
            "world kinds[1].stock.regrows_seconds: is missing",
        ),
    ] {
        let errors: Vec<String> = Loaded::parse(&documents(Box::leak(written.into_boxed_str())))
            .err()
            .unwrap_or_default()
            .iter()
            .map(|error| format!("{} {}: {}", error.document, error.path, error.message))
            .collect();
        assert!(
            errors.iter().any(|error| error.contains(wanted)),
            "{wanted} in {errors:#?}"
        );
    }
}

#[test]
fn a_stock_regrows_a_unit_at_a_time_up_to_its_most() {
    let mut stock = Stock::full(2, 100.0, 0.0);
    assert_eq!(stock.left(0.0), 2.0);
    assert!(stock.take(1, 10.0));
    assert!(stock.take(1, 20.0));
    assert!(!stock.take(1, 30.0), "none left");
    assert!(
        (stock.left(70.0) - 0.6).abs() < 1.0e-6,
        "regrowing since the last take"
    );
    assert!((stock.left(120.0) - 1.1).abs() < 1.0e-6);
    assert_eq!(stock.left(10_000.0), 2.0);
}

fn hunting(world: &mut World, schedule: &mut Schedule, alice: Entity, deer: Entity, now: f64) {
    let mut intent = Intent::new(Doing::Acting {
        affordance: AffordanceId(0),
        target: deer,
        since: now - 10.0,
    });
    intent.report(Outcome::Done);
    *world.get_mut::<Intent>(alice).unwrap() = intent;
    world.resource_mut::<GameTime>().unwrap().seconds = now;
    schedule.run(world);
}

/// Done, the act takes from the deer's stock; the census knows what is left, and it regrows.
#[test]
fn hunting_takes_from_the_stock_and_it_regrows() {
    let Built { mut world, minds } = Loaded::parse(&documents(WORLD))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let alice = minds
        .iter()
        .find(|mind| mind.name == "alice")
        .unwrap()
        .entity;
    let census = world
        .resource::<engine_minds::known::EntityNumbers>()
        .unwrap()
        .clone();
    let deer_number = census.named("deer").unwrap();
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::senses::take_census);
    schedule.add(act.after("take_census"));
    schedule.add(engine_minds::stocks::take_stocks.after("act"));
    schedule.build(&mut world).unwrap();
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    let deer = world
        .resource::<Census>()
        .unwrap()
        .entity_of(deer_number)
        .unwrap();
    assert_eq!(world.get::<Stock>(deer).unwrap().left(1.0), 2.0);
    hunting(&mut world, &mut schedule, alice, deer, 10.0);
    hunting(&mut world, &mut schedule, alice, deer, 20.0);
    assert!((world.get::<Stock>(deer).unwrap().left(20.0) - 0.1).abs() < 1.0e-6);
    world.resource_mut::<GameTime>().unwrap().seconds = 25.0;
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    assert!((census.stock(deer, 25.0).unwrap() - 0.15).abs() < 1.0e-5);
    assert!((census.stock(deer, 120.0).unwrap() - 1.1).abs() < 1.0e-5);
}
