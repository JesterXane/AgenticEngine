//! Behavior layer: behavior trees with utility, pathfinding, perception (track G, M11 to M13).
//!
//! Decided Nov 9 (`DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding"):
//! - **M11 behavior:** behavior trees with a utility selector, authored as plain Rust values.
//!   Leaves write intents that the game's systems carry out, with the status read back the next
//!   step. One shared [`Tree`] per kind, a [`BrainState`] per entity, ticked from the root every
//!   step. No blackboard: the game's own structs answer conditions and inputs. Random nodes hash
//!   with `hash3`; ties go to the earlier child.
//! - **M12 pathfinding:** the [`path`] module.
//!
//! Details: `docs/spec/behavior.md`.

mod node;
pub mod path;
mod tree;

pub use node::{
    Consideration, Curve, Node, UtilityOption, action, condition, cooldown, invert, option, random,
    repeat, selector, selector_with_memory, sequence, sequence_with_memory, succeed, timeout,
    utility,
};
pub use tree::{BrainState, BuildError, BuildErrorKind, Context, Dice, Status, Tree};
