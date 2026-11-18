//! Living Minds routines build 5: each villager's own sleep timing (`DECISIONS.md`, Nov 15, "Its
//! trait and its age"; Nov 18, "routines build 5: how far villagers' sleep differs, and by what"
//! and "which dimensions move sleep"). Three rates join the catalogue, outside its balance:
//! `sleep_build` and `sleep_drain` (how fast pressure builds and drains, up to about 30% and 40%
//! either way) and `lateness` (a lean toward evening of up to 2.5 game-day hours, or toward
//! morning). A lean shifts the sun a mind's marks follow.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::catalogue::Catalogue;
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
use engine_minds::sleep::{Sleep, SleepSettings};
use engine_minds::temperament::{RATES, Rate, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn sleeps_three_rates_are_the_last() {
    assert_eq!(RATES, 31);
    for (at, rate, name) in [
        (28, Rate::SleepBuild, "sleep_build"),
        (29, Rate::SleepDrain, "sleep_drain"),
        (30, Rate::Lateness, "lateness"),
    ] {
        assert_eq!(Rate::ALL[at], rate);
        assert_eq!(rate.index(), at);
        assert_eq!(rate.name(), name);
        assert_eq!(Rate::named(name), Some(rate));
    }
}

/// A catalogue of one trait, placed on two dimensions, the second of which does this.
fn catalogue(second: &str) -> Catalogue {
    let text = r#"{
        "format": 1, "source": "a test catalogue", "strength": 2, "drawn": ["temperament"],
        "effects": { "VOL": { "fright": 1, "moods_fade": -0.5 }, "SEN": { SECOND } },
        "traits": [ ["sleepless", "temperament", "VOL+2 SEN+1"] ]
    }"#
    .replace("SECOND", second);
    Catalogue::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// Like `gullible` and `restlessness`, they stand outside the balance, so every other
/// multiplier is what it was.
#[test]
fn they_stand_outside_the_balance() {
    let with = catalogue(
        r#""comfort": 0.5, "gullible": 0.5, "sleep_build": 0.5, "sleep_drain": -0.5, "lateness": 0.5"#,
    );
    let without = catalogue(r#""comfort": 0.5, "gullible": 0.5"#);
    let id = with.named("sleepless").unwrap();
    let (with, without) = (
        *with.get(id).unwrap().temper(),
        *without.get(id).unwrap().temper(),
    );
    for rate in Rate::ALL {
        if ![Rate::SleepBuild, Rate::SleepDrain, Rate::Lateness].contains(&rate) {
            assert_eq!(
                with.get(rate).to_bits(),
                without.get(rate).to_bits(),
                "{}",
                rate.name()
            );
        }
    }
    assert_eq!(
        with.get(Rate::SleepBuild).to_bits(),
        with.get(Rate::Gullible).to_bits()
    );
    assert_eq!(
        with.get(Rate::Lateness).to_bits(),
        with.get(Rate::Gullible).to_bits()
    );
    assert!(with.get(Rate::SleepDrain) < 1.0);
    for rate in [Rate::SleepBuild, Rate::SleepDrain, Rate::Lateness] {
        assert_eq!(without.get(rate), 1.0);
    }
}

/// The engine's catalogue as decided: the industrious and orderly lean to morning, the
/// enthusiastic and thrill-seeking to evening; the energetic build pressure more slowly, the
/// anxious sleep lighter, draining it more slowly.
#[test]
fn the_engines_catalogue_leans_and_paces_sleep_as_decided() {
    let catalogue = Catalogue::standard();
    let rate = |name: &str, rate: Rate| {
        let which = catalogue.named(name).unwrap_or_else(|| panic!("no {name}"));
        catalogue.get(which).unwrap().temper().get(rate)
    };
    for name in ["industrious", "orderly", "disciplined", "methodical"] {
        assert!(
            rate(name, Rate::Lateness) < 0.9,
            "{name}: {}",
            rate(name, Rate::Lateness)
        );
    }
    for name in ["adventurous", "outgoing", "enthusiastic"] {
        assert!(
            rate(name, Rate::Lateness) > 1.1,
            "{name}: {}",
            rate(name, Rate::Lateness)
        );
        assert!(
            rate(name, Rate::SleepBuild) < 1.0,
            "{name}: {}",
            rate(name, Rate::SleepBuild)
        );
    }
    for name in ["anxious", "nervous"] {
        assert!(
            rate(name, Rate::SleepDrain) < 1.0,
            "{name}: {}",
            rate(name, Rate::SleepDrain)
        );
    }
    for index in 0..catalogue.len() {
        let temper = *catalogue.get(TraitId(index as u16)).unwrap().temper();
        for rate in [Rate::SleepBuild, Rate::SleepDrain, Rate::Lateness] {
            let value = temper.get(rate);
            assert!((0.5..=2.0).contains(&value), "{index}: {value}");
        }
    }
}

/// A rate's multiplier m, from ½ to 2, becomes a build-up factor of 1.3^(log₂ m), a drain factor
/// of 1.4^(log₂ m) and a lean of 2.5 game-day hours × log₂ m.
#[test]
fn a_tempers_rates_set_its_sleep() {
    let day = 3600.0;
    let neutral = Sleep::new(0.0, None).tempered(1.0, 1.0, 1.0, day);
    assert_eq!(neutral.build_factor(), 1.0);
    assert_eq!(neutral.drain_factor(), 1.0);
    assert_eq!(neutral.lean_seconds(), 0.0);
    let most = Sleep::new(0.0, None).tempered(2.0, 2.0, 2.0, day);
    assert!((most.build_factor() - 1.3).abs() < 1.0e-6);
    assert!((most.drain_factor() - 1.4).abs() < 1.0e-6);
    assert!((most.lean_seconds() - 375.0).abs() < 1.0e-6);
    let least = Sleep::new(0.0, None).tempered(0.5, 0.5, 0.5, day);
    assert!((least.build_factor() - 1.0 / 1.3).abs() < 1.0e-6);
    assert!((least.lean_seconds() + 375.0).abs() < 1.0e-6);
    // Age's lean adds to the trait's.
    assert!((least.leaning_by(-150.0).lean_seconds() + 525.0).abs() < 1.0e-6);
    // A faster build-up reaches the mark sooner.
    let settings = SleepSettings {
        build_seconds: 2730.0,
        drain_seconds: 630.0,
        sleep_at: 0.6,
        wake_at: 0.17,
        light_moves: 0.1,
        too_tired: 0.8,
    };
    assert!(most.pressure_after(1000.0, &settings) > neutral.pressure_after(1000.0, &settings));
}

const START: &str = r#"{
    "entities": {
        "villager": ["alice", "agnes"],
        "house": ["cottage"]
    },
    "homes": { "alice": "farm", "agnes": "farm", "cottage": "farm" },
    "knows": { "villager": ["farm"] },
    "people": { "alice": { "house": "cottage" }, "agnes": { "house": "cottage" } }
}"#;

fn hamlet() -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [
            { "name": "villager", "max": 4 }, { "name": "house", "max": 2 }
        ],
        "day": { "seconds": 3600, "year_days": 365,
                 "light": { "midsummer": 0.6667, "midwinter": 0.3333 } } }"#,
        geography: r#"{ "regions": [ { "name": "farm" } ], "links": [],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "company", "half_life_seconds": 1200 } ],
            "moods": [ { "name": "afraid", "half_life_seconds": 120 } ],
            "traits": ["bold"],
            "sleep": { "build_seconds": 2730, "drain_seconds": 630, "sleep_at": 0.6,
                       "wake_at": 0.17, "light_moves": 0.1, "too_tired": 0.8 }
        }"#,
        personalities: r#"{ "classes": [ { "name": "villager", "traits": { "bold": [0.5, 0.5] },
            "drives": { "company": [0.9, 0.9] } } ] }"#,
        affordances: r#"{ "affordances": [
            { "action": "sleep", "offered_by": "house", "sleep": { "pull": 3 } }
        ] }"#,
        events: r#"{ "events": [] }"#,
        gossip: r#"{ "chats_per_hour": 0, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: START,
    }
}

