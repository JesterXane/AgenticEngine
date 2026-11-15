//! Neighbours, flocks and herds (M13-Q6 D).
//!
//! - **Flocks** are Reynolds' boids: separation ("steer to avoid crowding local flockmates"),
//!   alignment ("steer towards the average heading of local flockmates") and cohesion ("steer
//!   to move toward the average position of local flockmates") (\[P1\] in the design document:
//!   Craig Reynolds, "Boids", <https://www.red3d.com/cwr/boids/>), computed as in his steering
//!   paper (\[P2\], <https://www.red3d.com/cwr/steer/gdc99/>).
//! - **Neighbours are topological:** the k nearest within a radius, not everyone within it.
//!   Starlings were found to interact "with a fixed number of neighbors (six to seven)" whatever
//!   the distance, which keeps a flock together when it is scared (\[P19\]: Ballerini et al.,
//!   "Interaction ruling animal collective behavior depends on topological rather than metric
//!   distance", PNAS 2008, <https://pmc.ncbi.nlm.nih.gov/articles/PMC2234121>). It also fixes the
//!   cost per member however dense the flock (\[P1\]: the plain algorithm is O(n²), and a spatial
//!   structure brings it near O(n)).
//! - **Herds** follow a lead animal (\[P2\]'s leader following), with separation.

use engine_core::vec::{IVec2, Vec2};
use engine_physics::{Aabb, ActorGrid};

use super::avoid::Swerve;
use super::behaviors::arrive;
use super::vehicle::Vehicle;

/// The number of neighbours a starling steers by (\[P19\]: "six to seven"). The decided default
/// for flocks; it is a setting, [`FlockSettings::neighbors`].
pub const STARLING_NEIGHBORS: u32 = 7;

/// What one animal shows the others: where it is, how it is moving and which way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boid {
    pub pos: Vec2,
    pub velocity: Vec2,
    /// A unit vector, or zero for no heading.
    pub heading: Vec2,
}

impl Boid {
    /// A vehicle at `pos` as others see it.
    pub fn of(pos: Vec2, vehicle: &Vehicle) -> Self {
        Boid {
            pos,
            velocity: vehicle.velocity,
            heading: vehicle.heading,
        }
    }
}

/// One neighbour found by [`nearest`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neighbor<K> {
    pub key: K,
    pub boid: Boid,
    /// From the searcher to this neighbour.
    pub distance: f64,
}

/// The `k` actors nearest to `pos` within `radius`, nearest first, with equal distances in key
/// order, leaving out `me`. A distance equal to the radius is within it.
///
/// `grid` is the step's actor grid and `mask` the layers to look on. The grid only narrows the
/// search: the distance is measured to the position `lookup` gives for a key, which must lie
/// inside the box that key was inserted with. A key `lookup` doesn't know is skipped. Neither
/// the order of insertion nor the grid's cell size changes the result.
pub fn nearest<K: Copy + Ord>(
    grid: &ActorGrid<K>,
    mask: u32,
    me: K,
    pos: Vec2,
    radius: f64,
    k: usize,
    lookup: impl Fn(K) -> Option<Boid>,
) -> Vec<Neighbor<K>> {
    if k == 0 || radius.is_nan() || radius < 0.0 {
        return Vec::new();
    }
    // A box around the circle, one unit wider on every side, so that a box holding a position
    // exactly on the circle's edge shares area with it. Kept well inside i32.
    const EDGE: i64 = (i32::MAX / 2) as i64;
    let low = |x: f64| (x.floor() as i64 - 1).clamp(-EDGE, EDGE);
    let high = |x: f64| (x.ceil() as i64 + 1).clamp(-EDGE, EDGE);
    let (x0, y0) = (low(pos.x - radius), low(pos.y - radius));
    let (x1, y1) = (high(pos.x + radius), high(pos.y + radius));
    let around = Aabb {
        pos: IVec2::new(x0 as i32, y0 as i32),
        size: IVec2::new((x1 - x0).max(0) as i32, (y1 - y0).max(0) as i32),
    };
    let mut found: Vec<Neighbor<K>> = grid
        .query(&around, mask)
        .into_iter()
        .filter(|&key| key != me)
        .filter_map(|key| {
            let boid = lookup(key)?;
            let distance = (boid.pos - pos).length();
            (distance <= radius).then_some(Neighbor {
                key,
                boid,
                distance,
            })
        })
        .collect();
    // A total order (distance, then key), so the result doesn't depend on the grid.
    found.sort_by(|a, b| a.distance.total_cmp(&b.distance).then(a.key.cmp(&b.key)));
    found.truncate(k);
    found
}

