//! Living Minds Phase 0 step 17: "Fear at the mill", the showcase's village, with no drawing.
//! Each test is one thing the spec says the showcase shows: a wolf attack at the mill frightens
//! those who see it, the fear spreads to others as they gossip, paths bend round the mill, and
//! the fear fades under fast-forward.

use minds_village::sim::{Place, STEP_HZ, Village};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Runs the village for a while of game time, at its present speed.
fn run(village: &mut Village, game_seconds: f64) {
    let steps = game_seconds * f64::from(STEP_HZ) / f64::from(village.speed());
    for _ in 0..steps.round() as u64 {
        village.step();
    }
}

/// How many villagers fear the mill at all.
fn afraid_of_the_mill(village: &Village) -> usize {
    let mill = village.region("mill");
    village
        .villagers()
        .iter()
        .filter(|villager| village.feeling(villager.entity, mill) < -0.05)
        .count()
}

/// The village a few game minutes in, with everyone about their day.
fn settled() -> Village {
    let mut village = Village::new(1);
    run(&mut village, 240.0);
    village
}

// --- the village ---

#[test]
fn the_village_is_fifty_named_villagers_in_nine_regions() {
    let village = Village::new(1);
    assert_eq!(village.villagers().len(), 50);
    assert_eq!(village.regions().len(), 9);
    assert_eq!(village.villagers()[0].name, "alice");
    for name in ["market", "mill", "farm", "green", "ford", "wood"] {
        assert!(
            village.regions().iter().any(|region| region == name),
            "{name}"
        );
    }
    // Everyone starts at home, and knows the mill.
    let alice = &village.villagers()[0];
    assert_eq!(village.place(alice.entity).region, village.region("farm"));
    assert_eq!(village.feeling(alice.entity, village.region("mill")), 0.0);
}

/// The showcase shows every mind, so none may be asleep off in a far tier.
#[test]
fn every_villager_is_awake() {
    let mut village = Village::new(1);
    run(&mut village, 5.0);
    let summary = village.summary();
    assert_eq!(summary.near, 50, "{summary:?}");
    assert_eq!(summary.asleep, 0, "{summary:?}");
}

/// Farm folk eat at the market and market folk work at the farm, and the short way between
/// them is through the mill.
#[test]
fn villagers_go_about_their_day_through_the_mill() {
    let village = settled();
    let summary = village.summary();
    assert!(summary.acting > 0 && summary.going > 0, "{summary:?}");
    assert!(
        village.arrivals(village.region("mill")) >= 10,
        "{}",
        village.arrivals(village.region("mill"))
    );
    assert!(village.arrivals(village.region("market")) >= 10);
    assert_eq!(
        afraid_of_the_mill(&village),
        0,
        "nothing has happened there yet"
    );
}

/// A walker is shown part of the way along its link.
#[test]
fn a_walker_is_part_of_the_way_along() {
    let village = settled();
    let walking: Vec<Place> = village
        .villagers()
        .iter()
        .map(|villager| village.place(villager.entity))
        .filter(|place| place.toward.is_some())
        .collect();
    assert!(!walking.is_empty());
    for place in &walking {
        let (next, progress) = place.toward.unwrap();
        assert_ne!(next, place.region);
        assert!((0.0..=1.0).contains(&progress), "{progress}");
    }
}

// --- the wolf attack ---

/// Those at the mill when the wolf comes fear it at once. Those elsewhere have heard nothing.
#[test]
fn a_wolf_attack_frightens_those_at_the_mill() {
    let mut village = settled();
    let mill = village.region("mill");
    let there: Vec<_> = village
        .villagers()
        .iter()
        .filter(|villager| village.place(villager.entity).region == mill)
        .map(|villager| villager.entity)
        .collect();
    assert!(!there.is_empty(), "someone is at the mill");
    village.wolf_attack();
    village.step();

    for &witness in &there {
        assert!(
            village.feeling(witness, mill) < -0.7,
            "{}",
            village.feeling(witness, mill)
        );
    }
    assert_eq!(
        afraid_of_the_mill(&village),
        there.len(),
        "only those who saw it"
    );
    assert_eq!(village.attacks(), 1);
}

