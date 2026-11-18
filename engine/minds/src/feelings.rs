//! The feelings part: drives, moods and traits, and how drives and moods fade.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds data, step 3" and "Living Minds feelings, step
//! 4"):
//! - **Three components:** [`Drives`], [`Moods`] and [`Traits`], so a game can give an NPC moods
//!   and traits without drives. Together they are the spec's 128 bytes.
//! - **Every value is from 0 to 1.** A drive is how satisfied it is, a mood how strongly it is
//!   felt, a trait how much of it the NPC has. Drives and moods fade toward 0; traits don't.
//! - **Closed form:** a value after `Δt` seconds is `v × e^(−λΔt)` ([`fade`]), so catching up
//!   after any gap is one step.
//! - **Game time is passed in:** the game writes [`GameTime`] each step, and each NPC's
//!   [`SettledAt`] remembers the game time its feelings were last brought up to date.
//! - **Spawning:** [`newborn`] draws an NPC's traits and starting drives from its class's ranges.
//!
//! The part's set is [`Part::Feelings`](crate::Part::Feelings). Details: `docs/spec/minds.md`.

use engine_core::math;
use engine_ecs::component::Component;
use engine_ecs::query::Query;
use engine_ecs::schedule::Res;

use crate::data::{Fading, FeelingsSchema, MAX_DRIVES, MAX_MOODS, MAX_TRAITS, PersonalityClass};
use crate::entropy::{Entropy, NpcRng, NpcStream};
use crate::pace::Pace;
use crate::senses::Census;
use crate::standing::Standing;

/// A value after `seconds` of fading at `rate_per_second`: the spec's `v × e^(−λΔt)`.
///
/// No time, time running backwards and a rate of zero all leave the value as it is.
pub fn fade(value: f32, rate_per_second: f64, seconds: f64) -> f32 {
    if seconds <= 0.0 || rate_per_second <= 0.0 {
        return value;
    }
    (f64::from(value) * math::exp(-rate_per_second * seconds)) as f32
}

/// The relative change one application of a fade makes: a hundred-thousandth.
///
/// An `f32` near 1 can't hold a change much under a ten-millionth, so a slow value faded a step at
/// a time would never move. Each value instead fades in whole periods of its own, a period being
/// the time it takes to change by this much.
const FADE_STEP: f64 = 1e-5;

/// A value faded from game time `from` to game time `to`, in whole periods of its own grid.
///
/// A value's period is the time its rate takes to change it by a hundred-thousandth, and its grid
/// is the multiples of that period in game time. The fade applied is the number of grid lines
/// crossed between `from` and `to`. So:
/// - settling often costs no accuracy: a slow value waits for its next grid line and then takes a
///   change an `f32` can hold;
/// - settling in pieces crosses the same lines as settling once, so a time skip lands where
///   steady settling does;
/// - a settled value is within one period, a hundred-thousandth of itself, of the closed form.
///
/// No time, time running backwards and a rate of zero all leave the value as it is.
pub fn fade_between(value: f32, rate_per_second: f64, from: f64, to: f64) -> f32 {
    if rate_per_second <= 0.0 || to.partial_cmp(&from) != Some(std::cmp::Ordering::Greater) {
        return value;
    }
    let period = FADE_STEP / rate_per_second;
    let crossed = (to / period).floor() - (from / period).floor();
    if crossed <= 0.0 {
        return value;
    }
    (f64::from(value) * math::exp(-FADE_STEP * crossed)) as f32
}

/// A value kept from 0 to 1. Anything that isn't a number becomes 0.
fn unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

macro_rules! feeling_component {
    ($(#[$doc:meta])* $name:ident, $count:expr) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name {
            values: [f32; $count],
        }

        impl Component for $name {}

        impl $name {
            /// Every slot, in the feelings document's order. Slots the game didn't name are 0.
            pub fn values(&self) -> &[f32; $count] {
                &self.values
            }

            /// One slot's value, from 0 to 1.
            pub fn get(&self, index: usize) -> f32 {
                self.values[index]
            }

            /// Sets one slot, kept from 0 to 1.
            pub fn set(&mut self, index: usize, value: f32) {
                self.values[index] = unit(value);
            }
        }
    };
}

