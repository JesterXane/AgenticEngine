//! The combat kit (track H; `DECISIONS.md`, 2026-11-18, "Track H, the combat kit"): its rules as
//! plain types, headless and testable without the ECS; `engine-glue` wraps them.
//!
//! Step 1 ("Track H step 1, hit and hurt shapes" and "Track H step 1: the shape file, layer names
//! and overlap"): a game's [`Layers`], and a figure's [`CombatShapes`] read from its TOML file,
//! posed into [`Posed`] trigger shapes in whole world units. A shape rides a bone (or the figure's
//! root), optionally on only during some frames of a clip, or is listed for one clip frame in the
//! figure's space. A hit meets a hurt where its mask holds the hurt's layer and they share area
//! ([`meets`]).
//!
//! Step 2 ("Track H step 2, the combat core" and "Track H step 2: knock-back, hit-stop and the
//! file keys"): a hit's [`HitEffect`] from the file's `[defaults]` and its own keys, a figure's
//! [`TargetSpec`] from its `[target]`, and a target's [`Vitals`]: health in quarter lanterns, the
//! safe time, stun and push, each landed hit's [`Outcome`].
//!
//! Step 3 ("Track H step 3, area effects"): an [`Area`], a ring from a point growing to its reach
//! over its time, carrying a hit's mask and effect.

mod areas;
mod shapes;
mod vitals;

pub use areas::Area;
pub use shapes::{
    CombatShapes, Geometry, HitEffect, Layers, Posed, Responses, Role, TargetSpec, meets,
};
pub use vitals::{Outcome, Vitals};
