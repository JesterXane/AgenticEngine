//! Where an NPC lives (Living Minds routines build 3; `DECISIONS.md`, Nov 15, "routines build 3:
//! start states, an NPC editor, built regions, households and housemates", and Nov 18, "what a
//! house is, who lives where, housemates' fondness, and what a start state sets").
//!
//! A house is a thing in the world, an entity of the kind [`HOUSE_KIND`](crate::start::HOUSE_KIND)
//! named in the start document and standing in its region; on a map it is the map's house of the
//! same name. Each NPC whose start state says where it lives has a [`Home`]: its house, or none.
//! A start state holds starting values only, and nothing in it steers an NPC once the game runs.
//!
//! Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;

/// Where an NPC lives: its house, or `None` for one with no home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Home(pub Option<Entity>);

impl Component for Home {}