/// A flock's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlockSettings {
    /// Neighbours farther than this are not flockmates.
    pub radius: f64,
    /// How many of the nearest are steered by ([`STARLING_NEIGHBORS`] by default).
    pub neighbors: u32,
    /// Separation counts only neighbours nearer than this.
    pub personal_space: f64,
    /// Separation's weight. The push from one neighbour is a unit vector away from it times
    /// `1 / distance` (\[P2\]'s weighting), times this.
    pub separation: f64,
    /// Alignment's weight, on the difference between the neighbours' average velocity and the
    /// member's own.
    pub alignment: f64,
    /// Cohesion's weight, on the offset from the member to the neighbours' average position.
    pub cohesion: f64,
    /// Whether separation fades to nothing at the edge of personal space: each neighbour's push
    /// is then weighted `1 / distance - 1 / personal_space` instead of `1 / distance`. Off, the
    /// push is `1 / personal_space` just inside the edge and nothing on it, so a member on the
    /// edge is pushed off and let go step by step (the jitter harvest-1621's motion log found,
    /// `DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"). Off keeps the behaviour from
    /// before.
    pub separation_fades: bool,
}

impl FlockSettings {
    /// [`nearest`] with these settings' radius and neighbour count.
    pub fn nearest<K: Copy + Ord>(
        &self,
        grid: &ActorGrid<K>,
        mask: u32,
        me: K,
        pos: Vec2,
        lookup: impl Fn(K) -> Option<Boid>,
    ) -> Vec<Neighbor<K>> {
        nearest(
            grid,
            mask,
            me,
            pos,
            self.radius,
            self.neighbors as usize,
            lookup,
        )
    }
}

/// The three flocking steerings for one member, already weighted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flocking {
    pub separation: Vec2,
    pub alignment: Vec2,
    pub cohesion: Vec2,
}

impl Flocking {
    /// Alignment plus cohesion: the "flock" entry of the priority order (avoid, separate, flee,
    /// flock, follow the path), which comes after separation.
    pub fn together(&self) -> Vec2 {
        self.alignment + self.cohesion
    }
}

/// Flocking steering for a member at `pos` from its neighbours (from [`nearest`]).
///
/// - **Separation** (\[P2\]): for each neighbour inside the personal space, the offset from it to
///   the member, normalised and weighted by `1 / distance` (with
///   [`FlockSettings::separation_fades`], by `1 / distance - 1 / personal_space`); the pushes
///   are summed. A neighbour on the very same spot gives no direction and is left out.
/// - **Alignment** (\[P2\]): the neighbours' average velocity minus the member's own.
/// - **Cohesion** (\[P1\]): the offset from the member to the neighbours' average position.
///
/// All zero with no neighbours.
pub fn flock<K>(
    pos: Vec2,
    vehicle: &Vehicle,
    neighbors: &[Neighbor<K>],
    settings: &FlockSettings,
) -> Flocking {
    let mut push = Vec2::ZERO;
    let mut velocity = Vec2::ZERO;
    let mut centre = Vec2::ZERO;
    for n in neighbors {
        let away = pos - n.boid.pos;
        let distance = away.length();
        if distance > 0.0 && distance < settings.personal_space {
            push += if settings.separation_fades {
                away / distance * (1.0 / distance - 1.0 / settings.personal_space)
            } else {
                away / distance / distance
            };
        }
        velocity += n.boid.velocity;
        centre += n.boid.pos;
    }
    if neighbors.is_empty() {
        return Flocking {
            separation: Vec2::ZERO,
            alignment: Vec2::ZERO,
            cohesion: Vec2::ZERO,
        };
    }
    let count = neighbors.len() as f64;
    Flocking {
        separation: push * settings.separation,
        alignment: (velocity / count - vehicle.velocity) * settings.alignment,
        cohesion: (centre / count - pos) * settings.cohesion,
    }
}

