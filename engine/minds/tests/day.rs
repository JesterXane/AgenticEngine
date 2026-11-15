//! Living Minds Phase 1 step 2, routines, build 1: the light (decided Nov 15, `DECISIONS.md`,
//! "the light, the first numbers, and homes before sleep"). The world document may have a `day`
//! section: how long a game-day and a game-year are and how much of a day is light at
//! midsummer and at midwinter. From it and the game time comes the daylight: the one thing in
//! a world that keeps time. Game time 0 is dawn at the spring equinox.

use engine_minds::data::{DataError, WorldSchema};
use engine_minds::day::Day;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// The world document with this `day` section, or with none.
fn world(day: Option<&str>) -> String {
    let day = day.map_or(String::new(), |section| format!(r#", "day": {section}"#));
    format!(r#"{{ "kinds": [ {{ "name": "villager", "max": 4 }} ]{day} }}"#)
}

/// The village's day, the owner's choices: a game hour, 365 to the year, light for two thirds
/// of the day at midsummer and a third at midwinter.
const VILLAGE: &str = r#"{ "seconds": 3600, "year_days": 365, "light": { "midsummer": 0.6667, "midwinter": 0.3333 } }"#;

fn village() -> Day {
    WorldSchema::parse(&world(Some(VILLAGE)))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .day()
        .expect("the document has a day")
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "world" && error.path == path)
}

fn close(a: f32, b: f32, within: f32) -> bool {
    (a - b).abs() <= within
}

const DAY: f64 = 3600.0;
const YEAR: f64 = 365.0 * DAY;

/// The share of a game-day, counted a second at a time from `from`, in which the sun is up.
fn share_lit(day: &Day, from: f64) -> f32 {
    let lit = (0..3600)
        .filter(|&second| day.at(from + f64::from(second)).sun > 0.0)
        .count();
    lit as f32 / 3600.0
}

// --- the document ---

#[test]
fn the_world_document_may_say_what_a_day_is() {
    let day = village();
    assert_eq!(day.seconds, 3600.0);
    assert_eq!(day.year_days, 365.0);
    assert!(close(day.midsummer, 0.6667, 1.0e-6) && close(day.midwinter, 0.3333, 1.0e-6));
    // A document that doesn't say has no day, and reads as it always has.
    let plain = WorldSchema::parse(&world(None)).unwrap();
    assert_eq!(plain.day(), None);
}

#[test]
fn every_problem_in_the_day_is_reported() {
    let bad = world(Some(
        r#"{ "seconds": 0, "year_days": 0.5,
             "light": { "midsummer": 1, "midwinter": -0.2, "noon": 1 }, "soon": 1 }"#,
    ));
    let errors = WorldSchema::parse(&bad).unwrap_err();
    for path in [
        "day.seconds",
        "day.year_days",
        "day.light.midsummer",
        "day.light.midwinter",
        "day.light.noon",
        "day.soon",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 6, "{errors:#?}");
    // Each part is needed.
    let errors = WorldSchema::parse(&world(Some("{}"))).unwrap_err();
    for path in ["day.seconds", "day.year_days", "day.light"] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    // And the section is an object.
    let errors = WorldSchema::parse(&world(Some("3600"))).unwrap_err();
    assert!(has(&errors, "day"), "{errors:#?}");
}

// --- a day ---

#[test]
fn game_time_nought_is_dawn_at_the_spring_equinox() {
    let day = village();
    let dawn = day.at(0.0);
    assert_eq!(dawn.day, 0);
    assert!(close(dawn.phase, 0.0, 1.0e-6));
    assert!(close(dawn.year, 0.0, 1.0e-6));
    // Half the day is light, and the sun is on the horizon.
    assert!(close(dawn.lit, 0.5, 1.0e-4), "{}", dawn.lit);
    assert!(close(dawn.sun, 0.0, 1.0e-3), "{}", dawn.sun);
    assert!(close(dawn.light, 0.0, 1.0e-3));
    // A moment later it is up, and a moment before it was down.
    assert!(day.at(1.0).sun > 0.0);
}

#[test]
fn the_sun_climbs_to_noon_sets_at_dusk_and_is_lowest_at_midnight() {
    let day = village();
    // The first day: noon a quarter of the way through it, dusk at half, midnight at three
    // quarters.
    let noon = day.at(900.0);
    assert!(close(noon.phase, 0.25, 1.0e-6));
    assert!(
        close(noon.sun, 1.0, 1.0e-3) && close(noon.light, 1.0, 1.0e-3),
        "{noon:?}"
    );
    let dusk = day.at(1800.0);
    assert!(close(dusk.sun, 0.0, 0.01), "{dusk:?}");
    let midnight = day.at(2700.0);
    assert!(close(midnight.sun, -1.0, 1.0e-3), "{midnight:?}");
    // By night there is no light: the light is the sun where it is up, and nothing below.
    assert_eq!(midnight.light, 0.0);
    assert_eq!(day.at(2000.0).light, 0.0);
    // Mid-morning is between.
    let morning = day.at(450.0);
    assert!(morning.sun > 0.5 && morning.sun < 0.9, "{morning:?}");
    assert_eq!(morning.light, morning.sun);
    // The next day is day 1, and begins the same way.
    let next = day.at(3600.0);
    assert_eq!(next.day, 1);
    assert!(close(next.phase, 0.0, 1.0e-6));
}

#[test]
fn the_light_never_jumps() {
    let day = village();
    // A second at a time through two days, and across the turn of the year.
    for start in [0.0, YEAR - DAY] {
        let mut last = day.at(start);
        for second in 1..=7200 {
            let now = day.at(start + f64::from(second));
            assert!(
                (now.sun - last.sun).abs() < 0.005,
                "from {last:?} to {now:?} at {second}"
            );
            assert!((now.lit - last.lit).abs() < 1.0e-4);
            last = now;
        }
    }
}

// --- a year ---

#[test]
fn half_the_day_is_light_at_the_equinoxes() {
    let day = village();
    assert!(
        close(share_lit(&day, 0.0), 0.5, 0.01),
        "{}",
        share_lit(&day, 0.0)
    );
    // The autumn equinox is half a year on.
    let autumn = (YEAR / 2.0 / DAY).floor() * DAY;
    assert!(close(day.at(autumn).lit, 0.5, 0.01));
    assert!(close(share_lit(&day, autumn), 0.5, 0.01));
}

#[test]
fn two_thirds_of_the_day_is_light_at_midsummer_and_a_third_at_midwinter() {
    let day = village();
    // Midsummer is a quarter of the year on, in day 91; midwinter three quarters, in day 273.
    let midsummer = 91.0 * DAY;
    assert_eq!(day.at(midsummer).day, 91);
    assert!(
        close(day.at(midsummer).lit, 0.6667, 0.001),
        "{:?}",
        day.at(midsummer)
    );
    assert!(
        close(share_lit(&day, midsummer), 0.6667, 0.01),
        "{}",
        share_lit(&day, midsummer)
    );
    let midwinter = 273.0 * DAY;
    assert!(
        close(day.at(midwinter).lit, 0.3333, 0.001),
        "{:?}",
        day.at(midwinter)
    );
    assert!(
        close(share_lit(&day, midwinter), 0.3333, 0.01),
        "{}",
        share_lit(&day, midwinter)
    );
    // The year comes round: a year on is the spring equinox again.
    assert!(close(day.at(YEAR).lit, 0.5, 1.0e-3));
    assert!(close(day.at(YEAR).year, 0.0, 1.0e-4));
    assert_eq!(day.at(YEAR).day, 365);
}

#[test]
fn noon_keeps_its_place_and_dawn_moves_with_the_season() {
    let day = village();
    // Noon is a quarter of the way through every day.
    for which in [0.0, 91.0, 182.0, 273.0] {
        let noon = day.at(which * DAY + 900.0);
        assert!(close(noon.sun, 1.0, 1.0e-3), "day {which}: {noon:?}");
    }
    // At midsummer the sun is already up at the start of the day, which is when it rose at
    // the equinox; at midwinter it is still down.
    assert!(day.at(91.0 * DAY).sun > 0.2, "{:?}", day.at(91.0 * DAY));
    assert!(day.at(273.0 * DAY).sun < -0.2, "{:?}", day.at(273.0 * DAY));
    // And the nights are as deep as the days are bright, whatever their length.
    assert!(close(day.at(91.0 * DAY + 2700.0).sun, -1.0, 1.0e-3));
    assert!(close(day.at(273.0 * DAY + 2700.0).sun, -1.0, 1.0e-3));
}

#[test]
fn a_time_that_is_not_a_number_has_no_light() {
    let day = village();
    let never = day.at(f64::NAN);
    assert_eq!((never.sun, never.light, never.day), (0.0, 0.0, 0));
}
