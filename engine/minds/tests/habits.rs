//! Living Minds routines build 6: habits kept (`DECISIONS.md`, Nov 18, "routines build 6, habits
//! kept"): a habit is an act done with one thing in one part of the day; each time its part
//! comes round, doing it strengthens it by 0.15 of what is left and not doing it weakens it by
//! 0.10 of itself; a villager keeps sixteen, forgetting the weakest. Nothing chooses by habit yet.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_minds::affordances::AffordanceId;
use engine_minds::data::FeelingsSchema;
use engine_minds::day::Day;
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::habits::{DayPart, HabitSettings, Habits, day_part};
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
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
               "light_moves": 0.1, "too_tired": 0.8 },
    "habits": { "gain": 0.15, "fade": 0.1, "kept": 16 }
}"#;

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

fn settings() -> HabitSettings {
    FeelingsSchema::parse(FEELINGS).unwrap().habits().unwrap()
}

/// The feelings document's `habits` section; every problem in it named at its path.
#[test]
fn the_habits_section_reads_and_its_problems_are_named() {
    let read = settings();
    assert_eq!((read.gain, read.fade, read.kept), (0.15, 0.1, 16));
    for (from, to, path) in [
        (r#""gain": 0.15"#, r#""gain": 1.5"#, "habits.gain"),
        (r#""fade": 0.1"#, r#""fade": -0.1"#, "habits.fade"),
        (r#""kept": 16"#, r#""kept": 0"#, "habits.kept"),
        (r#""kept": 16"#, r#""kept": 16, "speed": 1"#, "habits.speed"),
    ] {
        let errors = FeelingsSchema::parse(&FEELINGS.replace(from, to)).unwrap_err();
        assert!(
            errors.iter().any(|error| error.path == path),
            "{path}: {errors:#?}"
        );
    }
}

/// Four parts of the day, read from where the sun stands: at the equinox (game time 0 is dawn,
/// noon at a quarter of the day, dusk at half, midnight at three quarters).
#[test]
fn the_day_has_four_parts_by_the_sun() {
    let day = Day {
        seconds: 3600.0,
        year_days: 365.0,
        midsummer: 0.6667,
        midwinter: 0.3333,
    };
    let part = |seconds: f64| day_part(&day.at(seconds));
    assert_eq!(part(300.0), DayPart::Morning);
    assert_eq!(part(1200.0), DayPart::Afternoon);
    assert_eq!(part(2100.0), DayPart::Evening);
    assert_eq!(part(3300.0), DayPart::Night);
    // At midsummer the light lasts two thirds of the day, so 1,800 s in is still afternoon.
    // Game-day 91, about midsummer, from its dawn-time start.
    let midsummer = 91.0 * 3600.0;
    assert_eq!(part(midsummer + 1800.0), DayPart::Afternoon);
}

/// Doing it strengthens a habit by the gain's share of what is left; not doing it weakens it by
/// the fade's share of itself. 18 occasions of doing it reach 95%.
#[test]
fn a_habit_grows_faster_than_it_fades() {
    let rules = settings();
    let mut habits = Habits::default();
    let (eat, bakery) = (AffordanceId(0), Entity::from_bits(7));
    for _ in 0..18 {
        habits.did(eat, bakery, DayPart::Evening, &rules);
        habits.close(DayPart::Evening, &rules);
    }
    let strength = habits.strength(eat, bakery, DayPart::Evening);
    assert!(
        (strength - (1.0 - 0.85_f32.powi(18))).abs() < 1.0e-5,
        "{strength}"
    );
    assert!(strength > 0.94);
    // Another part of the day closing leaves it be; its own part passing undone fades it.
    habits.close(DayPart::Morning, &rules);
    assert_eq!(habits.strength(eat, bakery, DayPart::Evening), strength);
    habits.close(DayPart::Evening, &rules);
    let faded = habits.strength(eat, bakery, DayPart::Evening);
    assert!((faded - strength * 0.9).abs() < 1.0e-5, "{faded}");
    // Done twice in one part is one occasion.
    let mut once = Habits::default();
    once.did(eat, bakery, DayPart::Morning, &rules);
    once.did(eat, bakery, DayPart::Morning, &rules);
    once.close(DayPart::Morning, &rules);
    assert!((once.strength(eat, bakery, DayPart::Morning) - 0.15).abs() < 1.0e-6);
}

/// Sixteen kept: a seventeenth forgets the weakest.
#[test]
fn a_villager_keeps_sixteen_and_forgets_the_weakest() {
    let rules = settings();
    let mut habits = Habits::default();
    let eat = AffordanceId(0);
    for n in 0..16u32 {
        // Habit n done n + 1 times, so the first is the weakest.
        for _ in 0..=n {
            habits.did(
                eat,
                Entity::from_bits(u64::from(n)),
                DayPart::Afternoon,
                &rules,
            );
            habits.close(DayPart::Afternoon, &rules);
        }
    }
    assert_eq!(habits.len(), 16);
    habits.did(eat, Entity::from_bits(99), DayPart::Night, &rules);
    assert_eq!(habits.len(), 16);
    assert_eq!(
        habits.strength(eat, Entity::from_bits(0), DayPart::Afternoon),
        0.0
    );
    assert!(habits.strength(eat, Entity::from_bits(1), DayPart::Afternoon) > 0.0);
}

/// In a world, every villager keeps habits of what it has done: after three game-days each has
/// some, and the strongest are acts done day after day.
#[test]
fn villagers_form_habits_as_they_live() {
    let Built { mut world, minds } = Loaded::parse(&hamlet(FEELINGS, START, AFFORDANCES))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    for step in 1..=(3 * 3600 * 4) {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 4.0;
        schedule.run(&mut world);
    }
    for mind in &minds {
        let habits = world.get::<Habits>(mind.entity).unwrap();
        assert!(habits.len() > 0, "{} kept no habit", mind.name);
        let strongest = habits
            .iter()
            .map(|habit| habit.strength)
            .fold(0.0, f32::max);
        assert!(strongest >= 0.15, "{}: {strongest}", mind.name);
    }
}

// --- build 7: habits in the choice (`DECISIONS.md`, Nov 18, "routines build 7") ---

/// The section's `pull` (0.5 in the village), optional: without it habits pull nothing.
#[test]
fn a_habits_pull_is_its_strength_times_the_pull() {
    assert_eq!(settings().pull, 0.0, "no pull written, none");
    let with = FEELINGS.replace(r#""kept": 16 }"#, r#""kept": 16, "pull": 0.5 }"#);
    let rules = FeelingsSchema::parse(&with).unwrap().habits().unwrap();
    assert_eq!(rules.pull, 0.5);
    let bad = FEELINGS.replace(r#""kept": 16 }"#, r#""kept": 16, "pull": -1 }"#);
    let errors = FeelingsSchema::parse(&bad).unwrap_err();
    assert!(
        errors.iter().any(|error| error.path == "habits.pull"),
        "{errors:#?}"
    );
    let mut habits = Habits::default();
    let (eat, bakery) = (AffordanceId(0), Entity::from_bits(7));
    for _ in 0..18 {
        habits.did(eat, bakery, DayPart::Evening, &rules);
        habits.close(DayPart::Evening, &rules);
    }
    let strength = habits.strength(eat, bakery, DayPart::Evening);
    let pull = habits.pull(eat, bakery, DayPart::Evening, None, &rules);
    assert!((pull - 0.5 * strength).abs() < 1.0e-6, "{pull}");
    assert_eq!(
        habits.pull(eat, bakery, DayPart::Morning, None, &rules),
        0.0
    );
}

/// Sleeping out, a habit is kept for the place slept at; the favourite spot is the strongest.
#[test]
fn a_favourite_spot_is_where_it_has_slept_most() {
    use engine_minds::geography::RegionId;
    let rules = settings();
    let mut habits = Habits::default();
    let (sleep, me) = (AffordanceId(4), Entity::from_bits(3));
    assert_eq!(habits.favourite_place(sleep), None);
    for night in 0..6 {
        let place = if night < 4 { RegionId(1) } else { RegionId(0) };
        habits.did_at(sleep, me, DayPart::Night, Some(place), &rules);
        habits.close(DayPart::Night, &rules);
    }
    assert_eq!(habits.favourite_place(sleep), Some(RegionId(1)));
    for _ in 0..12 {
        habits.did_at(sleep, me, DayPart::Night, Some(RegionId(0)), &rules);
        habits.close(DayPart::Night, &rules);
    }
    assert_eq!(
        habits.favourite_place(sleep),
        Some(RegionId(0)),
        "it drifts"
    );
}

/// The hamlet with an overwhelming pull (5, so one habit outweighs everything else), its
/// villagers awake from dawn.
fn hamlet_pulled() -> Built {
    let feelings = FEELINGS.replace(r#""kept": 16 }"#, r#""kept": 16, "pull": 5 }"#);
    let feelings: &'static str = Box::leak(feelings.into_boxed_str());
    Loaded::parse(&hamlet(feelings, START, AFFORDANCES))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap()
}

fn entity_named(world: &engine_ecs::world::World, name: &str) -> Entity {
    let number = world
        .resource::<engine_minds::known::EntityNumbers>()
        .unwrap()
        .named(name)
        .unwrap();
    world
        .resource::<engine_minds::senses::Census>()
        .unwrap()
        .entity_of(number)
        .unwrap()
}

/// Gives a mind a settled habit (twenty occasions) of `act` with `with` in the morning.
fn settle_habit(
    world: &mut engine_ecs::world::World,
    mind: Entity,
    act: AffordanceId,
    with: Entity,
) {
    let rules = world
        .resource::<FeelingsSchema>()
        .unwrap()
        .habits()
        .unwrap();
    let habits = world.get_mut::<Habits>(mind).unwrap();
    for _ in 0..20 {
        habits.did(act, with, DayPart::Morning, &rules);
        habits.close(DayPart::Morning, &rules);
    }
}

/// The first choice a mind makes, its likeliest as the trace records it.
fn first_likeliest(
    world: &mut engine_ecs::world::World,
    schedule: &mut Schedule,
    mind: Entity,
    from: u32,
) -> engine_minds::decisions::Choice {
    use engine_minds::trace::ChoiceTrace;
    for step in from..from + 400 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 4.0;
        schedule.run(world);
        if let Some(chosen) = world.get::<ChoiceTrace>(mind).unwrap().iter().last() {
            return chosen.likeliest[0].choice;
        }
    }
    panic!("no choice");
}

/// A habit tips the choice of what is at hand: Alice, at the farm, with a settled habit of resting
/// at the farmhouse in the morning, has that as her likeliest choice.
#[test]
fn a_habit_tips_what_is_at_hand() {
    use engine_minds::decisions::Choice;
    let Built { mut world, minds } = hamlet_pulled();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    world.resource_mut::<GameTime>().unwrap().seconds = 0.25;
    schedule.run(&mut world);
    let alice = minds
        .iter()
        .find(|mind| mind.name == "alice")
        .unwrap()
        .entity;
    let farmhouse = entity_named(&world, "farmhouse");
    let rest = AffordanceId(1);
    settle_habit(&mut world, alice, rest, farmhouse);
    *world
        .get_mut::<engine_minds::trace::ChoiceTrace>(alice)
        .unwrap() = engine_minds::trace::ChoiceTrace::default();
    *world
        .get_mut::<engine_minds::decisions::Intent>(alice)
        .unwrap() = engine_minds::decisions::Intent::default();
    let choice = first_likeliest(&mut world, &mut schedule, alice, 2);
    assert_eq!(
        choice,
        Choice::Do {
            affordance: rest,
            target: farmhouse
        }
    );
}

/// A habit pulls trips too ("It pulls trips too"): Alice, at the farm, with a settled habit of
/// eating at the bakery in the market, has the way toward the market as her likeliest choice.
#[test]
fn a_habit_pulls_a_trip() {
    use engine_minds::decisions::Choice;
    let Built { mut world, minds } = hamlet_pulled();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    world.resource_mut::<GameTime>().unwrap().seconds = 0.25;
    schedule.run(&mut world);
    let alice = minds
        .iter()
        .find(|mind| mind.name == "alice")
        .unwrap()
        .entity;
    let bakery = entity_named(&world, "bakery");
    settle_habit(&mut world, alice, AffordanceId(0), bakery);
    *world
        .get_mut::<engine_minds::trace::ChoiceTrace>(alice)
        .unwrap() = engine_minds::trace::ChoiceTrace::default();
    *world
        .get_mut::<engine_minds::decisions::Intent>(alice)
        .unwrap() = engine_minds::decisions::Intent::default();
    let choice = first_likeliest(&mut world, &mut schedule, alice, 2);
    let market = engine_minds::geography::RegionId(0);
    assert!(
        matches!(choice, Choice::Go { to, .. } if to == market),
        "{choice:?}"
    );
}

/// The homeless sleep at their favourite spot: Anne, usually at the mill, who has slept out at the
/// market night after night, walks there to sleep.
#[test]
fn the_homeless_sleep_at_their_favourite_spot() {
    use engine_minds::geography::RegionId;
    use engine_minds::places::Whereabouts;
    use engine_minds::sleep::Sleep;
    let Built { mut world, minds } = hamlet_pulled();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    let anne = minds
        .iter()
        .find(|mind| mind.name == "anne")
        .unwrap()
        .entity;
    let rules = world
        .resource::<FeelingsSchema>()
        .unwrap()
        .habits()
        .unwrap();
    let sleep_act = AffordanceId(4);
    {
        let habits = world.get_mut::<Habits>(anne).unwrap();
        for _ in 0..10 {
            habits.did_at(sleep_act, anne, DayPart::Night, Some(RegionId(0)), &rules);
            habits.close(DayPart::Night, &rules);
        }
    }
    for step in 1..=(3600 * 4) {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 4.0;
        schedule.run(&mut world);
        if world.get::<Sleep>(anne).unwrap().asleep() {
            assert_eq!(
                world.get::<Whereabouts>(anne).unwrap().0,
                RegionId(0),
                "at the market"
            );
            return;
        }
    }
    panic!("anne never slept");
}

/// New habits count first ("New ones count first", Nov 18): one formed in this part of the day is
/// not forgotten before its part closes; the weakest of the others goes, and if all are new,
/// nothing new is formed.
#[test]
fn a_new_habit_is_not_forgotten_before_it_counts() {
    let rules = settings();
    let eat = AffordanceId(0);
    // Sixteen settled habits in the afternoon, the first the weakest.
    let mut habits = Habits::default();
    for n in 0..16u32 {
        for _ in 0..=n {
            habits.did(
                eat,
                Entity::from_bits(u64::from(n)),
                DayPart::Afternoon,
                &rules,
            );
            habits.close(DayPart::Afternoon, &rules);
        }
    }
    // In the evening a new one forgets the weakest; a second new one forgets the next weakest,
    // not the first new one, which has not counted yet.
    habits.did(eat, Entity::from_bits(100), DayPart::Evening, &rules);
    habits.did(eat, Entity::from_bits(101), DayPart::Evening, &rules);
    assert_eq!(habits.len(), 16);
    assert!(
        habits
            .iter()
            .any(|habit| habit.with == Entity::from_bits(100))
    );
    assert!(
        habits
            .iter()
            .any(|habit| habit.with == Entity::from_bits(101))
    );
    assert_eq!(
        habits.strength(eat, Entity::from_bits(1), DayPart::Afternoon),
        0.0
    );
    habits.close(DayPart::Evening, &rules);
    assert!((habits.strength(eat, Entity::from_bits(100), DayPart::Evening) - 0.15).abs() < 1e-6);
    // Sixteen all new: a seventeenth is not formed.
    let mut fresh = Habits::default();
    for n in 0..17u32 {
        fresh.did(
            eat,
            Entity::from_bits(u64::from(n)),
            DayPart::Morning,
            &rules,
        );
    }
    assert_eq!(fresh.len(), 16);
    assert!(
        !fresh
            .iter()
            .any(|habit| habit.with == Entity::from_bits(16))
    );
}
