//! M12 pathfinding (`DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12
//! pathfinding", Nov 9):
//! - a generic [`Graph`] interface, with a cost grid ([`NavGrid`]) first;
//! - A* with integer costs and a total-order tie break (f, then h, then node index), so any
//!   correct priority queue gives the same path, and a node cap per search;
//! - on the grid: 8 neighbours with no corner cutting, an octile heuristic, string-pulling;
//! - cost stamps for placed obstacles, with a change log for repaths;
//! - size classes as grids inflated by their clearance;
//! - a [`Follower`] that turns a path into a desired velocity and asks for a repath when
//!   blocked.
//!
//! The grid's input is a plain grid of `u8` costs with 255 for walls. Flow fields come later.
//!
//! Track I step 1 adds a platformer graph ([`PlatformGraph`]) built from a room's solids and a
//! creature's [`MoveProfile`], searched with the same A*.

mod astar;
mod follow;
mod grid;
mod movement;
mod platform;
mod platform_follow;
mod smooth;

pub use astar::{BinaryHeapList, Key, OpenList, Path, PathError, astar, astar_with};
pub use follow::{FollowSettings, Follower, Steer};
pub use grid::{CellRect, GridError, NavGrid, SizeClasses, StampId, StepCosts, WALL};
pub use movement::{MoveKind, MoveProfile};
pub use platform::{Link, LinkKind, NavZones, PlatformGraph, Span, SpanKind};
pub use platform_follow::{
    Intent, Leg, PlanError, PlatformFollower, PlatformPath, PlatformSettings,
};
pub use smooth::{line_of_sight, smooth};

/// A graph A* can search. Nodes are `0..node_count()`.
pub trait Graph {
    fn node_count(&self) -> u32;

    /// Appends `(neighbour, step cost)` pairs, in an order that is the same every call.
    fn neighbors(&self, node: u32, out: &mut Vec<(u32, u32)>);

    /// An estimate of the cost from `from` to `to` that never exceeds the true cost and never
    /// drops by more than a step's cost across a step (consistent), so A* is optimal.
    fn heuristic(&self, from: u32, to: u32) -> u32;

    /// Whether a path may start or end at `node`.
    fn passable(&self, node: u32) -> bool {
        let _ = node;
        true
    }
}
