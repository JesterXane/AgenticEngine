//! Local avoidance of moving neighbours (M13-Q8 A): Reynolds' unaligned collision avoidance,
//! used with separation ([`flock`](super::flock)) ahead of path following in the budget. ORCA
//! stays a later option if renders show walkers jostling (M13-Q8 C).
//!
//! \[P2\] in the design document (Craig Reynolds, "Steering Behaviors For Autonomous
//! Characters", <https://www.red3d.com/cwr/steer/gdc99/>) describes the behaviour: the character
//! "determines (based on current velocities) when and where the two will make their nearest
//! approach"; if that is a collision, "it will steer laterally to turn away from the potential
//! collision" and "also accelerate forward or decelerate backwards" to reach the place before
//! or after the other.

use engine_core::vec::Vec2;

use super::flock::Neighbor;
use super::vehicle::Vehicle;

/// Unaligned collision avoidance (\[P2\]) for a vehicle at `pos` against `others` (from
/// [`nearest`](super::nearest)).
///
/// For each neighbour, the time of nearest approach is worked out from the two velocities as
/// they are now. A neighbour is a threat when that time is ahead, within `seconds`, and the two
/// would then be closer than `clearance` (their two radii and any margin). The soonest threat
/// is steered away from, as hard as `swerve` says, in the direction from where the neighbour would be to
/// where the vehicle would be at that moment. That one direction holds both of the paper's
/// moves: its sideways part turns away, and its forward or backward part speeds up to pass in
/// front or slows down to pass behind. A dead-on meeting, which has no such direction, is
/// dodged to the vehicle's own [`Vehicle::side`], so two walkers meeting head on part ways.
///
/// How hard it steers away is `swerve`'s: [`Swerve::Full`] is top speed; [`Swerve::Eased`] is
/// how much nearer than `clearance` the two would come, over the time until then, at most top
/// speed.
///
/// Zero when nothing threatens. Equal times go to the earlier neighbour in `others`.
pub fn avoid_collisions<K>(
    pos: Vec2,
    vehicle: &Vehicle,
    others: &[Neighbor<K>],
    clearance: f64,
    seconds: f64,
    swerve: Swerve,
) -> Vec2 {
    // The soonest threat: its time, and where it would be from the vehicle at that time.
    let mut soonest: Option<(f64, Vec2)> = None;
    for other in others {
        let offset = other.boid.pos - pos;
        let closing = other.boid.velocity - vehicle.velocity;
        let speed_squared = closing.length_squared();
        if speed_squared <= 0.0 {
            // Moving together: never closer than now.
            continue;
        }
        let time = -offset.dot(closing) / speed_squared;
        if time.is_nan() || time <= 0.0 || time > seconds {
            continue;
        }
        let apart = offset + closing * time;
        if apart.length() >= clearance {
            continue;
        }
        if soonest.is_none_or(|(best, _)| time < best) {
            soonest = Some((time, apart));
        }
    }
    let Some((time, apart)) = soonest else {
        return Vec2::ZERO;
    };
    // Rounding leaves a dead-on meeting a hair off zero; anything under a billionth of the
    // clearance is dead on.
    let away = if apart.length() <= clearance * 1e-9 {
        vehicle.side()
    } else {
        -apart.normalized_or_zero()
    };
    away * swerve.speed(vehicle, clearance - apart.length(), time)
}

/// How hard an avoidance steers aside: [`avoid_collisions`],
/// [`avoid_obstacles`](super::avoid_obstacles) and [`follow_leader`](super::follow_leader)'s
/// step out of the leader's way ([`LeaderSettings::swerve`](super::LeaderSettings)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Swerve {
    /// Aside at the vehicle's top speed whenever anything threatens, and not at all otherwise:
    /// the behaviour from before the jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the
    /// animals' jitter"). Under the budget a top-speed swerve takes all of it the moment a
    /// threat appears and none the moment it goes, so an animal on the edge of a threat jerks
    /// aside and back.
    #[default]
    Full,
    /// Aside just hard enough to clear the threat by the time it would be met: the sideways
    /// distance still to clear over the time left, at most top speed. Nothing when a threat
    /// only grazes the edge, more the nearer and more dead-on it is.
    Eased,
}

impl Swerve {
    /// How fast to step aside: top speed for [`Swerve::Full`]; for [`Swerve::Eased`], `short`
    /// (how much is still to clear) over `time` (how long until it is met), at most top speed,
    /// and top speed when there is no time left.
    pub(crate) fn speed(self, vehicle: &Vehicle, short: f64, time: f64) -> f64 {
        match self {
            Swerve::Full => vehicle.max_speed,
            Swerve::Eased if time > 0.0 => (short.max(0.0) / time).min(vehicle.max_speed),
            Swerve::Eased => vehicle.max_speed,
        }
    }
}
