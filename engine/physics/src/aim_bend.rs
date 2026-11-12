//! Shot bending for aim assist (track G, M10 steps 5 and 6; `DECISIONS.md`, 2026-11-12, "Track
//! G, M10 aim assist", Q2 and Q5). Every shot flies (M9), so bending is never a hidden hit
//! test: it chooses the launch velocity, and the shot then flies its real arc.
//!
//! The look side, and the choice of target, are `engine_core::aim_assist`. Bending comes before
//! spread: the game takes the bent velocity's direction as the aim for [`crate::aim_axes`] and
//! [`crate::Spread`], so pellets spread round the bent aim.

use engine_core::math::atan2;
use engine_core::vec::{Vec2, Vec3};

use crate::projectile::ProjectileKind;

/// What a shot may be bent toward: a point and how fast it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BendTarget {
    /// Where to aim now: for an animal, its card's anchor plus the height the game sets.
    pub point: Vec3,
    /// World units per second.
    pub velocity: Vec3,
}

impl BendTarget {
    /// A target that doesn't move.
    pub const fn still(point: Vec3) -> Self {
        BendTarget {
            point,
            velocity: Vec3::ZERO,
        }
    }
}

/// A shot after bending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    /// The launch velocity to fly: bent, or exactly the one given.
    pub velocity: Vec3,
    /// Whether it was bent.
    pub bent: bool,
    /// When bent, the flight time at which it meets the target, in seconds.
    pub flight: Option<f64>,
}

fn angle(a: Vec3, b: Vec3) -> f64 {
    atan2(a.cross(b).length(), a.dot(b))
}

/// The launch velocity of speed `speed` from `origin` that meets `target`, and its flight time.
fn solve(
    _kind: &ProjectileKind,
    origin: Vec3,
    speed: f64,
    _wind: Vec2,
    target: &BendTarget,
) -> Option<(Vec3, f64)> {
    let to = target.point - origin;
    let distance = to.length();
    if distance.is_nan() || distance <= 0.0 {
        return None;
    }
    Some((to * (speed / distance), distance / speed))
}

/// Bends a shot of `kind` leaving `origin` at `velocity` toward `target`, in wind `wind` (the
/// firing step's, as the projectile takes it): the launch of the same speed that meets the
/// target, used only if it is within `cone` radians of `velocity`. Otherwise, or with a cone
/// of 0 or less, the shot is unchanged, bit for bit.
///
/// `cone` is the weapon's bend cone already scaled by the class's bending and the player's
/// strength (`engine_core::aim_assist::AssistSettings::bend_cone`).
pub fn bend_shot(
    kind: &ProjectileKind,
    origin: Vec3,
    velocity: Vec3,
    wind: Vec2,
    target: &BendTarget,
    cone: f64,
) -> Bend {
    let unchanged = Bend {
        velocity,
        bent: false,
        flight: None,
    };
    let speed = velocity.length();
    if cone.is_nan() || cone <= 0.0 || speed.is_nan() || speed <= 0.0 || !speed.is_finite() {
        return unchanged;
    }
    match solve(kind, origin, speed, wind, target) {
        Some((launch, flight)) if angle(launch, velocity) <= cone => Bend {
            velocity: launch,
            bent: true,
            flight: Some(flight),
        },
        _ => unchanged,
    }
}
