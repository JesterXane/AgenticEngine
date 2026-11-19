//! Sleep (Living Minds routines build 4; `DECISIONS.md`, Nov 15, "Pressure and light", "The
//! research's, scaled", "Build homes first after all"; Nov 18, "routines build 4: how sleep
//! competes, sleep away from home, and where the homeless sleep" and its second round).
//!
//! The feelings document may have a `sleep` section:
//!
//! ```json
//! "sleep": { "build_seconds": 2730, "drain_seconds": 630, "sleep_at": 0.6, "wake_at": 0.17,
//!            "light_moves": 0.1, "too_tired": 0.8 }
//! ```
//!
//! - **Pressure** (the two-process model's): each mind's [`Sleep`] pressure, from 0 to 1, builds
//!   toward 1 while it is awake, with a time constant of `build_seconds`, and drains toward 0
//!   while it sleeps, with one of `drain_seconds`.
//! - **The marks:** a mind wants sleep past `sleep_at` and wakes at `wake_at`; the light moves
//!   both by `light_moves` × the sun ([`Daylight::sun`](crate::day::Daylight::sun), 1 at noon,
//!   -1 at midnight), so sleep comes easier in the dark and lasts longer in it. In a world with
//!   no `day`, the sun stands at 0.
//! - **Too tired:** a mind still awake at `too_tired` falls asleep where it stands.
//!
//! **The act of sleeping** is an affordance with a `sleep` section (`"sleep": { "pull": 3 }`),
//! offered by a house and saying no seconds: it lasts until the sleeper wakes. Past its mark, a
//! mind is offered it at its own house ([`Home`](crate::homes::Home)), or, with no home, at the
//! place it was usually found in at the start, by itself; where that is elsewhere, the way
//! there. Its score is `pull` × how far the pressure is from the mark toward `too_tired`, so it
//! nearly always wins but can be outweighed for a while. The generic gathering of what a mind
//! could do leaves sleep acts out.
//!
//! **Asleep,** a mind takes part in nothing but time: it neither sees nor is seen, starts no chat
//! and is chatted with by nobody, catches no mood, witnesses and hears nothing; its drives and
//! moods go on fading. On a map it walks up to its house, or, with no home, to the middle of
//! its usual place's open ground, and is asleep once there. Asleep at home it counts as indoors.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_core::math::exp;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::Res;

use crate::affordances::{AffordanceId, Affordances};
use crate::data::{Report, join, number};
use crate::day::Day;
use crate::decisions::{Doing, Intent};
use crate::feelings::GameTime;
use crate::geography::RegionId;
use crate::habits::Habits;
use crate::walking::Walking;

/// The `sleep` section of the feelings document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SleepSettings {
    /// How fast pressure builds while awake: its time constant, in game seconds.
    pub build_seconds: f64,
    /// How fast it drains while asleep.
    pub drain_seconds: f64,
    /// The pressure past which a mind wants sleep, with the sun at 0.
    pub sleep_at: f32,
    /// The pressure at which a sleeper wakes, with the sun at 0.
    pub wake_at: f32,
    /// How far the sun moves both marks: up by day, down by night.
    pub light_moves: f32,
    /// The pressure at which a mind still awake falls asleep where it stands.
    pub too_tired: f32,
}

impl SleepSettings {
    /// The pressure `seconds` after it was `pressure`, awake or asleep all that time.
    pub fn after(&self, pressure: f32, seconds: f64, asleep: bool) -> f32 {
        if seconds <= 0.0 || !seconds.is_finite() {
            return pressure;
        }
        if asleep {
            (f64::from(pressure) * exp(-seconds / self.drain_seconds)) as f32
        } else {
            (1.0 - (1.0 - f64::from(pressure)) * exp(-seconds / self.build_seconds)) as f32
        }
    }

    /// The pressure past which a mind wants sleep, with the sun at `sun`.
    pub fn sleep_mark(&self, sun: f32) -> f32 {
        self.sleep_at + self.light_moves * sun
    }

    /// The pressure at which a sleeper wakes, with the sun at `sun`.
    pub fn wake_mark(&self, sun: f32) -> f32 {
        self.wake_at + self.light_moves * sun
    }

    /// How sleepy a mind is: 0 short of the mark, rising to 1 at `too_tired`.
    pub fn sleepiness(&self, pressure: f32, sun: f32) -> f32 {
        let mark = self.sleep_mark(sun);
        if pressure < mark {
            return 0.0;
        }
        ((pressure - mark) / (self.too_tired - mark).max(1.0e-6)).clamp(0.0, 1.0)
    }
}

