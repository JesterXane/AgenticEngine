//! Living Minds Phase 0 step 6: the place feelings part. One signed 16-bit feeling per region, from
//! fear to comfort, stored as of a shared moment and faded when read.

use engine_ecs::component::{Component, Storage};
use engine_ecs::world::World;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::places::{PlaceFeelings, PlaceTime};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A thousand game seconds, to keep the arithmetic easy to read.
const HALF_LIFE: f64 = 1_000.0;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);
const HOME: RegionId = RegionId(2);

/// A feeling is kept to 16 bits with 16,383 standing for 1, so about 6 in 100,000.
const KEPT: f32 = 1.0e-4;

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "mill" }, { "name": "market" }, { "name": "home" } ],
            "links": [],
            "place_feelings": { "half_life_seconds": 1000 }
        }"#,
    )
    .unwrap()
}

/// Game time `seconds`, with the test geography's rate.
fn at(seconds: f64) -> PlaceTime {
    // The test geography's rate, without reading the document again on every call.
    PlaceTime {
        now: seconds,
        rate_per_second: std::f64::consts::LN_2 / HALF_LIFE,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= KEPT
}

// --- the component ---

/// The spec's 512 bytes of feelings, plus two 8-byte game times: the moment they are stored as of,
/// and when one was last written. And 8 more since Nov 12 for the NPC's own pace (`DECISIONS.md`,
/// "Living Minds, each NPC's pace"): it was 528 bytes until then.
#[test]
fn the_component_is_536_bytes_and_cold() {
    assert_eq!(size_of::<PlaceFeelings>(), 536);
    assert!(matches!(PlaceFeelings::STORAGE, Storage::Sparse));
}

#[test]
fn a_geography_gives_the_time_its_rate() {
    let time = geography().at(42.0);
    assert_eq!(time, at(42.0));
    assert_eq!(time.now, 42.0);
    assert_eq!(time.rate_per_second, std::f64::consts::LN_2 / HALF_LIFE);
}

#[test]
fn an_npc_starts_with_no_feeling_about_anywhere() {
    let places = PlaceFeelings::default();
    for region in [MILL, MARKET, HOME, RegionId(255)] {
        assert_eq!(places.feeling(region, at(0.0)), 0.0);
        assert_eq!(places.feeling(region, at(1.0e9)), 0.0);
    }
}

#[test]
fn a_feeling_runs_from_fear_to_comfort() {
    let mut places = PlaceFeelings::default();
    places.feel(MILL, -0.4, at(0.0));
    places.feel(HOME, 0.7, at(0.0));
    assert!(close(places.feeling(MILL, at(0.0)), -0.4));
    assert!(close(places.feeling(HOME, at(0.0)), 0.7));
    assert_eq!(places.feeling(MARKET, at(0.0)), 0.0);

    places.feel(MILL, -0.9, at(0.0));
    assert_eq!(
        places.feeling(MILL, at(0.0)),
        -1.0,
        "no more afraid than -1"
    );
    places.set(HOME, 3.0, at(0.0));
    assert_eq!(
        places.feeling(HOME, at(0.0)),
        1.0,
        "no more comforted than 1"
    );
}

#[test]
fn feeling_again_adds_to_what_is_felt() {
    let mut places = PlaceFeelings::default();
    places.feel(MILL, -0.25, at(0.0));
    places.feel(MILL, -0.25, at(0.0));
    places.feel(MILL, 0.125, at(0.0));
    assert!(close(places.feeling(MILL, at(0.0)), -0.375));
}

#[test]
fn a_feeling_that_is_not_a_number_becomes_neutral() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, 0.5, at(0.0));
    places.set(MILL, f32::NAN, at(0.0));
    assert_eq!(places.feeling(MILL, at(0.0)), 0.0);
    places.set(MILL, 0.5, at(0.0));
    places.feel(MILL, f32::NAN, at(0.0));
    assert_eq!(places.feeling(MILL, at(0.0)), 0.0);
}

