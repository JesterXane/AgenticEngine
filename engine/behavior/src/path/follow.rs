//! The path follower: waypoints in, a desired velocity out. The game moves the agent (through
//! M8 or otherwise), so this depends on nothing but the points.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowSettings {
    /// The desired speed, in world units per second.
    pub speed: f64,
    /// Within this distance of the last waypoint the agent has arrived.
    pub arrive_radius: f64,
    /// Within this distance of any other waypoint the follower moves on to the next.
    pub waypoint_radius: f64,
    /// A step counts as progress when it brings the distance to the waypoint more than this
    /// below the best so far. The best is the nearest the agent has been, updated every step,
    /// so creeping by less than this each step counts as blocked, and backing away never counts.
    pub min_progress: f64,
    /// After this many steps in a row without progress, the follower asks for a repath.
    pub blocked_steps: u32,
}

/// What the follower wants this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Steer {
    /// Move at this velocity.
    Move(Vec2),
    /// The last waypoint is reached.
    Arrived,
    /// Blocked for `blocked_steps` steps: plan a new path.
    Repath,
}

/// Progress along a list of waypoints, kept in the game's entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Follower {
    waypoints: Vec<Vec2>,
    next: u32,
    best: f64,
    blocked: u32,
}

impl Follower {
    pub fn new(waypoints: Vec<Vec2>) -> Self {
        Follower {
            waypoints,
            next: 0,
            best: f64::INFINITY,
            blocked: 0,
        }
    }

    pub fn waypoints(&self) -> &[Vec2] {
        &self.waypoints
    }

    /// The index of the waypoint being steered for.
    pub fn next(&self) -> u32 {
        self.next
    }

    /// Steers from `pos` for one step: toward the next waypoint at `speed`, passing waypoints
    /// within `waypoint_radius`, until within `arrive_radius` of the last.
    pub fn update(&mut self, pos: Vec2, settings: &FollowSettings) -> Steer {
        let Some(last) = self.waypoints.len().checked_sub(1) else {
            return Steer::Arrived;
        };
        while (self.next as usize) < last
            && (self.waypoints[self.next as usize] - pos).length() <= settings.waypoint_radius
        {
            self.next += 1;
            self.best = f64::INFINITY;
            self.blocked = 0;
        }
        let to = self.waypoints[self.next as usize] - pos;
        let distance = to.length();
        if self.next as usize == last && distance <= settings.arrive_radius {
            return Steer::Arrived;
        }
        if distance < self.best - settings.min_progress {
            self.best = distance;
            self.blocked = 0;
        } else {
            self.best = self.best.min(distance);
            self.blocked += 1;
            if self.blocked >= settings.blocked_steps {
                self.blocked = 0;
                self.best = f64::INFINITY;
                return Steer::Repath;
            }
        }
        Steer::Move(to.normalized_or_zero() * settings.speed)
    }
}

impl StateHash for Follower {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.waypoints.hash_state(hasher);
        self.next.hash_state(hasher);
        self.best.hash_state(hasher);
        self.blocked.hash_state(hasher);
    }
}