/// Reads the feelings document's `sleep` section, reporting every problem in it.
pub(crate) fn read_sleep(report: &mut Report, value: &Json) -> Option<SleepSettings> {
    let written = report.object("sleep", value)?;
    report.keys(
        "sleep",
        written,
        &[
            "build_seconds",
            "drain_seconds",
            "sleep_at",
            "wake_at",
            "light_moves",
            "too_tired",
        ],
    );
    let mut read = |key: &str, within: &dyn Fn(f64) -> bool, what: &str| -> Option<f64> {
        let value = report.required("sleep", written, key)?;
        let given = number(value).filter(|&given| given.is_finite() && within(given));
        if given.is_none() {
            report.error(
                join("sleep", key),
                format!("has to be {what}, and is {}", value.to_text()),
            );
        }
        given
    };
    let build_seconds = read("build_seconds", &|s| s > 0.0, "a number above 0");
    let drain_seconds = read("drain_seconds", &|s| s > 0.0, "a number above 0");
    let sleep_at = read(
        "sleep_at",
        &|p| p > 0.0 && p < 1.0,
        "more than 0 and less than 1",
    );
    let wake_at = read(
        "wake_at",
        &|p| (0.0..1.0).contains(&p),
        "0 or more and less than 1",
    );
    let light_moves = read("light_moves", &|m| m >= 0.0, "a number, 0 or more");
    let too_tired = read(
        "too_tired",
        &|p| p > 0.0 && p < 1.0,
        "more than 0 and less than 1",
    );
    let (build_seconds, drain_seconds, sleep_at, wake_at, light_moves, too_tired) = (
        build_seconds?,
        drain_seconds?,
        sleep_at? as f32,
        wake_at? as f32,
        light_moves? as f32,
        too_tired? as f32,
    );
    // The marks keep their order whatever the light: waking below sleeping, and too tired
    // above sleeping.
    if wake_at + light_moves >= sleep_at - light_moves {
        report.error(
            "sleep.wake_at",
            "has to stay below sleep_at whatever the light: wake_at + light_moves has to be \
             less than sleep_at - light_moves",
        );
        return None;
    }
    if too_tired <= sleep_at + light_moves {
        report.error(
            "sleep.too_tired",
            "has to be above sleep_at whatever the light: more than sleep_at + light_moves",
        );
        return None;
    }
    Some(SleepSettings {
        build_seconds,
        drain_seconds,
        sleep_at,
        wake_at,
        light_moves,
        too_tired,
    })
}

/// A mind's sleep: its pressure as of a game time, and whether it is asleep. A component, which
/// every mind has where the feelings document has a `sleep` section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sleep {
    pressure: f32,
    at: f64,
    asleep: bool,
    /// Where it sleeps out, having no home: the place it was usually found in at the start.
    out_at: Option<RegionId>,
    /// Whether it fell asleep where it stood, too tired to get to its bed.
    dropped: bool,
    /// Its own rates, as its trait has them (routines build 5): how many times faster than the
    /// settings' its pressure builds and drains, and how far its marks' sun runs late, in game
    /// seconds (before 0 toward morning).
    build_factor: f32,
    drain_factor: f32,
    lean_seconds: f64,
    /// Whether something has roused it since `sleep` last ran (routines build 5, waking).
    roused: bool,
}

impl Component for Sleep {}

impl Sleep {
    /// A mind awake at `pressure` at game time 0, sleeping out at `out_at` if it has no home.
    pub fn new(pressure: f32, out_at: Option<RegionId>) -> Sleep {
        Sleep {
            pressure,
            at: 0.0,
            asleep: false,
            out_at,
            dropped: false,
            build_factor: 1.0,
            drain_factor: 1.0,
            lean_seconds: 0.0,
            roused: false,
        }
    }

    /// Its pressure as last settled.
    pub fn pressure(&self) -> f32 {
        self.pressure
    }

    /// Its pressure at game time `now`.
    pub fn pressure_at(&self, now: f64, settings: &SleepSettings) -> f32 {
        let factor = if self.asleep {
            self.drain_factor
        } else {
            self.build_factor
        };
        settings.after(
            self.pressure,
            (now - self.at) * f64::from(factor),
            self.asleep,
        )
    }

    /// Its pressure `seconds` on from where it was last settled, as it is now, awake or asleep.
    pub fn pressure_after(&self, seconds: f64, settings: &SleepSettings) -> f32 {
        self.pressure_at(self.at + seconds, settings)
    }

    /// The same sleep with its trait's rates (routines build 5; decided Nov 18): multipliers
    /// `build`, `drain` and `lateness`, each from ½ to 2, give a build-up factor of
    /// 1.3^(log₂ build), a drain factor of 1.4^(log₂ drain), and a lean of 2.5 game-day hours ×
    /// log₂ lateness, on a game-day of `day_seconds`.
    pub fn tempered(self, build: f32, drain: f32, lateness: f32, day_seconds: f64) -> Sleep {
        let log2 = |multiplier: f32| engine_core::math::log2(f64::from(multiplier.max(1.0e-6)));
        Sleep {
            build_factor: engine_core::math::pow(1.3, log2(build)) as f32,
            drain_factor: engine_core::math::pow(1.4, log2(drain)) as f32,
            lean_seconds: 2.5 / 24.0 * day_seconds * log2(lateness),
            ..self
        }
    }

    /// The same sleep leaning `seconds` further toward evening (before 0 toward morning), as
    /// age leans it.
    pub fn leaning_by(self, seconds: f64) -> Sleep {
        Sleep {
            lean_seconds: self.lean_seconds + seconds,
            ..self
        }
    }

