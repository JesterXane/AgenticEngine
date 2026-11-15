//! M13 steering and flocking: how an animal turns what it wants into a velocity.
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", the M13
//! part; the questions and sources are in `docs/design/g-projectiles-perception.md`):
//! - a Reynolds [`Vehicle`] kept in the game's entity (M13-Q9 A);
//! - steering behaviours from Reynolds' paper (\[P2\]): [`seek`], [`flee`], [`pursue`],
//!   [`evade`], [`arrive`], [`wander`] and [`avoid_obstacles`];
//! - a priority [`Budget`] to combine them (M13-Q7 C);
//! - flocks as boids steering by their k [`nearest`] neighbours ([`flock`]), and herds
//!   following a lead animal ([`follow_leader`]) (M13-Q6 D);
//! - local avoidance of moving neighbours: separation plus unaligned collision avoidance
//!   ([`avoid_collisions`]) (M13-Q8 A);
//! - and, for the animals' jitter (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"),
//!   [`HeadingSettings`], [`Swerve`] and Reynolds' containment ([`contain`]), each off
//!   unless a game asks for it.
//!
//! The game moves its animals itself: a vehicle gives a velocity, which the game feeds to M8's
//! `move_x` and `move_y`. Details: `docs/spec/behavior.md`.

mod avoid;
mod behaviors;
mod contain;
mod flock;
mod vehicle;

pub use avoid::{Swerve, avoid_collisions};
pub use behaviors::{
    Obstacle, Wander, WanderSettings, arrive, avoid_obstacles, evade, flee, match_velocity,
    predict, pursue, seek, wander,
};
pub use contain::{Containment, contain};
pub use flock::{
    Boid, FlockSettings, Flocking, LeaderSettings, Neighbor, STARLING_NEIGHBORS, flock,
    follow_leader, nearest,
};
pub use vehicle::{Budget, HeadingSettings, Vehicle, truncate};
