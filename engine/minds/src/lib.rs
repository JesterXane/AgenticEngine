//! Living Minds: NPC minds a game can use in parts (track G).
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds Phase 0 plan"):
//! - **Parts, not all or nothing:** each [`Part`] is its own component (or few) and its own named
//!   system set. A game adds the sets it wants to its schedule and spawns NPCs with only those
//!   components.
//! - **No neural network here:** state, systems and the hand-written reference mind. The networks,
//!   their training and dialogue are `engine-minds-nn`, which holds Burn.
//! - **ECS-native:** this crate depends on `engine-ecs`. Its pure math stays in plain functions
//!   that tests call without a world.
//! - **Entropy is passed in:** the [`entropy`] module. Shipped builds draw from the operating
//!   system and have no seed; tests pass a fixed stream.
//!
//! The design is the Living Minds spec, <https://claude.ai/artifact/W8QSgYd3GyWzWKi18WDSZr>.
//! Details: `docs/spec/minds.md`.

pub mod affordances;
pub mod beliefs;
pub mod catalogue;
pub mod catching;
pub mod chance;
mod choice;
pub mod data;
pub mod day;
pub mod decisions;
pub mod entropy;
pub mod episodes;
pub mod events;
pub mod feelings;
pub mod gatherings;
pub mod geography;
pub mod gossip;
pub mod habits;
pub mod homes;
pub mod inspect;
mod intent;
pub mod kinds;
pub mod known;
pub mod pace;
mod part;
pub mod places;
pub mod player;
pub mod relationships;
pub mod routes;
pub mod senses;
pub mod setup;
pub mod sleep;
pub mod standing;
pub mod start;
pub mod stocks;
pub mod temperament;
pub mod tiers;
pub mod trace;
pub mod walking;

pub use part::Part;
