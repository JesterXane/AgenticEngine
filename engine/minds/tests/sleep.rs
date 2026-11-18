//! Living Minds routines build 4: sleep pressure and the act of sleeping, at home (`DECISIONS.md`,
//! Nov 15, "Pressure and light", "The research's, scaled", "Build homes first after all"; Nov 18,
//! "routines build 4: how sleep competes, sleep away from home, and where the homeless sleep" and
//! its second round).
//!
//! Each mind has a sleep pressure that builds toward full while it is awake and drains while it
//! sleeps. Past a mark that the dark lowers, sleep joins its choice as a strong pull; it sleeps at
//! home, walking there first, and the homeless sleep at the place they are usually found in. At
//! 0.8 it falls asleep where it stands. It wakes when the pressure falls to a lower mark. Asleep,
//! it takes part in nothing but time.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::data::FeelingsSchema;
use engine_minds::day::Day;
use engine_minds::decisions::{Doing, Intent};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::gossip::GossipTally;
use engine_minds::homes::Home;
use engine_minds::places::Whereabouts;
use engine_minds::senses::Percepts;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
use engine_minds::sleep::{Sleep, SleepSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const FEELINGS: &str = r#"{
    "drives": [
        { "name": "fed", "half_life_seconds": 1440 },
        { "name": "rested", "half_life_seconds": 1920 },
        { "name": "busy", "half_life_seconds": 1600 },
        { "name": "company", "half_life_seconds": 1200 }
    ],
    "moods": [ { "name": "afraid", "half_life_seconds": 120 } ],
    "traits": ["bold", "sociable"],
    "sleep": { "build_seconds": 2730, "drain_seconds": 630, "sleep_at": 0.6, "wake_at": 0.17,
               "light_moves": 0.1, "too_tired": 0.8 }
}"#;

/// Alice and Agnes live in the cottage at the farm, where they start. Barnaby lives in the hut
/// at the market and starts at the farm, so he has to walk home. Anne has no home and is
/// usually found at the mill.
const START: &str = r#"{
    "entities": {
        "villager": ["alice", "agnes", "barnaby", "anne"],
        "stall": ["bakery"],
        "hearth": ["farmhouse"],
        "field": ["barley_field"],
        "house": ["cottage", "hut"]
    },
    "homes": {
        "alice": "farm", "agnes": "farm", "barnaby": "farm", "anne": "mill",
        "bakery": "market", "farmhouse": "farm", "barley_field": "farm",
        "cottage": "farm", "hut": "market"
    },
    "knows": { "villager": ["market", "mill", "farm", "bakery", "farmhouse", "barley_field"] },
    "people": {
        "alice": { "house": "cottage" },
        "agnes": { "house": "cottage" },
        "barnaby": { "house": "hut" },
        "anne": { "house": null }
    }
}"#;

const AFFORDANCES: &str = r#"{ "affordances": [
    { "action": "eat", "offered_by": "stall", "seconds": 60, "drives": { "fed": 0.7 } },
    { "action": "rest", "offered_by": "hearth", "seconds": 120, "drives": { "rested": 0.7 } },
    { "action": "work", "offered_by": "field", "seconds": 450, "drives": { "busy": 0.7 } },
    { "action": "talk", "offered_by": "villager", "seconds": 30, "drives": { "company": 0.4 } },
    { "action": "sleep", "offered_by": "house", "sleep": { "pull": 3 } }
] }"#;

fn hamlet(
    feelings: &'static str,
    start: &'static str,
    affordances: &'static str,
) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [
            { "name": "villager", "max": 6 },
            { "name": "stall", "max": 2 },
            { "name": "hearth", "max": 2 },
            { "name": "field", "max": 2 },
            { "name": "house", "max": 4 }
        ],
        "day": { "seconds": 3600, "year_days": 365,
                 "light": { "midsummer": 0.6667, "midwinter": 0.3333 } } }"#,
        geography: r#"{
            "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "farm" } ],
            "links": [
                { "between": ["farm", "mill"], "cost": 1 },
                { "between": ["mill", "market"], "cost": 1 }
            ],
            "place_feelings": { "half_life_seconds": 900 }
        }"#,
        feelings,
        personalities: r#"{ "classes": [ {
            "name": "villager",
            "traits": { "bold": [0.1, 0.9], "sociable": [0.2, 0.9] },
            "drives": { "fed": [0.6, 0.9], "rested": [0.6, 0.9], "busy": [0.6, 0.9],
                        "company": [0.6, 0.9] }
        } ] }"#,
        affordances,
        events: r#"{ "events": [] }"#,
        gossip: r#"{ "chats_per_hour": 120, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start,
    }
}