    /// Rouses it, if it is asleep: it wakes the next time [`sleep`] runs (routines build 5;
    /// decided Nov 15, "Loud things wake those who hear them"). Hearing and witnessing an event
    /// that wakes rouse a sleeper; a game may too.
    pub fn rouse(&mut self) {
        if self.asleep {
            self.roused = true;
        }
    }

    /// How many times faster than the settings' its pressure builds while awake.
    pub fn build_factor(&self) -> f32 {
        self.build_factor
    }

    /// How many times faster than the settings' its pressure drains while asleep.
    pub fn drain_factor(&self) -> f32 {
        self.drain_factor
    }

    /// How far its marks' sun runs late, in game seconds; before 0, early.
    pub fn lean_seconds(&self) -> f64 {
        self.lean_seconds
    }

    /// Whether it is asleep.
    pub fn asleep(&self) -> bool {
        self.asleep
    }

    /// Where it sleeps out, if it has no home.
    pub fn out_at(&self) -> Option<RegionId> {
        self.out_at
    }

    /// Whether it fell asleep where it stood.
    pub fn dropped(&self) -> bool {
        self.dropped
    }

    fn settle(&mut self, now: f64, settings: &SleepSettings) {
        if now.is_finite() && now > self.at {
            self.pressure = self.pressure_at(now, settings);
            self.at = now;
        }
    }
}

/// What sleep goes by: the feelings document's `sleep` section, if it has one, and the world's
/// day, if it has one. The [`Affordances`] keep it, read with the documents
/// ([`Affordances::sleep_rules`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SleepRules {
    /// The `sleep` section.
    pub settings: Option<SleepSettings>,
    /// The day, for the sun.
    pub day: Option<Day>,
}

impl SleepRules {
    /// The sun at game time `now`: 0 in a world with no day.
    pub fn sun(&self, now: f64) -> f32 {
        self.day.map_or(0.0, |day| day.at(now).sun)
    }
}

/// Whether what a mind is doing is sleeping, or walking to its bed to sleep.
pub fn in_bed(intent: &Intent, affordances: &Affordances) -> bool {
    matches!(intent.doing(), Doing::Acting { affordance, .. }
        if affordances.get(affordance).is_some_and(|act| act.sleep.is_some()))
}

/// Settles every mind's pressure to now, puts it to sleep once it is at its bed, wakes it at
/// the waking mark, and puts one still awake at `too_tired` to sleep where it stands.
///
/// A game adds it to a step phase, in the decisions set, after `walk` and `finish_on_time` and
/// before the census is taken. It may be given tick rates. It needs the [`GameTime`] and
/// [`Affordances`] resources, and does nothing where the affordances' [`SleepRules`] have no
/// settings.
pub fn sleep(
    time: Res<GameTime>,
    affordances: Res<Affordances>,
    mut minds: Query<(
        Entity,
        &mut Sleep,
        &mut Intent,
        Option<&Walking>,
        Option<&Habits>,
    )>,
) {
    let rules = *affordances.sleep_rules();
    let Some(settings) = rules.settings else {
        return;
    };
    let now = time.seconds;
    if !now.is_finite() {
        return;
    }
    let bed: Option<AffordanceId> = affordances.sleep_act();
    // The act of sleeping as habits count it (routines build 7).
    let sleeping = bed
        .and_then(|bed| affordances.get(bed))
        .map(|act| act.counted_as);
    minds.for_each(|(entity, sleep, intent, walking, habits)| {
        sleep.settle(now, &settings);
        // One with no home sleeps out at its favourite spot, where it has slept most ("Where it
        // has slept most", routines build 7); until it has one, at its usual place.
        if sleep.out_at.is_some()
            && let Some(favourite) = sleeping
                .zip(habits)
                .and_then(|(act, habits)| habits.favourite_place(act))
        {
            sleep.out_at = Some(favourite);
        }
        // Its marks follow the sun as its lean has it (routines build 5).
        let sun = rules.sun(now - sleep.lean_seconds);
        let in_bed = in_bed(intent, &affordances) && intent.outcome().is_none();
        // At its bed: no way left to walk to it.
        let there = in_bed && walking.is_none_or(|walking| walking.way().is_empty());
        let roused = std::mem::take(&mut sleep.roused);
        if sleep.asleep {
            if roused {
                // Woken by something heard or seen: up, whatever its pressure.
                intent.report(crate::decisions::Outcome::Done);
                sleep.asleep = false;
                sleep.dropped = false;
            } else if !in_bed {
                // Woken, or its sleep ended some other way.
                sleep.asleep = false;
                sleep.dropped = false;
            } else if sleep.pressure <= settings.wake_mark(sun) {
                intent.report(crate::decisions::Outcome::Done);
                sleep.asleep = false;
                sleep.dropped = false;
            }
            return;
        }
        if there {
            sleep.asleep = true;
            return;
        }
        if sleep.pressure >= settings.too_tired
            && let Some(bed) = bed
        {
            intent.start(Doing::Acting {
                affordance: bed,
                target: entity,
                since: now,
            });
            sleep.asleep = true;
            sleep.dropped = true;
        }
    });
}
