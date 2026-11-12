//! Shot bending for aim assist (track G, M10 steps 5 and 6; `DECISIONS.md`, 2026-11-12, "Track
//! G, M10 aim assist", Q2 and Q5). Every shot flies (M9), so bending is never a hidden hit
//! test: it chooses the launch velocity, and the shot then flies its real arc.
//!
//! The look side, and the choice of target, are `engine_core::aim_assist`. Bending comes before
//! spread: the game takes the bent velocity's direction as the aim for [`crate::aim_axes`] and
//! [`crate::Spread`], so pellets spread round the bent aim.

use engine_core::math::atan2;
use engine_core::vec::{Vec2, Vec3};

use crate::hurt::HurtCard;
use crate::projectile::ProjectileKind;
use crate::trajectory::Trajectory;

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

/// How many even samples of the flight time the solve scans for the low arc.
pub const SOLVE_SAMPLES: u32 = 64;
/// How many halvings the solve then makes of the sample interval holding the low arc.
pub const SOLVE_HALVINGS: u32 = 60;
/// The longest flight the solve looks at, in multiples of the time the straight distance takes
/// at the launch speed.
pub const SOLVE_REACH: f64 = 4.0;

/// The launch velocity of speed `speed` from `origin` that meets `target`, and its flight time:
/// the low arc (the shortest flight), or none if no flight up to [`SOLVE_REACH`] times the
/// straight time meets it.
///
/// M9's closed form is linear in the launch velocity (`trajectory.rs`): for a flight time `t`,
/// `p(t) = origin + v0 s(t) + q(t)`, where `s(t) = t phi1(mu t)` is where a unit launch with no
/// pull would be and `q(t)` where a launch at rest is. So the launch that is at the target's
/// point `P(t) = point + velocity t` at `t` is `v0(t) = (P(t) - origin - q(t)) / s(t)`, and the
/// solve is for the one number `t` at which `|v0(t)|` is the launch speed. `|v0|` falls from
/// without bound near `t = 0`, so the low arc is the first sample at which it is at or under the
/// speed, narrowed by halving. Both counts are fixed, never "until close enough", so the result
/// replays. `s` and `q` come from [`Trajectory`] itself, so the solve and the flight agree.
fn solve(
    kind: &ProjectileKind,
    origin: Vec3,
    speed: f64,
    wind: Vec2,
    target: &BendTarget,
) -> Option<(Vec3, f64)> {
    let distance = (target.point - origin).length();
    if distance.is_nan() || distance <= 0.0 || !distance.is_finite() {
        return None;
    }
    let air = Vec3::from_plane(wind, 0.0);
    let rest = Trajectory::with_drag(origin, Vec3::ZERO, kind.gravity, kind.drag, air);
    let unit = Trajectory::with_drag(
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::ZERO,
        kind.drag,
        Vec3::ZERO,
    );
    let launch = |t: f64| {
        let wanted = target.point + target.velocity * t;
        (wanted - rest.position(t)) / unit.position(t).x
    };
    // Below zero means the launch at `t` is slower than the speed: the arc reaches by then.
    let short = |t: f64| launch(t).length_squared() - speed * speed;

    let end = SOLVE_REACH * distance / speed;
    let step = end / f64::from(SOLVE_SAMPLES);
    let mut low = 0.0;
    let mut high = None;
    for k in 1..=SOLVE_SAMPLES {
        let t = step * f64::from(k);
        if short(t) <= 0.0 {
            high = Some(t);
            break;
        }
        low = t;
    }
    let mut high = high?;
    for _ in 0..SOLVE_HALVINGS {
        let middle = 0.5 * (low + high);
        if short(middle) <= 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    let velocity = launch(high);
    let finite = velocity.x.is_finite() && velocity.y.is_finite() && velocity.z.is_finite();
    finite.then_some((velocity, high))
}

/// A card's velocity over its step, `(anchor - previous) / dt`, for leading a moving target
/// (M10-Q8). No time gives none.
pub fn card_velocity(card: &HurtCard, dt: f64) -> Vec3 {
    if dt > 0.0 && dt.is_finite() {
        (card.anchor - card.previous) / dt
    } else {
        Vec3::ZERO
    }
}

/// Bends a shot of `kind` leaving `origin` at `velocity` toward `target`, in wind `wind` (the
/// firing step's, as the projectile takes it): the launch of the same speed whose arc meets
/// the target, allowing for drop, drag, that wind held steady and the target's motion (Q5),
/// always the low arc, used only if it is within `cone` radians of `velocity`. Otherwise (out
/// of reach, outside the cone, or a cone of 0 or less) the shot is unchanged, bit for bit. A
/// wind shift during the flight can still make it miss, as decided.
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