feeling_component!(
    /// How satisfied each of an NPC's drives is: 1 is fully met, and it fades toward 0.
    Drives,
    MAX_DRIVES
);
feeling_component!(
    /// How strongly an NPC feels each mood: 0 is not at all, and it fades toward 0.
    Moods,
    MAX_MOODS
);
feeling_component!(
    /// How much of each trait an NPC has. Traits don't fade.
    Traits,
    MAX_TRAITS
);

macro_rules! fading_component {
    ($name:ident) => {
        impl $name {
            /// Adds to one slot (or takes away, with a negative amount), kept from 0 to 1.
            pub fn add(&mut self, index: usize, amount: f32) {
                self.values[index] = unit(self.values[index] + amount);
            }

            /// Fades every named slot from game time `from` to `to`, each at its own rate times
            /// `pace` (the NPC's own multiplier, 1 for the document's rate) and on its own grid
            /// ([`fade_between`]).
            pub fn settle(&mut self, rates: &[Fading], pace: f32, from: f64, to: f64) {
                let pace = f64::from(pace);
                for (value, fading) in self.values.iter_mut().zip(rates) {
                    // A drive that fades only out of doors is faded by the shelter step alone.
                    if fading.outdoors {
                        continue;
                    }
                    *value = fade_between(*value, fading.rate_per_second * pace, from, to);
                }
            }
        }
    };
}

fading_component!(Drives);
fading_component!(Moods);

/// Fades the drives that fade only out of doors (`"outdoors": true`) from game time `from` to
/// `to`, at `pace`, if the NPC is out in the open; under a roof they hold still (the walkable
/// village, map build 8; decided Nov 16, "All outdoors"). The general settling
/// ([`settle_to`]) never fades them.
pub fn fade_outdoors(
    drives: &mut Drives,
    schema: &FeelingsSchema,
    pace: Pace,
    from: f64,
    to: f64,
    sheltered: bool,
) {
    if sheltered {
        return;
    }
    let rate = f64::from(pace.drives_rate());
    for (value, fading) in drives.values.iter_mut().zip(schema.drives()) {
        if fading.outdoors {
            *value = fade_between(*value, fading.rate_per_second * rate, from, to);
        }
    }
}

/// An NPC as the shelter step sees it: where it stands, its drives, when its feelings were last
/// settled, and its pace.
type Sheltering<'a> = (
    Option<&'a mut Standing>,
    &'a mut Drives,
    &'a SettledAt,
    Option<&'a Pace>,
    // Asleep in its house, it is indoors (routines build 4, "Hidden in its house").
    Option<&'a crate::sleep::Sleep>,
);

/// Marks each mind's standing indoors or not ([`Standing::indoors`]), and fades its out-of-doors
/// drives for the time since its feelings were last settled,
/// unless it stands indoors: on a building's floor, or anywhere on an inside's map
/// ([`crate::standing::Ground::indoors`]). A mind with no standing, as in a world with no map, is
/// out of doors. The game adds it just before `settle_feelings`, which then brings the rest up
/// to the same time; it needs the [`GameTime`], [`FeelingsSchema`] and [`Census`] resources.
pub fn shelter(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    census: Res<Census>,
    mut minds: Query<Sheltering<'_>>,
) {
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    minds.for_each(|(standing, drives, settled, pace, sleep)| {
        let at_home = sleep
            .is_some_and(|sleep| sleep.asleep() && !sleep.dropped() && sleep.out_at().is_none());
        let indoors = standing.is_some_and(|standing| {
            let indoors = census
                .ground_of(standing.map())
                .is_some_and(|ground| ground.indoors(standing.at()));
            standing.set_indoors(indoors);
            indoors
        });
        let sheltered = indoors || at_home;
        let pace = pace.copied().unwrap_or_default();
        fade_outdoors(drives, &schema, pace, settled.0, now, sheltered);
    });
}

