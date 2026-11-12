//! Hearing (M13-Q5 A): noises are events inside the simulation, apart from audio, which leaves
//! the simulation through an outbox and can't be read back. A noise's intensity falls with the
//! square of the straight-line distance, which is 6.02 dB for each doubling (\[P21\] in the
//! design document: Wikipedia, "Inverse-square law"), and an animal hears it when the intensity
//! reaches its threshold.

use engine_core::math::log10;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

/// A sound animals can hear. The game sends these on a queue (`Events<Noise<K>>`); `K` names
/// who made it: any copyable key the game uses, as with the
/// physics crate's `ActorGrid`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise<K> {
    pub pos: Vec2,
    /// The intensity one world unit from the source, in the game's own scale. Four times the
    /// loudness (6.02 dB more) is heard twice as far.
    pub loudness: f64,
    /// Who made it, so an animal can leave out its own noise and remember the source.
    pub source: K,
}

impl<K> Noise<K> {
    /// The intensity at `at`: the loudness over the squared distance. Within one unit of the
    /// source it is the loudness itself, so it never grows without bound.
    pub fn intensity_at(&self, at: Vec2) -> f64 {
        self.loudness / (at - self.pos).length_squared().max(1.0)
    }
}

impl<K: StateHash> StateHash for Noise<K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.loudness.hash_state(hasher);
        self.source.hash_state(hasher);
    }
}

/// An animal kind's hearing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HearingSettings {
    /// The faintest intensity the animal hears. Not above 0 means deaf.
    pub threshold: f64,
    /// The awareness a noise heard exactly at the threshold adds; a noise heard at `level`
    /// times the threshold adds `level` times this.
    pub gain: f64,
    /// The most noises taken in per check, the loudest first (M13-Q12 A).
    pub max_noises: u32,
}

/// One noise as one animal heard it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard<K> {
    pub source: K,
    /// Where the noise was made.
    pub pos: Vec2,
    /// The intensity at the listener over the listener's threshold: 1 or more.
    pub level: f64,
    /// From the listener to the noise.
    pub distance: f64,
    /// The unit direction from the listener to the noise (zero when they coincide).
    pub direction: Vec2,
    /// The awareness it adds: the settings' `gain` times `level`.
    pub stimulus: f64,
}

impl HearingSettings {
    /// How far away a noise of `loudness` is heard: where its intensity meets the threshold.
    pub fn range(&self, loudness: f64) -> f64 {
        if self.threshold > 0.0 && loudness > 0.0 {
            (loudness / self.threshold).sqrt()
        } else {
            0.0
        }
    }

    /// One noise heard from `at`, or `None` when it is below the threshold there.
    pub fn hear_one<K: Copy>(&self, at: Vec2, noise: &Noise<K>) -> Option<Heard<K>> {
        let level = if self.threshold > 0.0 {
            noise.intensity_at(at) / self.threshold
        } else {
            0.0
        };
        // A NaN level (from a NaN loudness) is not heard either.
        let audible = level >= 1.0;
        let offset = noise.pos - at;
        audible.then_some(Heard {
            source: noise.source,
            pos: noise.pos,
            level,
            distance: offset.length(),
            direction: offset.normalized_or_zero(),
            stimulus: self.gain * level,
        })
    }

    /// Every noise in `noises` heard from `at`, loudest first, with equal levels in the order
    /// given, cut to `max_noises`. Noises whose source is `me` are left out.
    pub fn hear<'a, K: Copy + PartialEq + 'a>(
        &self,
        at: Vec2,
        me: Option<K>,
        noises: impl IntoIterator<Item = &'a Noise<K>>,
    ) -> Vec<Heard<K>> {
        let mut heard: Vec<Heard<K>> = noises
            .into_iter()
            .filter(|n| me != Some(n.source))
            .filter_map(|n| self.hear_one(at, n))
            .collect();
        // A stable sort, so equal levels stay in the order they were sent.
        heard.sort_by(|a, b| b.level.total_cmp(&a.level));
        heard.truncate(self.max_noises as usize);
        heard
    }
}

/// An intensity ratio in decibels: `10 · log10(ratio)`. For tuning and tests; hearing itself
/// compares intensities and uses no logarithm.
pub fn decibels(ratio: f64) -> f64 {
    10.0 * log10(ratio)
}
