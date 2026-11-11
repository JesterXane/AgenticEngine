//! Trauma shake (`DECISIONS.md`, "3c step 1, the clocks and shake"), after Squirrel Eiserloh's
//! GDC 2016 talk "Math for Game Programmers: Juicing Your Cameras With Math" (from memory, not
//! confirmed against the talk).
//!
//! - **Trauma:** 0 to 1. Hits add to it ([`Shake::add_trauma`], clamped at 1) and it falls by
//!   `decay` a second, linearly, to 0.
//! - **Amount:** `scale × trauma²`, so small hits barely move the camera and big ones shake it
//!   hard. `scale` is the game's (an accessibility setting: 0 turns shake off).
//! - **Motion:** smooth value noise, one channel each for x, y and the roll, each from its own
//!   seed, `frequency` noise cells a second. The offset is `max_offset × amount × noise` and the
//!   roll `max_roll × amount × noise`, with the noise in -1 to 1.
//! - **Clock:** [`Shake::advance`] takes real seconds, so a hit-stop still shudders.
//! - **Use:** the game adds [`ShakeSample::offset`] to the camera's `offset` and
//!   [`ShakeSample::roll`] to the render view's rotation.
//!
//! Deterministic: the noise is integer hashes ([`crate::hash`]) and a polynomial fade, so the
//! same seed and steps give the same shake on every target.

use crate::hash;
use crate::state_hash::{StateHash, StateHasher};

/// What the game sets. The defaults are my judgment, to be tuned by eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShakeSettings {
    /// The largest offset, in world units, at full trauma and scale 1.
    pub max_offset: (f64, f64),
    /// The largest roll, in radians, at full trauma and scale 1.
    pub max_roll: f64,
    /// Noise cells a second: higher shakes faster.
    pub frequency: f64,
    /// Trauma lost a second.
    pub decay: f64,
    /// The game's overall strength, 0 or more: 0 turns shake off, 1 is as set.
    pub scale: f64,
}

impl Default for ShakeSettings {
    fn default() -> Self {
        ShakeSettings {
            max_offset: (12.0, 12.0),
            max_roll: 0.08,
            frequency: 15.0,
            decay: 1.0,
            scale: 1.0,
        }
    }
}

impl ShakeSettings {
    /// Every field finite and 0 or more.
    pub fn check(&self) -> Result<(), String> {
        let fields = [
            ("max_offset.x", self.max_offset.0),
            ("max_offset.y", self.max_offset.1),
            ("max_roll", self.max_roll),
            ("frequency", self.frequency),
            ("decay", self.decay),
            ("scale", self.scale),
        ];
        for (name, value) in fields {
            if !(value.is_finite() && value >= 0.0) {
                return Err(format!(
                    "shake {name} must be finite and 0 or more, got {value}"
                ));
            }
        }
        Ok(())
    }
}

/// One moment's shake.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShakeSample {
    /// Added to the camera's offset, in world units.
    pub offset: (f64, f64),
    /// Added to the view's rotation, in radians.
    pub roll: f64,
}

impl ShakeSample {
    pub const NONE: ShakeSample = ShakeSample {
        offset: (0.0, 0.0),
        roll: 0.0,
    };
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shake {
    settings: ShakeSettings,
    seed: u64,
    trauma: f64,
    /// Real seconds since the start.
    time: f64,
}

/// The three noise channels' seeds, offset from the shake's own.
const CHANNELS: [u64; 3] = [0x5348_414b_4558, 0x5348_414b_4559, 0x5348_414b_4552];

/// Smooth value noise in -1 to 1: hashed values at whole `t`, joined by the quintic fade
/// `6t⁵ − 15t⁴ + 10t³` (Perlin, "Improving Noise", 2002), so it is smooth to the second
/// derivative and exactly the cell's value at each whole `t`.
pub fn value_noise(t: f64, seed: u64) -> f64 {
    let cell = t.floor();
    let f = t - cell;
    let i = cell as i64 as u64;
    let at = |k: u64| hash::to_unit_f64(hash::hash1(k, seed)) * 2.0 - 1.0;
    let (a, b) = (at(i), at(i.wrapping_add(1)));
    let fade = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    a + (b - a) * fade
}

impl Shake {
    /// No trauma, at time 0. Panics if the settings fail [`ShakeSettings::check`].
    pub fn new(settings: ShakeSettings, seed: u64) -> Self {
        if let Err(e) = settings.check() {
            panic!("{e}");
        }
        Shake {
            settings,
            seed,
            trauma: 0.0,
            time: 0.0,
        }
    }

    pub fn settings(&self) -> &ShakeSettings {
        &self.settings
    }

    /// Replaces the settings (the game's strength slider, say). Panics if they fail the check.
    pub fn set_settings(&mut self, settings: ShakeSettings) {
        if let Err(e) = settings.check() {
            panic!("{e}");
        }
        self.settings = settings;
    }

    pub fn trauma(&self) -> f64 {
        self.trauma
    }

    /// Adds `amount` (finite, 0 or more) of trauma, clamped at 1.
    pub fn add_trauma(&mut self, amount: f64) {
        assert!(
            amount.is_finite() && amount >= 0.0,
            "trauma added must be finite and 0 or more, got {amount}"
        );
        self.trauma = (self.trauma + amount).min(1.0);
    }

    /// Moves on by `real_dt` real seconds (finite, 0 or more): the noise moves on and trauma
    /// decays.
    pub fn advance(&mut self, real_dt: f64) {
        assert!(
            real_dt.is_finite() && real_dt >= 0.0,
            "a step must be finite and 0 or more, got {real_dt}"
        );
        self.time += real_dt;
        self.trauma = (self.trauma - self.settings.decay * real_dt).max(0.0);
    }

    /// `scale × trauma²`.
    pub fn amount(&self) -> f64 {
        self.settings.scale * self.trauma * self.trauma
    }

    /// The shake now.
    pub fn sample(&self) -> ShakeSample {
        let amount = self.amount();
        if amount == 0.0 {
            return ShakeSample::NONE;
        }
        let t = self.time * self.settings.frequency;
        let noise = |c: usize| value_noise(t, self.seed ^ CHANNELS[c]);
        ShakeSample {
            offset: (
                self.settings.max_offset.0 * amount * noise(0),
                self.settings.max_offset.1 * amount * noise(1),
            ),
            roll: self.settings.max_roll * amount * noise(2),
        }
    }
}

impl StateHash for Shake {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let s = &self.settings;
        for v in [
            s.max_offset.0,
            s.max_offset.1,
            s.max_roll,
            s.frequency,
            s.decay,
            s.scale,
        ] {
            v.hash_state(hasher);
        }
        self.seed.hash_state(hasher);
        self.trauma.hash_state(hasher);
        self.time.hash_state(hasher);
    }
}