// --- fading ---

#[test]
fn fear_and_comfort_both_fade_toward_neutral() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.6, at(0.0));
    places.set(HOME, 0.8, at(0.0));
    assert!(close(places.feeling(MILL, at(HALF_LIFE)), -0.3));
    assert!(close(places.feeling(HOME, at(HALF_LIFE)), 0.4));
    assert!(close(places.feeling(HOME, at(3.0 * HALF_LIFE)), 0.1));
}

#[test]
fn reading_a_feeling_changes_nothing() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 0.8, at(0.0));
    let before = places.clone();
    for second in 0..10_000 {
        places.feeling(HOME, at(f64::from(second)));
    }
    assert_eq!(places, before);
}

/// Gate 0's check, closed-form decay matches stepped decay, for place feelings: an NPC whose
/// feeling is touched sixty times a second for a game hour is where an untouched one is. A 16-bit
/// value faded a step at a time would never have moved.
#[test]
fn touching_a_feeling_every_step_neither_stalls_nor_drifts() {
    let mut untouched = PlaceFeelings::default();
    untouched.set(HOME, 0.8, at(0.0));
    let mut touched = untouched.clone();
    for step in 1..=216_000 {
        touched.feel(HOME, 0.0, at(f64::from(step) / 60.0));
    }
    let hour = at(3_600.0);
    // 3.6 half-lives.
    assert!(
        close(untouched.feeling(HOME, hour), 0.065_98),
        "{}",
        untouched.feeling(HOME, hour)
    );
    assert!(
        close(touched.feeling(HOME, hour), untouched.feeling(HOME, hour)),
        "{} against {}",
        touched.feeling(HOME, hour),
        untouched.feeling(HOME, hour)
    );
}

/// The pattern that would stall a re-base on every write: comfort at home topped up every step,
/// while a faint fear of the mill has to keep fading.
#[test]
fn a_faint_feeling_keeps_fading_while_a_strong_one_is_topped_up() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.01, at(0.0));
    for step in 1..=216_000 {
        places.feel(HOME, 0.001, at(f64::from(step) / 60.0));
    }
    let hour = at(3_600.0);
    assert!(
        places.feeling(HOME, hour) > 0.9,
        "{}",
        places.feeling(HOME, hour)
    );
    // 0.01 after 3.6 half-lives is 0.0008.
    assert!(
        close(places.feeling(MILL, hour), -0.000_82),
        "{}",
        places.feeling(MILL, hour)
    );
}

#[test]
fn a_feeling_left_alone_fades_to_nothing() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.0005, at(0.0));
    assert!(places.feeling(MILL, at(0.0)) < 0.0);
    assert!(places.feeling(MILL, at(30.0 * HALF_LIFE)).abs() < 1.0e-9);
}

/// Once the fade so far passes a half, the next write re-bases every feeling, and a faint one
/// rounds to exactly nothing in the end.
#[test]
fn a_faint_feeling_rounds_to_exactly_nothing_under_later_writes() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.0005, at(0.0));
    for half_lives in 1..=20 {
        places.feel(HOME, 0.1, at(f64::from(half_lives) * 1.01 * HALF_LIFE));
    }
    assert_eq!(places.feeling(MILL, at(21.0 * HALF_LIFE)), 0.0);
}

// --- new feelings beside old ones ---

/// A new feeling is stored against the old moment, scaled up, so the old ones aren't touched.
#[test]
fn a_new_feeling_fits_beside_old_ones_without_disturbing_them() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 1.0, at(0.0));
    let later = 0.9 * HALF_LIFE;
    places.feel(MILL, -0.9, at(later));

    // A half to the power 0.9.
    let faded = 0.535_887;
    assert!(close(places.feeling(HOME, at(later)), faded));
    assert!(close(places.feeling(MILL, at(later)), -0.9));
    assert!(close(
        places.feeling(HOME, at(later + HALF_LIFE)),
        faded / 2.0
    ));
    assert!(close(places.feeling(MILL, at(later + HALF_LIFE)), -0.45));
}

