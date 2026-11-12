//! Each NPC's pace: how fast its own drives, moods, feelings about places and memories fade.
//!
//! Decided Nov 12 (`DECISIONS.md`, "Living Minds, each NPC's pace"). The owner's requirement:
//! age, health and mental status change how fast an NPC's fear, memories and moods change.
//! Living Minds models none of those, so the game sets the pace from whatever it does model:
//! - **Four multipliers** on the documents' fade rates: drives, moods, feelings about places and
//!   memories. 1 is the document's rate, 0.5 fades half as fast, 0 never fades.
//! - **An NPC without a pace** fades at the documents' rates.
//! - **It can change during play,** through [`set_pace`], which first brings the NPC's drives,
//!   moods, place feelings and memories up to the present at the old pace.
//!
//! Where each multiplier lives: the [`Pace`] component is what the systems read for drives and
//! moods. [`PlaceFeelings`] and [`Episodes`] each keep their own multiplier, so every reader of a
//! feeling or a memory gets the NPC's pace without being handed it. [`set_pace`] writes all three,
//! which is why a game gives an NPC its pace through it, at spawn too.
//!
//! Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;

use crate::data::FeelingsSchema;
use crate::episodes::Episodes;
use crate::feelings::{Drives, GameTime, Moods, SettledAt, settle_to};
use crate::geography::Geography;
use crate::places::PlaceFeelings;

/// One multiplier, as it is kept: never below 0, and 1 if it isn't a finite number.
pub(crate) fn multiplier(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        1.0
    }
}

/// How fast an NPC's feelings fade, as multipliers on the documents' rates. A component.
///
/// Give it to an NPC with [`set_pace`], not by spawning or inserting it: on its own it reaches
/// only drives and moods.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    drives: f32,
    moods: f32,
    places: f32,
    memories: f32,
}

impl Component for Pace {}

impl Default for Pace {
    /// [`Pace::STEADY`].
    fn default() -> Self {
        Pace::STEADY
    }
}

impl Pace {
    /// The documents' rates: 1 for everything. What an NPC without a pace has.
    pub const STEADY: Pace = Pace {
        drives: 1.0,
        moods: 1.0,
        places: 1.0,
        memories: 1.0,
    };

    /// A pace from its four multipliers. One below 0 is taken as 0, and one that isn't a finite
    /// number as 1.
    pub fn new(drives: f32, moods: f32, places: f32, memories: f32) -> Pace {
        Pace {
            drives: multiplier(drives),
            moods: multiplier(moods),
            places: multiplier(places),
            memories: multiplier(memories),
        }
    }

    /// The multiplier on how fast its drives fade.
    pub fn drives(&self) -> f32 {
        self.drives
    }

    /// The multiplier on how fast its moods fade.
    pub fn moods(&self) -> f32 {
        self.moods
    }

    /// The multiplier on how fast its feelings about places fade.
    pub fn places(&self) -> f32 {
        self.places
    }

    /// The multiplier on how fast its memories fade.
    pub fn memories(&self) -> f32 {
        self.memories
    }
}

/// Gives an NPC a pace, or changes the one it has. It first brings the NPC's drives, moods, place
/// feelings and memories up to the world's game time at the old pace, so what has already faded
/// stays as it is and only the time from now on fades at the new one.
///
/// Settling a part needs what the part fades by: the [`GameTime`] resource for any of them, the
/// [`FeelingsSchema`] for drives and moods (an NPC with [`SettledAt`]), and the [`Geography`] for
/// [`PlaceFeelings`]. An NPC with none of those parts needs nothing.
///
/// False, with nothing changed, if the entity is gone or the world lacks something a part the NPC
/// has needs.
pub fn set_pace(world: &mut World, npc: Entity, pace: Pace) -> bool {
    if !world.contains(npc) {
        return false;
    }
    let old = world.get::<Pace>(npc).copied().unwrap_or_default();
    let now = world.resource::<GameTime>().map(|time| time.seconds);

    // Drives and moods, settled on copies first, so nothing is written unless everything can be.
    let mut feelings = None;
    if let Some(settled) = world.get::<SettledAt>(npc).copied() {
        let (Some(now), Some(schema)) = (now, world.resource::<FeelingsSchema>()) else {
            return false;
        };
        let mut settled = settled;
        let mut drives = world.get::<Drives>(npc).cloned();
        let mut moods = world.get::<Moods>(npc).cloned();
        settle_to(
            now,
            schema,
            old,
            &mut settled,
            drives.as_mut(),
            moods.as_mut(),
        );
        feelings = Some((settled, drives, moods));
    }
    let mut place_time = None;
    if world.get::<PlaceFeelings>(npc).is_some() {
        let (Some(now), Some(geography)) = (now, world.resource::<Geography>()) else {
            return false;
        };
        place_time = Some(geography.at(now));
    }
    if world.get::<Episodes>(npc).is_some() && now.is_none() {
        return false;
    }

    if let Some((settled, drives, moods)) = feelings {
        if let Some(held) = world.get_mut::<SettledAt>(npc) {
            *held = settled;
        }
        if let (Some(drives), Some(held)) = (drives, world.get_mut::<Drives>(npc)) {
            *held = drives;
        }
        if let (Some(moods), Some(held)) = (moods, world.get_mut::<Moods>(npc)) {
            *held = moods;
        }
    }
    if let (Some(at), Some(places)) = (place_time, world.get_mut::<PlaceFeelings>(npc)) {
        places.set_pace(pace.places, at);
    }
    if let (Some(now), Some(episodes)) = (now, world.get_mut::<Episodes>(npc)) {
        episodes.set_pace(pace.memories, now);
    }
    world.insert(npc, pace);
    true
}
