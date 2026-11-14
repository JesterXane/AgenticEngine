//! Living Minds Phase 1 step 2a: the world a run plays. A `MindsWorld` is a world built from a
//! game's documents with its schedule and a clock; the first documents are the Phase 0
//! showcase's village (`DECISIONS.md`, "Living Minds Phase 1 step 2" and "step 2a").

use engine_minds::chance::{ChanceEvents, chance_within};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::{Drives, GameTime};
use engine_minds::gossip::GossipTally;
use engine_minds::places::Whereabouts;
use engine_minds::setup::{Documents, Loaded};
use engine_minds_harness::runner::{BatchPlan, Playthrough, play_batch};
use engine_minds_harness::world::{Clock, MindsWorld, WorldError};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// The showcase village's documents, read where the showcase keeps them.
fn village() -> Loaded {
    village_with_events(include_str!(
        "../../../examples/minds-village/data/events.json"
    ))
}

/// The showcase village with another events document.
fn village_with_events(events: &str) -> Loaded {
    let documents = Documents {
        world: include_str!("../../../examples/minds-village/data/world.json"),
        geography: include_str!("../../../examples/minds-village/data/geography.json"),
        feelings: include_str!("../../../examples/minds-village/data/feelings.json"),
        personalities: include_str!("../../../examples/minds-village/data/personalities.json"),
        affordances: include_str!("../../../examples/minds-village/data/affordances.json"),
        events,
        gossip: include_str!("../../../examples/minds-village/data/gossip.json"),
        decisions: include_str!("../../../examples/minds-village/data/decisions.json"),
        tiers: include_str!("../../../examples/minds-village/data/tiers.json"),
        episodes: include_str!("../../../examples/minds-village/data/episodes.json"),
        start: include_str!("../../../examples/minds-village/data/start.json"),
    };
    Loaded::parse(&documents).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// A short day, so a test plays several: a game minute.
const MINUTE: Clock = Clock {
    day_seconds: 60,
    steps_a_second: 6,
};

fn started(seed: u64, clock: Clock) -> MindsWorld {
    MindsWorld::new(&village(), FixedEntropy::new(seed), clock).unwrap()
}

/// Where every villager is and what it needs, to tell one run from another.
fn state(world: &MindsWorld) -> Vec<(Whereabouts, Drives)> {
    world
        .minds()
        .iter()
        .map(|mind| {
            (
                *world.world().get::<Whereabouts>(mind.entity).unwrap(),
                world.world().get::<Drives>(mind.entity).unwrap().clone(),
            )
        })
        .collect()
}

#[test]
fn a_harness_day_is_a_game_hour_in_steps_of_a_sixth_of_a_second() {
    // The owner's choices for the showcase village (Nov 13).
    let clock = Clock::default();
    assert_eq!(clock.day_seconds, 3600);
    assert_eq!(clock.steps_a_second, 6);
    assert_eq!(clock.steps_a_day(), 21_600);
    assert_eq!(MINUTE.steps_a_day(), 360);
}

#[test]
fn the_showcase_village_starts_with_its_fifty_villagers() {
    let world = started(1, MINUTE);
    assert_eq!(world.minds().len(), 50);
    assert_eq!(world.steps(), 0);
    assert_eq!(world.seconds(), 0.0);
    assert_eq!(world.clock(), MINUTE);
}

#[test]
fn a_step_moves_game_time_on_by_the_clocks_step() {
    let mut world = started(1, MINUTE);
    for _ in 0..6 {
        world.step();
    }
    assert_eq!(world.steps(), 6);
    assert_eq!(world.seconds(), 1.0);
    assert_eq!(world.world().resource::<GameTime>().unwrap().seconds, 1.0);
}

#[test]
fn a_day_plays_every_step_of_it() {
    let mut world = started(1, MINUTE);
    world.play_day();
    assert_eq!(world.steps(), 360);
    assert_eq!(world.seconds(), 60.0);
    world.play_day();
    assert_eq!(world.seconds(), 120.0);
}

#[test]
fn villagers_live_through_a_day() {
    let mut world = started(2, MINUTE);
    let before = state(&world);
    for _ in 0..5 {
        world.play_day();
    }
    assert_ne!(state(&world), before, "five game minutes changed nobody");
    assert!(
        world.world().resource::<GossipTally>().unwrap().chats > 0,
        "nobody talked in five game minutes"
    );
}

#[test]
fn a_seed_decides_how_a_village_plays() {
    let play = |seed: u64| {
        let mut world = started(seed, MINUTE);
        world.play_day();
        world.play_day();
        state(&world)
    };
    assert_eq!(play(4), play(4));
    assert_ne!(play(4), play(5));
}

#[test]
fn a_clock_needs_a_day_and_a_step() {
    for clock in [
        Clock {
            day_seconds: 0,
            steps_a_second: 6,
        },
        Clock {
            day_seconds: 60,
            steps_a_second: 0,
        },
    ] {
        let refused = MindsWorld::new(&village(), FixedEntropy::new(1), clock);
        assert!(
            matches!(refused, Err(WorldError::Clock(_))),
            "{clock:?} was taken"
        );
    }
    assert!(WorldError::Clock("x".into()).to_string().contains("clock"));
}

#[test]
fn a_batch_of_villages_plays_through_the_runner() {
    let loaded = village();
    let batch = |threads: u32| {
        play_batch(
            BatchPlan {
                runs: 4,
                days: 2,
                threads,
            },
            &mut FixedEntropy::new(9),
            |_, entropy| MindsWorld::new(&loaded, entropy, MINUTE).unwrap(),
            |world, day| {
                assert_eq!(world.seconds(), f64::from(day) * 60.0);
                state(world)
            },
        )
        .unwrap()
    };
    let one = batch(1);
    assert_eq!(one.len(), 4);
    // No two villages are alike, even before the first day: each drew its own villagers.
    assert_ne!(one[0].days[2], one[1].days[2]);
    // And threads change nothing.
    #[cfg(not(target_arch = "wasm32"))]
    assert_eq!(batch(3), one);
}

#[test]
fn the_village_has_four_kinds_of_chance_event() {
    // The owner's choices (Nov 13): two frightening and two pleasant, where each may happen.
    let loaded = village();
    let region = |name: &str| loaded.geography.region(name).unwrap();
    let places = |kind: &str| {
        let id = loaded.events.kind(kind).unwrap();
        let mut names: Vec<&str> = loaded
            .chance
            .kinds()
            .iter()
            .find(|chance| chance.kind == id)
            .unwrap_or_else(|| panic!("{kind} never happens by chance"))
            .regions
            .iter()
            .map(|&id| loaded.geography.regions()[usize::from(id.0)].name.as_str())
            .collect();
        names.sort_unstable();
        names
    };
    assert_eq!(loaded.chance.kinds().len(), 4);
    assert_eq!(places("wolf_attack"), ["ford", "mill", "wood"]);
    assert_eq!(places("fire"), ["mill", "smithy"]);
    assert_eq!(places("fair"), ["market"]);
    assert_eq!(places("good_harvest"), ["farm", "orchard"]);
    assert_eq!(loaded.chance.kinds()[0].about, loaded.numbers.named("wolf"));
    assert!(region("market").0 < 9);
}

#[test]
fn each_kind_happens_about_twelve_times_a_game_year() {
    let loaded = village();
    let clock = Clock::default();
    let steps_a_year = 365.0 * clock.steps_a_day() as f64;
    let step = 1.0 / f64::from(clock.steps_a_second);
    for kind in loaded.chance.kinds() {
        let a_year = steps_a_year * chance_within(step, kind.every_seconds);
        assert!((a_year - 12.0).abs() < 0.001, "{a_year} a year");
    }
}

#[test]
fn chance_events_happen_in_a_harness_village() {
    // The village's own events come about once a game-month, far too seldom for a test, so
    // these come every half minute.
    let events =
        include_str!("../../../examples/minds-village/data/events.json").replace("109500", "30");
    let loaded = village_with_events(&events);
    let mut world = MindsWorld::new(&loaded, FixedEntropy::new(8), MINUTE).unwrap();
    for _ in 0..5 {
        world.play_day();
    }
    let chance = world.world().resource::<ChanceEvents>().unwrap();
    // Four kinds, each about ten times in five game minutes.
    assert!(chance.total() > 15, "{} chance events", chance.total());
    for kind in loaded.chance.kinds() {
        assert!(
            chance.happened(kind.kind) > 0,
            "{:?} never happened",
            kind.kind
        );
    }
}