/// Over the next game minutes the fear reaches villagers who were nowhere near, as those who saw
/// it talk.
#[test]
fn fear_of_the_mill_spreads_by_gossip() {
    let mut village = settled();
    village.wolf_attack();
    village.step();
    let witnesses = afraid_of_the_mill(&village);
    run(&mut village, 300.0);
    let afraid = afraid_of_the_mill(&village);
    assert!(
        afraid >= witnesses + 8,
        "{afraid} afraid, of whom {witnesses} saw it"
    );
    assert!(village.summary().chats > 0);
    // The village's mean feeling about the mill, which the heatmap shows, is fear.
    // Gossip blends feelings, so fear thins as it spreads: all fifty mildly afraid, where seven
    // were terrified.
    assert!(village.village_feeling(village.region("mill")).unwrap() < -0.05);
}

/// Before the attack the short way between farm and market is through the mill. After it, the
/// frightened go round by the ford.
#[test]
fn paths_bend_round_the_mill() {
    let mut village = settled();
    let (mill, ford) = (village.region("mill"), village.region("ford"));
    let (mill_before, ford_before) = (village.arrivals(mill), village.arrivals(ford));
    run(&mut village, 240.0);
    let through_mill = village.arrivals(mill) - mill_before;
    let by_ford = village.arrivals(ford) - ford_before;
    assert!(
        through_mill > 4 * by_ford.max(1),
        "{through_mill} by the mill, {by_ford} by the ford"
    );

    village.wolf_attack();
    // Give the news a few minutes to get about.
    run(&mut village, 240.0);
    let (mill_before, ford_before) = (village.arrivals(mill), village.arrivals(ford));
    run(&mut village, 240.0);
    let through_mill_after = village.arrivals(mill) - mill_before;
    let by_ford_after = village.arrivals(ford) - ford_before;
    assert!(
        through_mill_after * 2 < through_mill,
        "{through_mill_after} by the mill after, {through_mill} before"
    );
    assert!(
        by_ford_after > by_ford + 5,
        "{by_ford_after} by the ford after, {by_ford} before"
    );
}

/// Fast-forward a few game hours and the fear has faded.
#[test]
fn the_fear_fades_under_fast_forward() {
    let mut village = settled();
    village.wolf_attack();
    run(&mut village, 300.0);
    let mill = village.region("mill");
    let at_its_height = village.village_feeling(mill).unwrap();
    assert!(at_its_height < -0.05, "{at_its_height}");

    village.set_speed(120);
    assert_eq!(village.speed(), 120);
    let steps_before = village.steps();
    run(&mut village, 4.0 * 3600.0);
    // Four game hours in two real minutes of steps.
    assert_eq!(
        village.steps() - steps_before,
        4 * 3600 * u64::from(STEP_HZ) / 120
    );
    let faded = village.village_feeling(mill).map_or(0.0, f32::abs);
    assert!(faded < 0.02, "{faded}");
    assert!(
        afraid_of_the_mill(&village) <= 2,
        "{}",
        afraid_of_the_mill(&village)
    );
}

// --- repeatable ---

/// The demo's stills are the same actions at fixed steps, so the same seed has to give the same
/// village each time.
#[test]
fn the_same_seed_and_the_same_actions_give_the_same_village() {
    let play = || {
        let mut village = Village::new(7);
        run(&mut village, 60.0);
        village.wolf_attack();
        run(&mut village, 120.0);
        let places: Vec<Place> = village
            .villagers()
            .iter()
            .map(|villager| village.place(villager.entity))
            .collect();
        (village.summary(), places)
    };
    assert_eq!(play(), play());
}

#[test]
fn a_different_seed_gives_a_different_village() {
    let chats = |seed: u64| {
        let mut village = Village::new(seed);
        run(&mut village, 240.0);
        (
            village.summary().chats,
            village.arrivals(village.region("market")),
        )
    };
    assert_ne!(chats(1), chats(2));
}