/// When a mind first falls asleep, given its lean: the hamlet stepped four times a game second
// from dawn, her trait's rates set aside and the lean set by hand.
fn first_asleep(lean: f64) -> f64 {
    let Built { mut world, minds } = Loaded::parse(&hamlet())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let alice: Entity = minds
        .iter()
        .find(|mind| mind.name == "alice")
        .unwrap()
        .entity;
    // Her trait's rates set aside: a plain sleep, leaning only as given.
    *world.get_mut::<Sleep>(alice).unwrap() = Sleep::new(0.0, None).leaning_by(lean);
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    run_until_asleep(&mut world, &mut schedule, alice)
}

fn run_until_asleep(world: &mut World, schedule: &mut Schedule, mind: Entity) -> f64 {
    for step in 1..=4 * 3600u32 {
        let now = f64::from(step) / 4.0;
        world.resource_mut::<GameTime>().unwrap().seconds = now;
        schedule.run(world);
        if world.get::<Sleep>(mind).unwrap().asleep() {
            return now;
        }
    }
    panic!("never slept");
}

/// An evening lean puts a mind to bed later, a morning lean earlier.
#[test]
fn a_lean_moves_bedtime() {
    let (morning, middle, evening) = (first_asleep(-375.0), first_asleep(0.0), first_asleep(375.0));
    assert!(
        morning < middle && middle < evening,
        "{morning}, {middle}, {evening}"
    );
}
