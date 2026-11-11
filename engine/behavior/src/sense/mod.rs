//! M13 perception: what an animal senses, and how aware it has become.
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", the M13
//! part; the questions and sources are in `docs/design/g-projectiles-perception.md`):
//! - **sight** in zones, each with its own detection rate, scaled by the target's movement and
//!   posture and by how much of it shows ([`SightSettings`]);
//! - checks **staggered** over the steps by a hash of the entity ([`Stagger`]).
//!
//! Everything here is plain values and functions: the game keeps the state in its own entities
//! (as ECS components through a glue crate, `DECISIONS.md`, "Track G resumes after the ECS
//! merge") and passes settings in. Details: `docs/spec/behavior.md`.

mod sight;
mod stagger;

pub use sight::{Eye, SightSettings, SightZone, Sighting, Target};
pub use stagger::Stagger;
