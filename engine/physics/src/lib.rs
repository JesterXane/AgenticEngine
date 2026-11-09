//! Physics layer: solids and actors, broadphase (track G, M8).
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding"):
//! Thorson's solids and actors ("Celeste & TowerFall Physics") on one 2D plane whose axes the
//! game names; i32 positions in a unit the game sets plus an f64 remainder; swept moves per
//! axis; boxes plus a solid-tile map; actors that don't block each other but answer overlap
//! queries with a layer and mask; a static grid plus a dynamic actor grid with sorted results.
//! Static solids only for now. Details: `docs/spec/physics.md`.

mod aabb;
mod actor;
mod actor_grid;
mod solids;

pub use aabb::Aabb;
pub use actor::{Actor, Hit};
pub use actor_grid::ActorGrid;
pub use solids::{SolidBox, SolidId, SolidRef, Solids, TileMap};
