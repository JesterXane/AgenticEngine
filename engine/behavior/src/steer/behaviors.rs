//! Steering behaviours for one vehicle, from Reynolds' "Steering Behaviors For Autonomous
//! Characters" (\[P2\] in the design document, <https://www.red3d.com/cwr/steer/gdc99/>). Each
//! returns a steering vector, the paper's `desired_velocity - velocity`: the change of velocity
//! the behaviour wants. A [`Budget`](super::Budget) combines them and
//! [`Vehicle::steer`] applies what the vehicle can do in a step.
//!
//! Only exactly rounded operations are used (no trigonometry), so results are the same on every
//! target.

use engine_core::hash::{hash3, to_unit_f64};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

use super::avoid::Swerve;
use super::vehicle::Vehicle;
use crate::Dice;

/// Seek (\[P2\]): steer so the velocity points at `target` at full speed.
/// `desired_velocity = normalize(target - position) * max_speed`. On the target the desired
/// velocity is zero.
pub fn seek(pos: Vec2, vehicle: &Vehicle, target: Vec2) -> Vec2 {
    (target - pos).normalized_or_zero() * vehicle.max_speed - vehicle.velocity
}

/// Flee (\[P2\]): seek with the desired velocity pointing the opposite way. On top of the
/// threat, where there is no way that is "away", it runs along its heading.
pub fn flee(pos: Vec2, vehicle: &Vehicle, threat: Vec2) -> Vec2 {
    let mut away = (pos - threat).normalized_or_zero();
    if away == Vec2::ZERO {
        away = vehicle.heading;
    }
    away * vehicle.max_speed - vehicle.velocity
}

/// Where a mover at `pos` with `velocity` is expected to be when a vehicle at `from` could
/// meet it: after `T = D·c` seconds, with `D` the distance between them now. This is \[P2\]'s
/// "simple estimator of moderate quality"; `c` is the game's setting, in seconds per world
/// unit (for example 1 over the vehicle's top speed). 0 predicts nothing.
pub fn predict(from: Vec2, pos: Vec2, velocity: Vec2, c: f64) -> Vec2 {
    pos + velocity * ((pos - from).length() * c)
}

/// Pursuit (\[P2\]): seek the quarry's predicted position ([`predict`]).
pub fn pursue(pos: Vec2, vehicle: &Vehicle, quarry: Vec2, quarry_velocity: Vec2, c: f64) -> Vec2 {
    seek(pos, vehicle, predict(pos, quarry, quarry_velocity, c))
}

/// Evasion (\[P2\]): flee the pursuer's predicted position ([`predict`]).
pub fn evade(pos: Vec2, vehicle: &Vehicle, pursuer: Vec2, pursuer_velocity: Vec2, c: f64) -> Vec2 {
    flee(pos, vehicle, predict(pos, pursuer, pursuer_velocity, c))
}

/// Arrival (\[P2\]): seek that slows to a stop on the target. Inside `slowing_distance` the
/// desired speed is `max_speed * (distance / slowing_distance)`, and outside it `max_speed`.
/// A slowing distance that isn't above 0 gives plain seek.
pub fn arrive(pos: Vec2, vehicle: &Vehicle, target: Vec2, slowing_distance: f64) -> Vec2 {
    let offset = target - pos;
    let distance = offset.length();
    let speed = if slowing_distance > 0.0 {
        (vehicle.max_speed * (distance / slowing_distance)).min(vehicle.max_speed)
    } else {
        vehicle.max_speed
    };
    offset.normalized_or_zero() * speed - vehicle.velocity
}

/// Steering toward a velocity someone else chose, such as the path follower's
/// `Steer::Move(velocity)`: the difference from the vehicle's own.
pub fn match_velocity(vehicle: &Vehicle, desired: Vec2) -> Vec2 {
    desired - vehicle.velocity
}

/// Wander's settings (\[P2\]): the steering is kept on a circle ahead of the vehicle (the paper's
/// sphere, in 2D).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WanderSettings {
    /// How far ahead of the vehicle the circle's centre is, as a steering amount.
    pub distance: f64,
    /// The circle's radius, as a steering amount.
    pub radius: f64,
    /// The most the point on the circle is displaced per step, on each axis, as a share of the
    /// radius.
    pub jitter: f64,
}

