//! Habits kept (Living Minds routines build 6; `DECISIONS.md`, Nov 18, "routines build 6, habits
//! kept"; research and proposal in `docs/design/minds-routines.md`, [H1], [H7], [H8]).
//!
//! The feelings document may have a `habits` section:
//!
//! ```json
//! "habits": { "gain": 0.15, "fade": 0.1, "kept": 16 }
//! ```
//!
//! - **A habit** is an act done with one thing in one part of the day ("Act, thing, part of day"):
//!   eating at the bakery in the evening is one habit, eating at the grocer another. The act is
//!   the affordance it is counted as.
//! - **The day's parts** ("Four") are read from where the sun stands, so they stretch and shrink
//!   with the seasons ([`day_part`]).
//! - **How fast** ("About 18 game-days"): each time a habit's part of the day comes round (an
//!   occasion), doing it strengthens the habit by `gain` of what is left, and not doing it weakens
//!   it by `fade` of itself. Done several times in one occasion counts once.
//! - **How many** ("Sixteen"): a mind keeps up to `kept`; forming a new one past that forgets the
//!   weakest of those that have counted; one formed in this part of the day is not forgotten
//!   before its part closes ("New ones count first"). Doors form no habits ("No habits of doors").
//!
//! [`act`](crate::decisions::act) notes each act done in the mind's [`Habits`]; [`keep_habits`]
//! closes each part of the day as it passes. Nothing chooses by habit yet: that is build 7.
//!
//! Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::Res;

use crate::affordances::{AffordanceId, Affordances};
use crate::data::{FeelingsSchema, Report, join, number};
use crate::day::Daylight;
use crate::feelings::GameTime;
use crate::geography::RegionId;

/// The `habits` section of the feelings document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HabitSettings {
    /// The share of what is left that an occasion of doing it adds.
    pub gain: f32,
    /// The share of itself that an occasion of not doing it takes away.
    pub fade: f32,
    /// How many habits a mind keeps.
    pub kept: usize,
    /// How hard a habit pulls (routines build 7, "0.5"): its strength times this is added to
    /// that act's score with that thing in that part of the day, and to a trip's hope. 0 if the
    /// section leaves it out.
    pub pull: f32,
}

/// Reads the feelings document's `habits` section, reporting every problem in it.
pub(crate) fn read_habits(report: &mut Report, value: &Json) -> Option<HabitSettings> {
    let written = report.object("habits", value)?;
    report.keys("habits", written, &["gain", "fade", "kept", "pull"]);
    let mut share = |key: &str| -> Option<f32> {
        let value = report.required("habits", written, key)?;
        let given =
            number(value).filter(|given| given.is_finite() && *given > 0.0 && *given <= 1.0);
        if given.is_none() {
            report.error(
                join("habits", key),
                format!(
                    "has to be more than 0 and at most 1, and is {}",
                    value.to_text()
                ),
            );
        }
        given.map(|given| given as f32)
    };
    let (gain, fade) = (share("gain"), share("fade"));
    let kept = report
        .required("habits", written, "kept")
        .and_then(|value| {
            let given = number(value)
                .filter(|given| given.fract() == 0.0 && (1.0..=64.0).contains(given))
                .map(|given| given as usize);
            if given.is_none() {
                report.error(
                    "habits.kept",
                    format!(
                        "has to be a whole number from 1 to 64, and is {}",
                        value.to_text()
                    ),
                );
            }
            given
        });
    let pull = match crate::data::member(written, "pull") {
        None => Some(0.0),
        Some(value) => {
            let given = number(value).filter(|given| given.is_finite() && *given >= 0.0);
            if given.is_none() {
                report.error(
                    "habits.pull",
                    format!("has to be a number, 0 or more, and is {}", value.to_text()),
                );
            }
            given.map(|given| given as f32)
        }
    };
    Some(HabitSettings {
        gain: gain?,
        fade: fade?,
        kept: kept?,
        pull: pull?,
    })
}

/// A part of the day, read from where the sun stands ("Four").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DayPart {
    /// The sun up and rising: dawn to noon.
    Morning,
    /// The sun up and falling: noon to dusk.
    Afternoon,
    /// The first half of the dark: dusk to midnight.
    Evening,
    /// The second half of the dark: midnight to dawn.
    Night,
}

impl DayPart {
    /// Its name, for a mind's panel.
    pub fn name(self) -> &'static str {
        match self {
            DayPart::Morning => "morning",
            DayPart::Afternoon => "afternoon",
            DayPart::Evening => "evening",
            DayPart::Night => "night",
        }
    }
}

/// The part of the day the light is in. Noon is at a quarter of the day and midnight at three
/// quarters, whatever the season ([`Daylight::phase`]); the sun is up while it stands above 0.
pub fn day_part(light: &Daylight) -> DayPart {
    // Between midnight and noon the sun is rising; between noon and midnight, falling.
    let rising = light.phase < 0.25 || light.phase >= 0.75;
    match (light.sun > 0.0, rising) {
        (true, true) => DayPart::Morning,
        (true, false) => DayPart::Afternoon,
        (false, false) => DayPart::Evening,
        (false, true) => DayPart::Night,
    }
}

