//! The day and its light: the one thing in a world that keeps time (decided Nov 15,
//! `DECISIONS.md`, "the light, the first numbers, and homes before sleep").
//!
//! A game's world document may have a `day` section:
//!
//! ```json
//! "day": { "seconds": 3600, "year_days": 365,
//!          "light": { "midsummer": 0.6667, "midwinter": 0.3333 } }
//! ```
//!
//! `seconds` is a game-day in game seconds, `year_days` a game-year in game-days, and the two
//! `light` numbers the share of a day that is light on the longest day and on the shortest,
//! each more than 0 and less than 1. Game time 0 is dawn at the spring equinox: a day half
//! light and half dark, with the days lengthening from there.
//!
//! [`Day::at`] gives the [`Daylight`] at a game time. Nothing else in Living Minds reads the
//! clock for what time of day it is: what an NPC does by day or by night comes of its own
//! state meeting this light.

use engine_core::json::Json;
use engine_core::math::{cos, sin};

use crate::data::{Report, join, number};

/// A game's day and year. A resource, where the world document has a `day` section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    /// A game-day, in game seconds.
    pub seconds: f64,
    /// A game-year, in game-days.
    pub year_days: f64,
    /// The share of the longest day that is light.
    pub midsummer: f32,
    /// The share of the shortest day that is light.
    pub midwinter: f32,
}

/// The light at one game time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// Which game-day it is, counting from 0.
    pub day: u64,
    /// How far through the game-day it is, from 0 to 1. Noon is at a quarter, whatever the
    /// season, and midnight at three quarters.
    pub phase: f32,
    /// How far through the game-year it is, from 0 at the spring equinox to 1.
    pub year: f32,
    /// The share of a day that is light at this time of year.
    pub lit: f32,
    /// Where the sun stands: 1 at noon, 0 as it rises and as it sets, -1 at midnight. It moves
    /// smoothly, and is above 0 for `lit` of the day.
    pub sun: f32,
    /// How light it is: the sun where it is up, and nothing by night.
    pub light: f32,
}

const TAU: f64 = std::f64::consts::TAU;

impl Day {
    /// The light at game time `seconds`. A time that isn't a number has none.
    pub fn at(&self, seconds: f64) -> Daylight {
        if !seconds.is_finite() {
            return Daylight {
                day: 0,
                phase: 0.0,
                year: 0.0,
                lit: 0.0,
                sun: 0.0,
                light: 0.0,
            };
        }
        let days = seconds / self.seconds;
        let whole = days.floor();
        let phase = days - whole;
        let years = days / self.year_days;
        let year = years - years.floor();
        // The share of the day that is light swings once a year about its middle value,
        // longest a quarter of the year after the spring equinox.
        let (most, least) = (f64::from(self.midsummer), f64::from(self.midwinter));
        let lit = (most + least) / 2.0 + (most - least) / 2.0 * sin(TAU * year);
        // The sun's height through the day is a wave with noon at a quarter. It is up while
        // the wave is above the level that leaves `lit` of the day above it.
        let height = cos(TAU * (phase - 0.25));
        let horizon = cos(std::f64::consts::PI * lit);
        let sun = if height >= horizon {
            (height - horizon) / (1.0 - horizon)
        } else {
            (height - horizon) / (1.0 + horizon)
        };
        Daylight {
            day: whole.max(0.0) as u64,
            phase: phase as f32,
            year: year as f32,
            lit: lit as f32,
            sun: sun as f32,
            light: sun.max(0.0) as f32,
        }
    }
}

/// Reads the world document's `day` section, reporting every problem in it.
pub(crate) fn read_day(report: &mut Report, value: &Json) -> Option<Day> {
    let path = "day";
    let written = report.object(path, value)?;
    report.keys(path, written, &["seconds", "year_days", "light"]);
    // A number that has to be at least `least` (or more than it).
    let amount = |report: &mut Report,
                  at: &str,
                  members: &[(String, Json)],
                  key: &str,
                  ok: &dyn Fn(f64) -> bool,
                  want: &str| {
        let value = report.required(at, members, key)?;
        match number(value) {
            Some(read) if ok(read) => Some(read),
            _ => {
                report.error(
                    join(at, key),
                    format!("has to be {want}, and is {}", value.to_text()),
                );
                None
            }
        }
    };
    let seconds = amount(
        report,
        path,
        written,
        "seconds",
        &|read| read > 0.0,
        "a number above 0",
    );
    let year_days = amount(
        report,
        path,
        written,
        "year_days",
        &|read| read >= 1.0,
        "a number of at least 1",
    );
    let light = match report.required(path, written, "light") {
        None => None,
        Some(value) => {
            let at = join(path, "light");
            match report.object(&at, value) {
                None => None,
                Some(shares) => {
                    report.keys(&at, shares, &["midsummer", "midwinter"]);
                    let share = |read: f64| read > 0.0 && read < 1.0;
                    let want = "a share of the day, above 0 and below 1";
                    let midsummer = amount(report, &at, shares, "midsummer", &share, want);
                    let midwinter = amount(report, &at, shares, "midwinter", &share, want);
                    midsummer.zip(midwinter)
                }
            }
        }
    };
    let (midsummer, midwinter) = light?;
    Some(Day {
        seconds: seconds?,
        year_days: year_days?,
        midsummer: midsummer as f32,
        midwinter: midwinter as f32,
    })
}
