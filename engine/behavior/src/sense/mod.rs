//! M13 perception: what an animal senses, and how aware it has become.
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", the M13
//! part; the questions and sources are in `docs/design/g-projectiles-perception.md`):
//! - **sight** in zones, each with its own detection rate, scaled by the target's movement and
//!   posture and by how much of it shows ([`SightSettings`]), which three rays past the scenery
//!   work out ([`visible_fraction`]);
//! - **hearing** of noise events by straight-line distance with a 1/r² falloff against a
//!   threshold per animal ([`HearingSettings`], [`Noise`]);
//! - **scent** carried downwind in a cone that is longer and narrower in stronger wind, and a
//!   short circle in still air ([`ScentSettings`]; decided Nov 11, "Track G, M13 wind and scent,
//!   and M13 as built");
//! - an **awareness** meter with thresholds, and a memory of each source's last known place
//!   ([`Awareness`]), read by M11's trees through the game's `Context`;
//! - **alarm** passed on by calls and by the sight of an alarmed animal ([`AlarmSettings`]),
//!   with at most one call per group in a gap ([`GroupCalls`]);
//! - **double buffering**, so every animal reads the step before ([`NoiseQueue`],
//!   [`Snapshot`]);
//! - checks **staggered** over the steps by a hash of the entity ([`Stagger`]).
//!
//! Everything here is plain values and functions: the game keeps the state in its own entities
//! (as ECS components through a glue crate, `DECISIONS.md`, "Track G resumes after the ECS
//! merge") and passes settings in. Details: `docs/spec/behavior.md`.

mod alarm;
mod awareness;
mod buffer;
mod hearing;
mod occlusion;
mod scent;
mod sight;
mod stagger;

pub use alarm::{AlarmSettings, GroupCalls};
pub use awareness::{Alert, Awareness, AwarenessSettings, Memory};
pub use buffer::{NoiseQueue, Snapshot};
pub use hearing::{Heard, HearingSettings, Noise, decibels};
pub use occlusion::{DEFAULT_RAY_HALF, SightRays, Stature, visible_fraction};
pub use scent::{ScentSettings, Smell};
pub use sight::{Eye, SightSettings, SightZone, Sighting, Target};
pub use stagger::Stagger;
