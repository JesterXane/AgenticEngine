//! Shot spread (track G, M9 step 5; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9
//! and M13": spread as a table or disc with an optional centre pellet, from `hash3`).
//!
//! A [`Spread`] is a setting the game owns. Each pellet gets an offset in a unit disc, either
//! from a fixed table or hashed from `(shot, pellet, seed)`, so there is no random-number state
//! and the same shot always throws the same pattern. The offset is scaled by the cone's radius
//! and added to the aim across and up, and the sum is normalised: no trigonometry goes into a
//! direction.

use std::f64::consts::TAU;

use engine_core::hash::{hash3, to_unit_f64};
use engine_core::math;
use engine_core::vec::{Vec2, Vec3};

#[derive(Clone, Debug, PartialEq)]
enum Pattern {
    Table(Vec<Vec2>),
    Disc { pellets: u32, exponent: f64 },
}

/// How one kind of shot scatters.
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    pattern: Pattern,
    radius: f64,
    centre_pellet: bool,
}

fn check_radius(radius: f64) {
    assert!(
        radius >= 0.0 && radius.is_finite(),
        "a spread's radius must be zero or more, and finite: {radius}"
    );
}

impl Spread {
    /// A fixed pattern: one pellet per offset, each in units of the cone's radius (so an
    /// offset of length 1 is on the cone's edge). `radius` is the cone's radius at distance 1
    /// from the muzzle, the tangent of its half angle. Panics if `radius` is negative or not
    /// finite.
    pub fn table(offsets: Vec<Vec2>, radius: f64) -> Self {
        check_radius(radius);
        Spread {
            pattern: Pattern::Table(offsets),
            radius,
            centre_pellet: false,
        }
    }

    /// `pellets` hashed offsets over the unit disc: the angle is even, and the distance from
    /// the centre is `u^exponent` for an even `u` in `[0, 1)`. An exponent of 0.5 fills the
    /// disc evenly; a larger one crowds the centre (the share inside a fraction `r` of the
    /// radius is `r^(1 / exponent)`). Panics if `exponent` is not above zero and finite, or
    /// `radius` is negative or not finite.
    pub fn disc(pellets: u32, exponent: f64, radius: f64) -> Self {
        assert!(
            exponent > 0.0 && exponent.is_finite(),
            "a disc's exponent must be above zero, and finite: {exponent}"
        );
        check_radius(radius);
        Spread {
            pattern: Pattern::Disc { pellets, exponent },
            radius,
            centre_pellet: false,
        }
    }

    /// The same spread with pellet 0 sent straight down the aim. A table gains a pellet (its
    /// offsets become pellets 1 onward); a disc keeps its count.
    pub fn with_centre_pellet(mut self) -> Self {
        self.centre_pellet = true;
        self
    }

    /// The cone's radius at distance 1.
    pub fn radius(&self) -> f64 {
        self.radius
    }

    /// How many pellets one shot throws.
    pub fn pellets(&self) -> u32 {
        match &self.pattern {
            Pattern::Table(offsets) => offsets.len() as u32 + u32::from(self.centre_pellet),
            Pattern::Disc { pellets, .. } => *pellets,
        }
    }

    /// One pellet's offset from the aim, in units of the cone's radius: x across, y up. The
    /// game numbers its shots and passes its seed. Panics if `pellet` is not below
    /// [`Spread::pellets`].
    pub fn offset(&self, shot: u32, pellet: u32, seed: u64) -> Vec2 {
        assert!(
            pellet < self.pellets(),
            "pellet {pellet} of a shot of {}",
            self.pellets()
        );
        if self.centre_pellet && pellet == 0 {
            return Vec2::ZERO;
        }
        match &self.pattern {
            Pattern::Table(offsets) => offsets[(pellet - u32::from(self.centre_pellet)) as usize],
            Pattern::Disc { exponent, .. } => {
                let distance = math::pow(to_unit_f64(hash3(shot, pellet, 0, seed)), *exponent);
                let angle = TAU * to_unit_f64(hash3(shot, pellet, 1, seed));
                Vec2::new(distance * math::cos(angle), distance * math::sin(angle))
            }
        }
    }

    /// One pellet's direction, a unit vector: `forward + right x + up y` for its offset
    /// `(x, y)` scaled by the radius, normalised. `forward`, `right` and `up` are the aim's
    /// unit axes ([`aim_axes`] gives the last two).
    pub fn direction(
        &self,
        forward: Vec3,
        right: Vec3,
        up: Vec3,
        shot: u32,
        pellet: u32,
        seed: u64,
    ) -> Vec3 {
        let offset = self.offset(shot, pellet, seed) * self.radius;
        (forward + right * offset.x + up * offset.y).normalized_or_zero()
    }
}

/// The `(right, up)` axes for an aim along the unit vector `forward`, with z as height: right
/// is level (`forward cross z`, as [`crate::card_right`]) and up is `right cross forward`, so
/// it tips backward as the aim rises. Aiming straight up or down has no level right; +x is
/// used.
pub fn aim_axes(forward: Vec3) -> (Vec3, Vec3) {
    let level = Vec3::new(forward.y, -forward.x, 0.0).normalized_or_zero();
    let right = if level == Vec3::ZERO {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        level
    };
    (right, right.cross(forward))
}
