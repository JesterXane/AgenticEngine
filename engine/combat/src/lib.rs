//! The combat kit (track H; `DECISIONS.md`, 2026-11-18, "Track H, the combat kit"): its rules as
//! plain types, headless and testable without the ECS; `engine-glue` wraps them.
//!
//! Step 1 ("Track H step 1, hit and hurt shapes" and "Track H step 1: the shape file, layer names
//! and overlap"): a game's [`Layers`], and a figure's [`CombatShapes`] read from its TOML file,
//! posed into [`Posed`] trigger shapes in whole world units. A shape rides a bone (or the figure's
//! root), optionally on only during some frames of a clip, or is listed for one clip frame in the
//! figure's space. A hit meets a hurt where its mask holds the hurt's layer and they share area
//! ([`meets`]).

mod shapes;

pub use shapes::{CombatShapes, Geometry, Layers, Posed, Role, meets};