/// One habit: an act, with what, in which part of the day, and how strong it is, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Habit {
    /// The act, as the affordance it is counted as.
    pub act: AffordanceId,
    /// What it is done with.
    pub with: Entity,
    /// The part of the day.
    pub part: DayPart,
    /// How strong it is.
    pub strength: f32,
    /// Where it was done, for an act done by itself, as sleeping out is (routines build 7): the
    /// place, so a mind with no home keeps a habit of each place it sleeps at.
    pub place: Option<RegionId>,
    /// Whether it was done in this occasion of its part of the day.
    done: bool,
    /// Whether it was formed in this occasion and has not yet counted: then it is not forgotten
    /// ("New ones count first", decided Nov 18).
    fresh: bool,
}

/// A mind's habits. A component, which every mind has where the feelings document has a
/// `habits` section.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Habits {
    list: Vec<Habit>,
    /// The part of the day the mind was last seen in, which closes when the day moves on.
    part: Option<DayPart>,
}

impl Component for Habits {}

impl Habits {
    /// Notes that the act was done with `with` in `part`: the habit is marked done for this
    /// occasion, or formed, forgetting the weakest of those that have counted if the mind keeps as
    /// many as it can (and, if none has, forming nothing).
    pub fn did(&mut self, act: AffordanceId, with: Entity, part: DayPart, rules: &HabitSettings) {
        self.did_at(act, with, part, None, rules);
    }

    /// As [`did`](Habits::did), at a place: for an act done by itself, as sleeping out is.
    pub fn did_at(
        &mut self,
        act: AffordanceId,
        with: Entity,
        part: DayPart,
        place: Option<RegionId>,
        rules: &HabitSettings,
    ) {
        if let Some(habit) = self.list.iter_mut().find(|habit| {
            habit.act == act && habit.with == with && habit.part == part && habit.place == place
        }) {
            habit.done = true;
            return;
        }
        let new = Habit {
            act,
            with,
            part,
            strength: 0.0,
            place,
            done: true,
            fresh: true,
        };
        if self.list.len() < rules.kept {
            self.list.push(new);
            return;
        }
        // The weakest of those that have counted, the first among equals; with none, nothing
        // new is formed.
        if let Some(weakest) = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, habit)| !habit.fresh)
            .min_by(|a, b| a.1.strength.total_cmp(&b.1.strength))
            .map(|(at, _)| at)
        {
            self.list[weakest] = new;
        }
    }

    /// Closes an occasion of `part`: each of its habits done grows, each not done fades.
    pub fn close(&mut self, part: DayPart, rules: &HabitSettings) {
        for habit in self.list.iter_mut().filter(|habit| habit.part == part) {
            if habit.done {
                habit.strength += rules.gain * (1.0 - habit.strength);
            } else {
                habit.strength -= rules.fade * habit.strength;
            }
            habit.done = false;
            habit.fresh = false;
        }
    }

    /// How strong the habit is, 0 if the mind has none such.
    pub fn strength(&self, act: AffordanceId, with: Entity, part: DayPart) -> f32 {
        self.strength_at(act, with, part, None)
    }

    fn strength_at(
        &self,
        act: AffordanceId,
        with: Entity,
        part: DayPart,
        place: Option<RegionId>,
    ) -> f32 {
        self.list
            .iter()
            .find(|habit| {
                habit.act == act && habit.with == with && habit.part == part && habit.place == place
            })
            .map_or(0.0, |habit| habit.strength)
    }

    /// How hard the habit pulls (routines build 7): its strength times the section's `pull`.
    pub fn pull(
        &self,
        act: AffordanceId,
        with: Entity,
        part: DayPart,
        place: Option<RegionId>,
        rules: &HabitSettings,
    ) -> f32 {
        rules.pull * self.strength_at(act, with, part, place)
    }

    /// The place of its strongest habit of `act` done at a place, whatever the part of the day:
    /// for sleeping out, its favourite spot ("Where it has slept most"). Nothing if it has none.
    pub fn favourite_place(&self, act: AffordanceId) -> Option<RegionId> {
        self.list
            .iter()
            .filter(|habit| habit.act == act && habit.place.is_some() && habit.strength > 0.0)
            .max_by(|a, b| a.strength.total_cmp(&b.strength))
            .and_then(|habit| habit.place)
    }

    /// How many habits it keeps.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Whether it keeps none.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Its habits, in the order they were formed.
    pub fn iter(&self) -> impl Iterator<Item = &Habit> {
        self.list.iter()
    }

    /// Moves it on to `part`, closing the part it was in if that has passed.
    fn move_to(&mut self, part: DayPart, rules: &HabitSettings) {
        match self.part {
            Some(was) if was != part => {
                self.close(was, rules);
                self.part = Some(part);
            }
            None => self.part = Some(part),
            _ => {}
        }
    }
}

/// The part of the day at game time `now` in the world the affordances were read with, if it
/// has a day.
pub fn part_at(affordances: &Affordances, now: f64) -> Option<DayPart> {
    affordances
        .sleep_rules()
        .day
        .map(|day| day_part(&day.at(now)))
}

/// Closes each part of the day for every mind as the day moves on from it.
///
/// A game adds it to a step phase, in the decisions set, after `act`, **without tick rates**:
/// every mind is moved on as the light moves. It needs the [`GameTime`], [`FeelingsSchema`] and
/// [`Affordances`] resources, and does nothing in a world with no `habits` section or no day.
pub fn keep_habits(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    affordances: Res<Affordances>,
    mut minds: Query<&mut Habits>,
) {
    let Some(rules) = schema.habits() else {
        return;
    };
    let Some(part) = part_at(&affordances, time.seconds) else {
        return;
    };
    minds.for_each(|habits| habits.move_to(part, &rules));
}