/// The game time, in seconds, at which an NPC's drives and moods were last brought up to date.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettledAt(pub f64);

impl Component for SettledAt {}

/// The game's clock, in seconds of game time. A resource the game writes each step; it may run
/// faster or slower than the world's steps, pause, or skip ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameTime {
    /// Seconds of game time since whatever the game calls zero.
    pub seconds: f64,
}

/// Draws one value per range, uniformly from its lowest to its highest. One word is drawn for
/// every range, a single-value range included, so a stream's position never depends on the data.
fn draw<const N: usize>(ranges: &[(f32, f32)], rng: &mut NpcRng<'_>) -> [f32; N] {
    let mut values = [0.0; N];
    for (value, &(low, high)) in values.iter_mut().zip(ranges) {
        *value = (low + (high - low) * rng.unit_f32()).clamp(low, high);
    }
    values
}

impl PersonalityClass {
    /// An NPC's traits, each drawn from this class's range for it.
    pub fn draw_traits(&self, rng: &mut NpcRng<'_>) -> Traits {
        Traits {
            values: draw(&self.traits, rng),
        }
    }

    /// An NPC's starting drives, each drawn from this class's range for it.
    pub fn draw_drives(&self, rng: &mut NpcRng<'_>) -> Drives {
        Drives {
            values: draw(&self.drives, rng),
        }
    }
}

/// What a newly spawned NPC of `class` starts with, as a bundle to spawn: its own stream, traits
/// and starting drives drawn from the class (traits first), no mood felt, and settled at `now`.
pub fn newborn(
    class: &PersonalityClass,
    entropy: &mut Entropy,
    now: f64,
) -> (NpcStream, Traits, Drives, Moods, SettledAt) {
    let mut stream = entropy.new_stream();
    let (traits, drives) = {
        let mut rng = entropy.rng(&mut stream);
        (class.draw_traits(&mut rng), class.draw_drives(&mut rng))
    };
    (stream, traits, drives, Moods::default(), SettledAt(now))
}

/// An NPC as its feelings are settled: when they last were, what it has of them, and its pace.
type Settler<'a> = (
    &'a mut SettledAt,
    Option<&'a mut Drives>,
    Option<&'a mut Moods>,
    Option<&'a Pace>,
);

/// Brings every awake NPC's drives and moods up to the game's time, in one closed-form step each.
///
/// A game adds it to a step phase, in the feelings set:
/// `settle_feelings.in_set(Part::Feelings.set_name())`. It needs the [`GameTime`] and
/// [`FeelingsSchema`] resources. An NPC needs [`SettledAt`] and whichever of [`Drives`] and
/// [`Moods`] it has; one with a [`Pace`] fades at its own. If the clock has gone back, nothing
/// fades and fading restarts from there. A clock that isn't a number changes nothing.
pub fn settle_feelings(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    mut npcs: Query<Settler<'_>>,
) {
    let now = time.seconds;
    npcs.for_each(|(settled, drives, moods, pace)| {
        let pace = pace.copied().unwrap_or_default();
        settle_to(now, &schema, pace, settled, drives, moods);
    });
}

/// Brings one NPC's drives and moods up to game time `now`, at its `pace` ([`Pace::STEADY`] for
/// an NPC with none). Anything that changes a drive or a mood calls this first, so the change
/// isn't faded for time before it happened.
///
/// If the clock has gone back, nothing fades and fading restarts from `now`. A clock that isn't a
/// number changes nothing.
pub fn settle_to(
    now: f64,
    schema: &FeelingsSchema,
    pace: Pace,
    settled: &mut SettledAt,
    drives: Option<&mut Drives>,
    moods: Option<&mut Moods>,
) {
    if now.is_nan() {
        return;
    }
    let from = settled.0;
    if now > from {
        if let Some(drives) = drives {
            drives.settle(schema.drives(), pace.drives_rate(), from, now);
        }
        if let Some(moods) = moods {
            moods.settle(schema.moods(), pace.moods_rate(), from, now);
        }
    }
    settled.0 = now;
}
