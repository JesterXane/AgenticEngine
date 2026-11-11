//! M13 steering: how an animal turns what it wants into a velocity.
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", the M13
//! part; the questions and sources are in `docs/design/g-projectiles-perception.md`):
//! - a Reynolds [`Vehicle`] kept in the game's entity (M13-Q9 A);
//! - steering behaviours from Reynolds' paper ([P2]): [`seek`], [`flee`], [`pursue`],
//!   [`evade`], [`arrive`], [`wander`] and [`avoid_obstacles`];
//! - a priority [`Budget`] to combine them (M13-Q7 C).
//!
//! The game moves its animals itself: a vehicle gives a velocity, which the game feeds to M8's
//! `move_x` and `move_y`. Details: `docs/spec/behavior.md`.

mod behaviors;
mod vehicle;

pub use behaviors::{
    Obstacle, Wander, WanderSettings, arrive, avoid_obstacles, evade, flee, match_velocity,
    predict, pursue, seek, wander,
};
pub use vehicle::{Budget, Vehicle, truncate};
