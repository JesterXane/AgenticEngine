//! Physics layer: solids and actors, broadphase (track G, M8).
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding"):
//! Thorson's solids and actors ("Celeste & TowerFall Physics") on one 2D plane whose axes the
//! game names; i32 positions in a unit the game sets plus an f64 remainder; swept moves per
//! axis; boxes plus a solid-tile map; actors that don't block each other but answer overlap
//! queries with a layer and mask; a static grid plus a dynamic actor grid with sorted results.
//! Static solids only for now. Details: `docs/spec/physics.md`.
//!
//! M9, projectiles and hit tests (`DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and
//! M13", Nov 9): closed-form arcs, a swept box test, height spans and casts on the solids, hurt
//! cards with hit zones, shot spread, and the projectile's step. In its 3D, x and y are M8's
//! plane and z is height above it.

mod aabb;
mod actor;
mod actor_grid;
mod aim_bend;
mod aim_cover;
mod cast;
mod hurt;
mod moving;
mod projectile;
mod slope;
mod solids;
mod spread;
mod sweep;
mod trajectory;
mod trigger;
mod wind;

pub use aabb::Aabb;
pub use actor::{Actor, Ground, Hit, Touch};
pub use actor_grid::ActorGrid;
pub use aim_bend::{
    Bend, BendTarget, SOLVE_HALVINGS, SOLVE_REACH, SOLVE_SAMPLES, bend_shot, card_velocity,
};
pub use aim_cover::mark_hidden;
pub use cast::CastHit;
pub use hurt::{
    Chord, Contact, Contacts, HurtCard, HurtShape, HurtTarget, Struck, Zone, ZoneHit, card_right,
    contacts,
};
pub use projectile::{Projectile, ProjectileHit, ProjectileKind};
pub use slope::{GroundLine, SlopeTile, walkable};
pub use moving::Squish;
pub use solids::{HeightSpan, SolidBox, SolidHandle, SolidId, SolidRef, Solids, Surface, TileMap};
pub use spread::{Spread, aim_axes};
pub use sweep::{Box3, sweep_box, sweep_sphere};
pub use trajectory::Trajectory;
pub use trigger::{
    Circle, ConvexPolygon, Trigger, TriggerActor, TriggerEvent, TriggerHandle, TriggerId,
    TriggerPhase, TriggerShape, Triggers,
};
pub use wind::{Wind, WindSettings};
