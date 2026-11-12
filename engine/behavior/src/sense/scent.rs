//! Scent (M13-Q1; `DECISIONS.md`, "Track G, M13 wind and scent, and M13 as built", Nov 11): an
//! animal smells a source inside a cone pointing downwind from it, longer and narrower in
//! stronger wind. In still air the cone is a short circle all round. A smell tells the animal
//! the source's position, as hearing does, and the game sets a scent factor per source.
//!
//! The wind is a vector, the air's velocity on the plane. The engine's wind helper
//! (`engine_physics::WindSettings`) gives one for any step; a game may pass its own.
//!
//! Scent ignores scenery: nothing here casts a ray.

use core::f64::consts::PI;

use engine_core::math::cos;
use engine_core::vec::Vec2;

/// An animal kind's sense of smell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScentSettings {
    /// How far a scent reaches in still air, in every direction: the short circle.
    pub still_radius: f64,
    /// How much farther downwind the scent reaches for each unit of wind speed, in seconds:
    /// the reach is `still_radius + carry × wind speed`.
    pub carry: f64,
    /// The cone's half-angle at its narrowest, in radians from the downwind direction.
    pub narrow_half_angle: f64,
    /// The wind speed at which the cone is at its narrowest. Below it the half-angle runs in a
    /// straight line from all round (`PI`) in still air down to `narrow_half_angle`. 0 means
    /// any wind at all narrows it fully.
    pub narrow_speed: f64,
    /// Awareness gained per second from a source of factor 1 right at the animal's nose.
    pub rate: f64,
}

/// One source as one animal smells it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smell {
    /// Awareness gained per second while this lasts. Always above 0.
    pub rate: f64,
    /// Where the source is.
    pub pos: Vec2,
    /// From the animal to the source.
    pub distance: f64,
    /// The unit direction from the animal to the source, which is upwind or nearly (zero when
    /// the animal is on the source).
    pub direction: Vec2,
}

impl ScentSettings {
    /// How far downwind a scent reaches in wind of `speed`.
    pub fn reach(&self, speed: f64) -> f64 {
        self.still_radius + self.carry * speed.max(0.0)
    }

    /// The cone's half-angle in wind of `speed`: `PI` (all round) in still air, narrowing to
    /// `narrow_half_angle` at `narrow_speed` and beyond.
    pub fn half_angle(&self, speed: f64) -> f64 {
        let share = if speed > 0.0 {
            if self.narrow_speed > 0.0 {
                (speed / self.narrow_speed).min(1.0)
            } else {
                1.0
            }
        } else {
            0.0
        };
        PI - (PI - self.narrow_half_angle) * share
    }

    /// What an animal at `at` smells of a source at `source` in `wind`, or `None`.
    ///
    /// The source is smelt when the animal is nearer to it than [`ScentSettings::reach`] and
    /// within [`ScentSettings::half_angle`] of straight downwind from it. The strength is
    /// `rate × factor`, fading in a straight line with distance to nothing at the reach.
    /// `factor` is the game's, per source: 1 is a plain scent, less is a masked one, and a
    /// factor that isn't above 0 is never smelt. It changes the strength, not the cone.
    pub fn smell(&self, at: Vec2, source: Vec2, factor: f64, wind: Vec2) -> Option<Smell> {
        let speed = wind.length();
        let reach = self.reach(speed);
        let downwind = at - source;
        let distance = downwind.length();
        if distance.is_nan() || distance >= reach {
            return None;
        }
        // The cosine of the angle between the wind and the way from the source to the animal,
        // compared without dividing. An animal on the source is inside any cone.
        let half_angle = self.half_angle(speed);
        let in_cone = half_angle >= PI
            || distance == 0.0
            || downwind.dot(wind) >= cos(half_angle) * distance * speed;
        if !in_cone {
            return None;
        }
        let rate = self.rate * factor * (1.0 - distance / reach);
        (rate > 0.0).then_some(Smell {
            rate,
            pos: source,
            distance,
            direction: (source - at).normalized_or_zero(),
        })
    }
}
