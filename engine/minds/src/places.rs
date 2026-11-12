//! The place feelings part: how an NPC feels about each region, from fear to comfort.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds place feelings,
//! step 6"):
//! - **One signed 16-bit feeling per region,** 256 of them: −1 is fear, 1 is comfort, 0 neither.
//! - **16,383 stands for 1,** which leaves the top half of the range as headroom.
//! - **Fading is applied when a feeling is read.** Feelings are stored as of a shared moment, the
//!   component's epoch. A 16-bit value faded a little at a time would round back to itself and
//!   never fade.
//! - **A new feeling is stored against the old epoch,** scaled up by the fade so far, which is
//!   what the headroom is for. Once the fade so far passes a half, the next write re-bases every
//!   feeling to now, so that happens about once per half-life however often an NPC is touched.
//! - **Cold:** the component lives in a sparse set.
//!
//! The part's set is [`Part::PlaceFeelings`](crate::Part::PlaceFeelings). It has no system:
//! nothing has to run for feelings to fade. Details: `docs/spec/minds.md`.

use engine_core::math;
use engine_ecs::component::{Component, Storage};

use crate::geography::{Geography, MAX_REGIONS, RegionId};

/// The stored number that stands for a feeling of 1.
const ONE: f32 = 16_383.0;

/// Once the fade since the epoch is under this, the next write re-bases. A new feeling is scaled
/// up by one over the fade, so this keeps it within twice [`ONE`], which an `i16` holds.
const REBASE_UNDER: f64 = 0.5;

/// A game time with the rate place feelings fade at. Get one from [`Geography::at`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceTime {
    /// Seconds of game time.
    pub now: f64,
    /// The rate every place feeling fades at: the spec's λ, per second of game time.
    pub rate_per_second: f64,
}

impl Geography {
    /// Game time `now`, with this geography's fade rate, for reading and changing place feelings.
    pub fn at(&self, now: f64) -> PlaceTime {
        PlaceTime {
            now,
            rate_per_second: self.feeling_rate_per_second(),
        }
    }
}

/// A feeling kept from −1 to 1. Anything that isn't a number becomes 0.
fn signed_unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(-1.0, 1.0)
    }
}

/// How an NPC feels about each of up to 256 regions. 536 bytes: 528, and the NPC's own pace
/// (`DECISIONS.md`, "Living Minds, each NPC's pace").
///
/// A component, in a sparse set. Reading a feeling needs the game time, since that is when the
/// fade is applied.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceFeelings {
    /// Each region's feeling as of `epoch`, with [`ONE`] standing for 1.
    stored: [i16; MAX_REGIONS],
    /// The game time the stored feelings are as of.
    epoch: f64,
    /// The game time a feeling was last written. A clock that reads earlier than this has gone
    /// back, and feelings then read as they were at this time, so nothing grows.
    touched: f64,
    /// The NPC's own multiplier on the rate its feelings fade at: 1 is the document's rate.
    pace: f32,
}

impl Component for PlaceFeelings {
    const STORAGE: Storage = Storage::Sparse;
}

impl Default for PlaceFeelings {
    /// No feeling about anywhere.
    fn default() -> Self {
        PlaceFeelings {
            stored: [0; MAX_REGIONS],
            epoch: 0.0,
            touched: f64::NEG_INFINITY,
            pace: 1.0,
        }
    }
}

impl PlaceFeelings {
    /// The fade from the epoch to game time `time`, at the document's rate times the NPC's pace.
    /// Before the epoch, and at a rate of zero, nothing has faded.
    fn fade_to(&self, time: f64, rate_per_second: f64) -> f64 {
        let rate_per_second = rate_per_second * f64::from(self.pace);
        if rate_per_second > 0.0 && time > self.epoch {
            math::exp(-rate_per_second * (time - self.epoch))
        } else {
            1.0
        }
    }

    /// The time to read feelings at: `now`, unless the clock isn't a number or has gone back past
    /// the last write, when it is the time of that write.
    fn reading_time(&self, now: f64) -> f64 {
        if now.is_nan() || now < self.touched {
            self.touched
        } else {
            now
        }
    }

    /// How the NPC feels about `region` at `at`: from −1, fear, to 1, comfort.
    pub fn feeling(&self, region: RegionId, at: PlaceTime) -> f32 {
        let fade = self.fade_to(self.reading_time(at.now), at.rate_per_second);
        let as_of_epoch = f64::from(self.stored[usize::from(region.0)]) / f64::from(ONE);
        ((as_of_epoch * fade) as f32).clamp(-1.0, 1.0)
    }

    /// Adds to how the NPC feels about `region` (a negative amount is fear), kept from −1 to 1.
    pub fn feel(&mut self, region: RegionId, amount: f32, at: PlaceTime) {
        let felt = self.feeling(region, at);
        self.set(region, felt + amount, at);
    }

    /// Sets how the NPC feels about `region`, kept from −1 to 1.
    pub fn set(&mut self, region: RegionId, feeling: f32, at: PlaceTime) {
        if at.now < self.touched {
            // The clock has gone back. What was felt at the last write now holds at `now`, and
            // fading restarts from there.
            let fade = self.fade_to(self.touched, at.rate_per_second);
            self.rebase(fade, at.now);
            self.touched = at.now;
        }
        let now = self.reading_time(at.now);
        let mut fade = self.fade_to(now, at.rate_per_second);
        if fade < REBASE_UNDER {
            self.rebase(fade, now);
            fade = 1.0;
        }
        let as_of_epoch = f64::from(signed_unit(feeling)) / fade * f64::from(ONE);
        self.stored[usize::from(region.0)] = as_of_epoch.round().clamp(-32_767.0, 32_767.0) as i16;
        self.touched = now;
    }

    /// The NPC's own multiplier on the rate its feelings fade at. 1 unless it was set.
    pub fn pace(&self) -> f32 {
        self.pace
    }

    /// Changes the multiplier on the rate these feelings fade at: 1 is the document's rate, 0.5
    /// half as fast, 0 never. Below 0 is taken as 0, and what isn't a finite number as 1.
    ///
    /// What has faded up to `at` at the old pace stays faded; only the time after fades at the
    /// new one. A game calls [`set_pace`](crate::pace::set_pace), which does this for an NPC's
    /// every part.
    pub fn set_pace(&mut self, pace: f32, at: PlaceTime) {
        let now = self.reading_time(at.now);
        // At or before the epoch nothing has faded, so there is nothing to keep.
        if now.is_finite() && now > self.epoch {
            let fade = self.fade_to(now, at.rate_per_second);
            self.rebase(fade, now);
        }
        self.pace = crate::pace::multiplier(pace);
    }

    /// Applies `fade` to every stored feeling and makes `now` the epoch.
    fn rebase(&mut self, fade: f64, now: f64) {
        for stored in &mut self.stored {
            *stored = (f64::from(*stored) * fade)
                .round()
                .clamp(-f64::from(ONE), f64::from(ONE)) as i16;
        }
        self.epoch = now;
    }
}

/// The region an NPC is in. A component the game keeps up to date; gossip, and later perception
/// and decisions, read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Whereabouts(pub RegionId);

impl Component for Whereabouts {}