#[test]
fn a_write_long_after_the_last_keeps_every_feeling_right() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 1.0, at(0.0));
    let later = 5.0 * HALF_LIFE;
    places.set(MARKET, 0.5, at(later));

    assert!(close(places.feeling(HOME, at(later)), 1.0 / 32.0));
    assert!(close(places.feeling(MARKET, at(later)), 0.5));
    assert!(close(
        places.feeling(HOME, at(later + HALF_LIFE)),
        1.0 / 64.0
    ));
    assert!(close(places.feeling(MARKET, at(later + HALF_LIFE)), 0.25));
}

#[test]
fn a_first_feeling_long_into_the_game_is_kept_whole() {
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.6, at(1.0e9));
    assert!(close(places.feeling(MILL, at(1.0e9)), -0.6));
    assert!(close(places.feeling(MILL, at(1.0e9 + HALF_LIFE)), -0.3));
}

// --- odd clocks ---

/// If the game's clock goes back, a feeling doesn't grow: it reads as it was when one was last
/// written.
#[test]
fn a_clock_set_back_reads_feelings_as_they_were_last_written() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 0.8, at(2_000.0));
    assert!(close(places.feeling(HOME, at(500.0)), 0.8));
}

/// A write under a clock that went back restarts fading from that time.
#[test]
fn a_write_under_a_clock_set_back_restarts_fading_from_there() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 0.8, at(2_000.0));
    places.set(MILL, -0.4, at(500.0));
    assert!(close(places.feeling(HOME, at(500.0)), 0.8));
    assert!(close(places.feeling(HOME, at(500.0 + HALF_LIFE)), 0.4));
    assert!(close(places.feeling(MILL, at(500.0 + HALF_LIFE)), -0.2));
}

#[test]
fn a_clock_that_is_not_a_number_fades_nothing() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 0.8, at(100.0));
    assert!(close(places.feeling(HOME, at(f64::NAN)), 0.8));
    places.feel(MILL, -0.3, at(f64::NAN));
    assert!(close(places.feeling(HOME, at(100.0 + HALF_LIFE)), 0.4));
    assert!(close(places.feeling(MILL, at(100.0 + HALF_LIFE)), -0.15));
}

#[test]
fn a_rate_of_zero_never_fades() {
    let forever = PlaceTime {
        now: 1.0e12,
        rate_per_second: 0.0,
    };
    let mut places = PlaceFeelings::default();
    places.set(
        HOME,
        0.8,
        PlaceTime {
            now: 0.0,
            rate_per_second: 0.0,
        },
    );
    assert!(close(places.feeling(HOME, forever), 0.8));
}

// --- in a world ---

#[test]
fn an_npc_carries_its_place_feelings() {
    let mut world = World::new();
    let mut places = PlaceFeelings::default();
    places.feel(MILL, -0.5, at(0.0));
    let npc = world.spawn(places);
    world
        .get_mut::<PlaceFeelings>(npc)
        .unwrap()
        .feel(HOME, 0.5, at(10.0));
    let places = world.get::<PlaceFeelings>(npc).unwrap();
    assert!(close(places.feeling(MILL, at(HALF_LIFE)), -0.25));
    assert!(places.feeling(HOME, at(10.0)) > 0.49);
}

/// The same when the clock goes back only a little, to before a feeling stored scaled up against
/// an older moment was written: nothing reads stronger than it was at the last write.
#[test]
fn a_clock_set_back_a_little_grows_nothing_either() {
    let mut places = PlaceFeelings::default();
    places.set(HOME, 1.0, at(0.0));
    places.feel(MILL, -0.4, at(0.9 * HALF_LIFE));
    assert!(close(places.feeling(MILL, at(100.0)), -0.4));
    assert!(close(places.feeling(HOME, at(100.0)), 0.535_887));
}