fn built(seed: u64, start: &'static str) -> Built {
    Loaded::parse(&hamlet(FEELINGS, start, AFFORDANCES))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(seed), &WorldSettings::default())
        .unwrap()
}

fn mind(built: &Built, name: &str) -> Entity {
    built
        .minds
        .iter()
        .find(|mind| mind.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .entity
}

fn settings() -> SleepSettings {
    FeelingsSchema::parse(FEELINGS).unwrap().sleep().unwrap()
}

/// Steps of a quarter of a game second.
const STEP_HZ: f64 = 4.0;

fn schedule(world: &mut World) -> Schedule {
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(world).unwrap();
    schedule
}

fn step(world: &mut World, schedule: &mut Schedule, step: u64) {
    world.resource_mut::<GameTime>().unwrap().seconds = step as f64 / STEP_HZ;
    schedule.run(world);
}

fn sleep_of(world: &World, entity: Entity) -> Sleep {
    *world.get::<Sleep>(entity).unwrap()
}

fn target_of(world: &World, entity: Entity) -> Option<Entity> {
    match world.get::<Intent>(entity).unwrap().doing() {
        Doing::Acting { target, .. } => Some(target),
        _ => None,
    }
}

/// The feelings document's `sleep` section: pressure builds toward full with a time constant of
/// 2,730 game seconds and drains with one of 630 (the research's, scaled to a game-day of 3,600
/// game seconds).
#[test]
fn pressure_builds_awake_and_drains_asleep() {
    let sleep = settings();
    let e = std::f64::consts::E as f32;
    let built = sleep.after(0.0, 2730.0, false);
    assert!((built - (1.0 - 1.0 / e)).abs() < 1.0e-5, "{built}");
    let drained = sleep.after(0.6, 630.0, true);
    assert!((drained - 0.6 / e).abs() < 1.0e-5, "{drained}");
    // Halfway from 0.4 to full in 2,730 × ln 2 seconds.
    let half = sleep.after(0.4, 2730.0 * std::f64::consts::LN_2, false);
    assert!((half - 0.7).abs() < 1.0e-5, "{half}");
    assert_eq!(sleep.after(0.3, 0.0, false), 0.3);
}

/// The light moves both marks by 0.1: by the sun, from noon (1) to midnight (-1), so sleep comes
/// easier in the dark and lasts longer in it.
#[test]
fn the_light_moves_both_marks() {
    let sleep = settings();
    let near = |a: f32, b: f32| (a - b).abs() < 1.0e-6;
    assert!(near(sleep.sleep_mark(1.0), 0.7));
    assert!(near(sleep.sleep_mark(0.0), 0.6));
    assert!(near(sleep.sleep_mark(-1.0), 0.5));
    assert!(near(sleep.wake_mark(1.0), 0.27));
    assert!(near(sleep.wake_mark(-1.0), 0.07));
    assert!(near(sleep.too_tired, 0.8));
}

/// Every problem in the `sleep` section, and in a sleep act, is named at its path.
#[test]
fn sleeps_problems_are_named_at_their_paths() {
    let bad = |text: &str| -> Vec<String> {
        match FeelingsSchema::parse(text) {
            Ok(_) => panic!("{text} should not read"),
            Err(errors) => errors.iter().map(|error| error.path.clone()).collect(),
        }
    };
    for (from, to, path) in [
        (
            r#""build_seconds": 2730"#,
            r#""build_seconds": 0"#,
            "sleep.build_seconds",
        ),
        (
            r#""drain_seconds": 630"#,
            r#""drain_seconds": -1"#,
            "sleep.drain_seconds",
        ),
        (r#""wake_at": 0.17"#, r#""wake_at": 0.7"#, "sleep.wake_at"),
        (
            r#""too_tired": 0.8"#,
            r#""too_tired": 0.5"#,
            "sleep.too_tired",
        ),
        (
            r#""light_moves": 0.1"#,
            r#""light_moves": "a lot""#,
            "sleep.light_moves",
        ),
        (
            r#""too_tired": 0.8"#,
            r#""too_tired": 0.8, "dreams": 1"#,
            "sleep.dreams",
        ),
    ] {
        let text = FEELINGS.replace(from, to);
        assert!(
            bad(&text).contains(&path.to_owned()),
            "{path}: {:?}",
            bad(&text)
        );
    }
    // A sleep act lasts until the sleeper wakes, so it says no seconds, and its pull is a number.
    let act = |affordances: &'static str| -> Vec<String> {
        match Loaded::parse(&hamlet(FEELINGS, START, affordances)) {
            Ok(_) => panic!("{affordances} should not read"),
            Err(errors) => errors.iter().map(|error| error.path.clone()).collect(),
        }
    };
    let with = |sleep: &str| -> &'static str {
        Box::leak(
            AFFORDANCES
                .replace(r#""sleep": { "pull": 3 }"#, sleep)
                .into_boxed_str(),
        )
    };
    assert!(
        act(with(r#""seconds": 600, "sleep": { "pull": 3 }"#))
            .contains(&"affordances[4].seconds".to_owned())
    );
    assert!(
        act(with(r#""sleep": { "pull": "hard" }"#))
            .contains(&"affordances[4].sleep.pull".to_owned())
    );
    // Sleep without a `sleep` section in the feelings document is a problem too.
    let no_section = Box::leak(
        FEELINGS
            .replace(
                r#",
    "sleep": { "build_seconds": 2730, "drain_seconds": 630, "sleep_at": 0.6, "wake_at": 0.17,
               "light_moves": 0.1, "too_tired": 0.8 }"#,
                "",
            )
            .into_boxed_str(),
    );
    let errors = match Loaded::parse(&hamlet(no_section, START, AFFORDANCES)) {
        Ok(_) => panic!("a sleep act needs the sleep section"),
        Err(errors) => errors
            .iter()
            .map(|error| error.path.clone())
            .collect::<Vec<_>>(),
    };
    assert!(
        errors.contains(&"affordances[4].sleep".to_owned()),
        "{errors:?}"
    );
}

/// Everyone starts rested (pressure 0, "All rested, 0"), unless its start state sets it.
#[test]
fn everyone_starts_rested_unless_its_start_state_says() {
    let rested = built(1, START);
    for name in ["alice", "agnes", "barnaby", "anne"] {
        let sleep = sleep_of(&rested.world, mind(&rested, name));
        assert_eq!(sleep.pressure(), 0.0, "{name}");
        assert!(!sleep.asleep(), "{name}");
    }
    let start = START.replace(
        r#""agnes": { "house": "cottage" }"#,
        r#""agnes": { "house": "cottage", "sleep": 0.45 }"#,
    );
    let set = built(1, Box::leak(start.into_boxed_str()));
    assert!((sleep_of(&set.world, mind(&set, "agnes")).pressure() - 0.45).abs() < 1.0e-6);
    let bad = START.replace(
        r#""agnes": { "house": "cottage" }"#,
        r#""agnes": { "house": "cottage", "sleep": 1.5 }"#,
    );
    let errors = match Loaded::parse(&hamlet(
        FEELINGS,
        Box::leak(bad.into_boxed_str()),
        AFFORDANCES,
    )) {
        Ok(_) => panic!("1.5 is no pressure"),
        Err(errors) => errors
            .iter()
            .map(|error| error.path.clone())
            .collect::<Vec<_>>(),
    };
    assert!(
        errors.contains(&"people.agnes.sleep".to_owned()),
        "{errors:?}"
    );
}

/// What one mind did over a night: when it fell asleep and with what, where, at what pressure
/// and mark; and when it woke, at what pressure and mark.
#[derive(Debug, Default)]
struct Night {
    slept: Option<(f64, Option<Entity>, u8, f32, f32)>,
    woke: Option<(f64, f32, f32)>,
}

/// The first night (game time 0 is dawn at the spring equinox, so night falls at 1,800 s): every
/// villager sleeps once its pressure passes the mark, at home, and wakes when its pressure has
/// drained to the waking mark.
#[test]
fn each_villager_sleeps_at_home_and_wakes_rested() {
    let Built { mut world, minds } = built(1, START);
    let day = *world.resource::<Day>().unwrap();
    let sleep = settings();
    let mut schedule = schedule(&mut world);
    let mut nights: Vec<Night> = minds.iter().map(|_| Night::default()).collect();
    for n in 1..=(5400.0 * STEP_HZ) as u64 {
        step(&mut world, &mut schedule, n);
        let now = n as f64 / STEP_HZ;
        for (mind, night) in minds.iter().zip(&mut nights) {
            let state = sleep_of(&world, mind.entity);
            // Its marks follow the sun as its lean has it (routines build 5).
            let sun = day.at(now - state.lean_seconds()).sun;
            if state.asleep() && night.slept.is_none() {
                let region = world.get::<Whereabouts>(mind.entity).unwrap().0;
                night.slept = Some((
                    now,
                    target_of(&world, mind.entity),
                    region.0,
                    state.pressure(),
                    sleep.sleep_mark(sun),
                ));
            }
            if !state.asleep() && night.slept.is_some() && night.woke.is_none() {
                night.woke = Some((now, state.pressure(), sleep.wake_mark(sun)));
            }
        }
    }
    let built_minds = |name: &str| minds.iter().position(|mind| mind.name == name).unwrap();
    let home = |name: &str| {
        world
            .get::<Home>(minds[built_minds(name)].entity)
            .unwrap()
            .0
    };
    let (market, mill, farm) = (0, 1, 2);
    for (name, region, bed) in [
        ("alice", farm, home("alice")),
        ("agnes", farm, home("agnes")),
        ("barnaby", market, home("barnaby")),
        ("anne", mill, Some(minds[built_minds("anne")].entity)),
    ] {
        let night = &nights[built_minds(name)];
        let (at, target, slept_in, pressure, mark) = night
            .slept
            .unwrap_or_else(|| panic!("{name} never slept: {night:?}"));
        // At night, past the mark, and not so far past it that it dropped where it stood.
        assert!(at > 1800.0, "{name} slept by day: {night:?}");
        assert!(
            pressure >= mark && pressure < sleep.too_tired,
            "{name}: {night:?}"
        );
        // At home; the homeless at its usual place, with nothing but itself.
        assert_eq!(target, bed, "{name}: {night:?}");
        assert_eq!(slept_in, region, "{name}: {night:?}");
        let (woke_at, woke_pressure, wake_mark) = night
            .woke
            .unwrap_or_else(|| panic!("{name} never woke: {night:?}"));
        assert!(woke_pressure <= wake_mark + 1.0e-3, "{name}: {night:?}");
        // Asleep for as long as draining from where it began to the waking mark takes, give or
        // take the step and the mark's moving with the light.
        assert!(woke_at - at > 600.0, "{name}: {night:?}");
    }
}

/// While a villager sleeps it neither sees nor is seen, and nobody chats with it; its pressure
/// drains.
#[test]
fn a_sleeper_takes_part_in_nothing_but_time() {
    let Built { mut world, minds } = built(2, START);
    let mut schedule = schedule(&mut world);
    let mut watched = 0;
    for n in 1..=(5400.0 * STEP_HZ) as u64 {
        step(&mut world, &mut schedule, n);
        let sleepers: Vec<Entity> = minds
            .iter()
            .map(|mind| mind.entity)
            .filter(|&entity| sleep_of(&world, entity).asleep())
            .collect();
        for &sleeper in &sleepers {
            assert!(
                world.get::<Percepts>(sleeper).unwrap().is_empty(),
                "a sleeper sees"
            );
            for mind in &minds {
                let seen = world.get::<Percepts>(mind.entity).unwrap();
                assert!(
                    !seen.iter().any(|percept| percept.entity == sleeper),
                    "a sleeper is seen"
                );
            }
            watched += 1;
        }
        for &(starter, partner) in world.resource::<GossipTally>().unwrap().met() {
            assert!(
                !sleepers.contains(&starter) && !sleepers.contains(&partner),
                "a sleeper chats"
            );
        }
    }
    assert!(watched > 1000, "nobody slept long: {watched}");
}

/// A villager past 0.8 falls asleep where it stands, whatever it was about: Barnaby, who lives at
/// the market, starts the day at the farm already worn out.
#[test]
fn too_tired_to_get_home_it_sleeps_where_it_stands() {
    let start = START.replace(
        r#""barnaby": { "house": "hut" }"#,
        r#""barnaby": { "house": "hut", "sleep": 0.81 }"#,
    );
    let built = built(1, Box::leak(start.into_boxed_str()));
    let barnaby = mind(&built, "barnaby");
    let Built { mut world, .. } = built;
    let mut schedule = schedule(&mut world);
    for n in 1..=4 {
        step(&mut world, &mut schedule, n);
    }
    assert!(sleep_of(&world, barnaby).asleep());
    assert_eq!(target_of(&world, barnaby), Some(barnaby), "where he stands");
    assert_eq!(
        world.get::<Whereabouts>(barnaby).unwrap().0.0,
        2,
        "at the farm"
    );
}

/// The mind panel's line for what a mind is doing says it is sleeping, and where: in its house,
/// out in its usual place, or where it stood; and, on the way, that it is going to bed.
#[test]
fn the_inspector_says_a_mind_is_sleeping() {
    use engine_minds::inspect::inspect;
    let Built { mut world, minds } = built(1, START);
    let mut night = schedule(&mut world);
    let entity = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let doing = |world: &World, name: &str| inspect(world, entity(name)).unwrap().doing.unwrap();
    let (mut alice, mut anne, mut barnaby_going) = (None, None, None);
    for n in 1..=(3000.0 * STEP_HZ) as u64 {
        step(&mut world, &mut night, n);
        if alice.is_none() && sleep_of(&world, entity("alice")).asleep() {
            alice = Some(doing(&world, "alice"));
        }
        if anne.is_none() && sleep_of(&world, entity("anne")).asleep() {
            anne = Some(doing(&world, "anne"));
        }
        let barnaby = entity("barnaby");
        if barnaby_going.is_none()
            && !sleep_of(&world, barnaby).asleep()
            && target_of(&world, barnaby)
                .is_some_and(|target| world.get::<Home>(barnaby).unwrap().0 == Some(target))
        {
            barnaby_going = Some(doing(&world, "barnaby"));
        }
    }
    let alice = alice.expect("alice slept");
    assert!(alice.starts_with("sleeping in cottage, since "), "{alice}");
    let anne = anne.expect("anne slept");
    assert!(anne.starts_with("sleeping out at mill, since "), "{anne}");
    // Barnaby walks home to the market first, off a map in a single step on arriving, so the
    // line on the way is that he is going to bed.
    if let Some(going) = barnaby_going {
        assert!(going.starts_with("going to bed in hut"), "{going}");
    }
    // Too tired, where it stood.
    let start = START.replace(
        r#""barnaby": { "house": "hut" }"#,
        r#""barnaby": { "house": "hut", "sleep": 0.81 }"#,
    );
    let Built { mut world, minds } = built(1, Box::leak(start.into_boxed_str()));
    let mut tired = schedule(&mut world);
    step(&mut world, &mut tired, 1);
    let barnaby = minds
        .iter()
        .find(|mind| mind.name == "barnaby")
        .unwrap()
        .entity;
    let line = inspect(&world, barnaby).unwrap().doing.unwrap();
    assert!(line.starts_with("asleep where it stood, since "), "{line}");
}