/// Wander's state: the point on the circle, kept in the game's entity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wander {
    /// A unit vector from the circle's centre (zero before the first step).
    pub offset: Vec2,
}

impl Wander {
    pub fn new() -> Self {
        Self::default()
    }
}

impl StateHash for Wander {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.offset.hash_state(hasher);
    }
}

/// Keeps wander's draws apart from the draws a tree's random nodes make with the same dice.
const WANDER_SALT: u64 = 0x7761_6e64_6572_3133;

/// Wander (\[P2\]): each step "a random displacement is added to the previous value, and the sum
/// is constrained again to the sphere's surface", which gives turns that carry on from one
/// step to the next. The displacement is hashed from `dice` (entity, step and seed), so it
/// needs no generator state.
pub fn wander(
    state: &mut Wander,
    vehicle: &Vehicle,
    settings: &WanderSettings,
    dice: Dice,
) -> Vec2 {
    let seed = dice.seed ^ WANDER_SALT;
    let draw = |axis: u32| to_unit_f64(hash3(dice.entity, dice.step, axis, seed)) * 2.0 - 1.0;
    let displaced = state.offset + Vec2::new(draw(0), draw(1)) * settings.jitter;
    let on_circle = displaced.normalized_or_zero();
    state.offset = if on_circle == Vec2::ZERO {
        vehicle.heading
    } else {
        on_circle
    };
    vehicle.heading * settings.distance + state.offset * settings.radius
}

/// Something round to steer around (\[P2\]'s obstacles are spheres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obstacle {
    pub center: Vec2,
    pub radius: f64,
}

/// Obstacle avoidance (\[P2\]): keep "an imaginary cylinder of free space in front of the
/// character", here a corridor along the heading as wide as the vehicle (`radius` to each
/// side) and `speed × seconds` long. Of the obstacles in the corridor, the one met first is the
/// most threatening (the paper picks the one "which intersects the forward axis nearest the
/// character"), and the steering is sideways, away from its centre, as hard as `swerve` says:
/// [`Swerve::Full`] at top speed; [`Swerve::Eased`] by how far its centre line still has to move
/// to clear the obstacle over the time until the corridor meets it at the present speed, at
/// most top speed, and top speed once it is already met. An obstacle whose centre is exactly
/// on the heading is passed on the [`Vehicle::side`] side. Touching the corridor's edge
/// doesn't count. Zero when nothing threatens.
pub fn avoid_obstacles(
    pos: Vec2,
    vehicle: &Vehicle,
    radius: f64,
    seconds: f64,
    obstacles: &[Obstacle],
    swerve: Swerve,
) -> Vec2 {
    let heading = vehicle.heading;
    let side = vehicle.side();
    let speed = vehicle.speed();
    let length = speed * seconds;
    // The nearest threat: how far ahead the corridor first touches it, its side, and how far
    // the centre line is from clearing it.
    let mut first: Option<(f64, f64, f64)> = None;
    for obstacle in obstacles {
        let offset = obstacle.center - pos;
        let ahead = offset.dot(heading);
        let lateral = offset.dot(side);
        let reach = radius + obstacle.radius;
        let inside = reach * reach - lateral * lateral;
        if inside <= 0.0 {
            continue;
        }
        // The corridor's centre line is within `reach` of the obstacle from `ahead - half` to
        // `ahead + half`.
        let half = inside.sqrt();
        let met = ahead - half;
        if ahead + half <= 0.0 || met > length {
            continue;
        }
        if first.is_none_or(|(nearest, _, _)| met < nearest) {
            first = Some((met, lateral, reach - lateral.abs()));
        }
    }
    let Some((met, lateral, short)) = first else {
        return Vec2::ZERO;
    };
    let time = if met > 0.0 && speed > 0.0 {
        met / speed
    } else {
        0.0
    };
    let aside = swerve.speed(vehicle, short, time);
    if lateral > 0.0 {
        side * -aside
    } else {
        side * aside
    }
}