/// A herd's settings for following its lead animal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeaderSettings {
    /// How far behind the leader the followers make for.
    pub behind: f64,
    /// Arrival's slowing distance to that point.
    pub slowing_distance: f64,
    /// How far ahead of the leader its way is kept clear.
    pub clear_ahead: f64,
    /// Half the width of the strip kept clear ahead of it.
    pub clear_half_width: f64,
    /// The share of arrival's steering a follower asks for each step (1: all of it, the
    /// behaviour from before the jitter fixes). Arrival asks for the whole change back to its
    /// desired velocity, so taken in full it cancels whatever a lower behaviour (a wander)
    /// added the step before and takes the budget, and the step after asks for nothing: the
    /// lower behaviour then gets all or nothing by turns (`DECISIONS.md`, 2026-11-15, "Track G,
    /// the animals' jitter"). Below 1, both act a little every step. The step aside out of the
    /// leader's way is not scaled by it.
    pub gain: f64,
    /// How hard a follower steps aside out of the leader's way ([`Swerve::Full`]: at top
    /// speed, the behaviour from before the jitter fixes).
    pub swerve: Swerve,
}

/// Leader following (\[P2\]: "The arrival target is a point offset slightly behind the leader"):
/// a follower arrives at that point (asking for [`LeaderSettings::gain`] of arrival's
/// steering), and a follower that finds itself in the leader's way
/// steers sideways out of it, as hard as [`LeaderSettings::swerve`] says, to the side it is
/// already on (the side of the leader's own quarter turn, as [`Vehicle::side`], when it is
/// exactly on its line). [`Swerve::Full`] steps aside at top speed. [`Swerve::Eased`] steps
/// aside by how far it still is from the strip's edge over the time the leader, coming on at
/// its speed along its heading, takes to reach it, at most top speed; from a leader that isn't
/// coming on it doesn't step aside but follows.
/// The paper's followers also use separation, which the game adds from [`flock`], ahead of
/// this in the budget. A leader with no heading has no "behind" or "ahead": it is followed to
/// where it stands.
pub fn follow_leader(
    pos: Vec2,
    vehicle: &Vehicle,
    leader: &Boid,
    settings: &LeaderSettings,
) -> Vec2 {
    let heading = leader.heading;
    if heading != Vec2::ZERO {
        let side = Vec2::new(-heading.y, heading.x);
        let offset = pos - leader.pos;
        let ahead = offset.dot(heading);
        let lateral = offset.dot(side);
        // How fast the leader comes on along its heading: an eased step aside is for a leader
        // that is coming.
        let coming = leader.velocity.dot(heading);
        let in_way = ahead > 0.0
            && ahead <= settings.clear_ahead
            && lateral.abs() < settings.clear_half_width;
        if in_way && (settings.swerve == Swerve::Full || coming > 0.0) {
            let time = if coming > 0.0 { ahead / coming } else { 0.0 };
            let aside =
                settings
                    .swerve
                    .speed(vehicle, settings.clear_half_width - lateral.abs(), time);
            return if lateral < 0.0 {
                side * -aside
            } else {
                side * aside
            };
        }
    }
    arrive(
        pos,
        vehicle,
        leader.pos - heading * settings.behind,
        settings.slowing_distance,
    ) * settings.gain
}
