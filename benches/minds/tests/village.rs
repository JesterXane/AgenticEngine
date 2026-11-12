//! The benchmark's village: every Living Minds part built so far, in one world and one schedule.
//! The timings mean something only if the village is doing its work, so these check that it is.

use minds_bench::village::{SYSTEMS, Village, regions_for};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn run(village: &mut Village, steps: u32) {
    for _ in 0..steps {
        village.step();
    }
}

#[test]
fn a_village_is_as_big_as_asked() {
    let village = Village::new(50, 1);
    assert_eq!(village.npcs(), 50);
    assert_eq!(village.regions(), 8);
    assert_eq!(regions_for(1_000), 40);
    assert_eq!(regions_for(8), 8, "never fewer than a row of eight");
    assert_eq!(regions_for(100_000), 40, "nor more than forty");
}

/// The spec's tier sizes: at most 50 Near and 200 Mid, and the rest Far.
#[test]
fn a_thousand_minds_sort_into_the_specs_tiers() {
    let mut village = Village::new(1_000, 1);
    run(&mut village, 2);
    let summary = village.summary();
    assert_eq!(summary.near, 50);
    assert_eq!(summary.mid, 200);
    assert_eq!(summary.far, 750);
}

#[test]
fn a_small_village_has_minds_in_every_tier() {
    let mut village = Village::new(50, 1);
    run(&mut village, 2);
    let summary = village.summary();
    assert!(
        summary.near > 0 && summary.mid > 0 && summary.far > 0,
        "{summary:?}"
    );
    assert_eq!(summary.near + summary.mid + summary.far, 50);
}

/// Ten game seconds in, the waking minds have chosen things to do, gossiped, and remembered the
/// events sent every two seconds.
#[test]
fn the_village_is_busy() {
    let mut village = Village::new(50, 1);
    run(&mut village, 600);
    let summary = village.summary();
    assert!(
        summary.acting + summary.going + summary.idle > 0,
        "{summary:?}"
    );
    assert!(
        summary.acting + summary.going > 0,
        "someone is doing more than idling: {summary:?}"
    );
    assert!(summary.episodes > 0, "{summary:?}");
    run(&mut village, 1_200);
    assert!(village.summary().chats > 0, "{:?}", village.summary());
}

/// Only every other region has a well, so a tired villager without one has to walk to the next
/// region. Without journeys, `decide` would never work out a route and its cost would read low.
#[test]
fn some_villagers_travel() {
    let mut village = Village::new(50, 1);
    let mut most_going = 0;
    for _ in 0..30 {
        run(&mut village, 60);
        most_going = most_going.max(village.summary().going);
    }
    assert!(most_going > 0, "nobody set out in thirty game seconds");
}

#[test]
fn the_same_seed_gives_the_same_village() {
    let (mut a, mut b) = (Village::new(50, 7), Village::new(50, 7));
    run(&mut a, 600);
    run(&mut b, 600);
    assert_eq!(a.summary(), b.summary());
}

/// Every system the report names ran, and the profile timed it.
#[test]
fn the_profile_has_every_system() {
    let mut village = Village::new(50, 1);
    run(&mut village, 120);
    let profile = village.profile();
    assert_eq!(profile.steps, 120);
    for system in SYSTEMS {
        let found = profile
            .systems
            .iter()
            .find(|profiled| profiled.name.ends_with(system))
            .unwrap_or_else(|| panic!("{system} isn't in the profile"));
        assert!(found.runs > 0, "{system} never ran");
    }
    assert_eq!(profile.systems.len(), SYSTEMS.len());
}

/// A profile reset starts the count again, so a warm-up can be left out of the timings.
#[test]
fn a_reset_leaves_the_warm_up_out() {
    let mut village = Village::new(50, 1);
    run(&mut village, 60);
    village.reset_profile();
    run(&mut village, 30);
    assert_eq!(village.profile().steps, 30);
}

/// The timings are of traits and paces in use: every villager has a personality trait from the
/// engine's catalogue, and every fifth a pace of its own.
#[test]
fn every_villager_has_a_trait_and_every_fifth_a_pace() {
    let village = Village::new(100, 1);
    let summary = village.summary();
    assert_eq!(summary.tempered, 100);
    assert_eq!(summary.paced, 20);
    assert!(SYSTEMS.contains(&"tally_traits"));
}
