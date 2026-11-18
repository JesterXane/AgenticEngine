//! An NPC's temperament: the multipliers its one personality trait puts on the rates and
//! strengths of its mind.
//!
//! Decided Nov 12 (`DECISIONS.md`, "Living Minds, a personality trait for each NPC", "the
//! personality trait: balance, the catalogue's home and the older traits" and "what a
//! personality trait may multiply: all twenty-six"):
//! - **One trait per NPC,** from a catalogue of 1,000, chosen when it is spawned.
//! - **A trait is twenty-six multipliers** ([`Rate`]), each multiplied with the game's own
//!   setting for that rate, and for the four fade rates with the game-set [`Pace`] too. 1 changes
//!   nothing.
//! - **Separate from the 16 trait values** an NPC already has ([`Traits`](crate::feelings::Traits)),
//!   which stay as they are. The name temperament is the builder's, so the two aren't confused.
//!
//! This module holds the multipliers and the component. The catalogue, and how a trait is drawn
//! at spawn and kept in balance, come once the owner has approved the method.
//!
//! Details: `docs/spec/minds.md`.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;

use crate::pace::{Pace, give, multiplier};

/// How many rates and strengths a trait multiplies.
pub const RATES: usize = 31;

/// One thing a trait may multiply, in the order the list was shown to the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rate {
    /// How fast its drives fade: hunger and the like come back sooner.
    DrivesFade,
    /// How fast its moods pass.
    MoodsFade,
    /// How fast its feelings about places wear off.
    PlacesFade,
    /// How fast its memories lose their intensity.
    MemoriesFade,
    /// How far a frightening event lowers its feeling about the place.
    Fright,
    /// How far a pleasant event raises its feeling about the place.
    Comfort,
    /// How much an event changes its moods.
    MoodSwing,
    /// How intense a memory an event leaves.
    Vividness,
    /// How much of a pushed-out memory settles into lasting feeling.
    Residue,
    /// How often it starts a chat.
    Talkativeness,
    /// How far it moves toward a speaker who feels worse about a place.
    Alarm,
    /// How far it moves toward a speaker who feels better about a place.
    Reassurance,
    /// How much its own frightening memory resists reassurance.
    HoldingOn,
    /// The least weight it gives anyone's word.
    StrangerTrust,
    /// How readily it picks someone it barely knows to talk to.
    StrangerWarmth,
    /// How far its regard for a third person moves toward a speaker's.
    Swayed,
    /// The chance it learns of what a speaker knows.
    News,
    /// How far off what it hears may be.
    Mishearing,
    /// How hard unmet drives push its choice.
    Urgency,
    /// How attractive doing nothing is.
    Idleness,
    /// How often it picks something other than its best-scoring option.
    Impulsiveness,
    /// How much its feeling about a place decides whether it goes there.
    PlacePull,
    /// How much distance counts against a choice.
    TravelReluctance,
    /// How much fear of a region makes it go round.
    RoadCaution,
    /// How much an action restores its drives.
    Satisfaction,
    /// How much an action changes its moods.
    ActionMood,
    /// How readily it takes a first opinion of someone from words alone (decided Nov 14,
    /// `DECISIONS.md`, "organic events, build 8"). The twenty-seventh, added after the list was
    /// shown, and outside the balance the catalogue keeps among the other twenty-six.
    Gullible,
    /// How readily it breaks off what it is doing for something else (decided Nov 15,
    /// `DECISIONS.md`, "restlessness"). The twenty-eighth, outside the balance as gullible is.
    Restlessness,
    /// How fast its sleep pressure builds while it is awake (routines build 5; decided Nov 18,
    /// "which dimensions move sleep"). This and the next two stand outside the balance too.
    SleepBuild,
    /// How fast its sleep pressure drains while it sleeps.
    SleepDrain,
    /// How far it leans toward evening: above 1 later, below 1 toward morning.
    Lateness,
}

impl Rate {
    /// Every rate, in order.
    pub const ALL: [Rate; RATES] = [
        Rate::DrivesFade,
        Rate::MoodsFade,
        Rate::PlacesFade,
        Rate::MemoriesFade,
        Rate::Fright,
        Rate::Comfort,
        Rate::MoodSwing,
        Rate::Vividness,
        Rate::Residue,
        Rate::Talkativeness,
        Rate::Alarm,
        Rate::Reassurance,
        Rate::HoldingOn,
        Rate::StrangerTrust,
        Rate::StrangerWarmth,
        Rate::Swayed,
        Rate::News,
        Rate::Mishearing,
        Rate::Urgency,
        Rate::Idleness,
        Rate::Impulsiveness,
        Rate::PlacePull,
        Rate::TravelReluctance,
        Rate::RoadCaution,
        Rate::Satisfaction,
        Rate::ActionMood,
        Rate::Gullible,
        Rate::Restlessness,
        Rate::SleepBuild,
        Rate::SleepDrain,
        Rate::Lateness,
    ];

    /// Its place in [`Rate::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// Its name in a trait catalogue.
    pub fn name(self) -> &'static str {
        match self {
            Rate::DrivesFade => "drives_fade",
            Rate::MoodsFade => "moods_fade",
            Rate::PlacesFade => "places_fade",
            Rate::MemoriesFade => "memories_fade",
            Rate::Fright => "fright",
            Rate::Comfort => "comfort",
            Rate::MoodSwing => "mood_swing",
            Rate::Vividness => "vividness",
            Rate::Residue => "residue",
            Rate::Talkativeness => "talkativeness",
            Rate::Alarm => "alarm",
            Rate::Reassurance => "reassurance",
            Rate::HoldingOn => "holding_on",
            Rate::StrangerTrust => "stranger_trust",
            Rate::StrangerWarmth => "stranger_warmth",
            Rate::Swayed => "swayed",
            Rate::News => "news",
            Rate::Mishearing => "mishearing",
            Rate::Urgency => "urgency",
            Rate::Idleness => "idleness",
            Rate::Impulsiveness => "impulsiveness",
            Rate::PlacePull => "place_pull",
            Rate::TravelReluctance => "travel_reluctance",
            Rate::RoadCaution => "road_caution",
            Rate::Satisfaction => "satisfaction",
            Rate::ActionMood => "action_mood",
            Rate::Gullible => "gullible",
            Rate::Restlessness => "restlessness",
            Rate::SleepBuild => "sleep_build",
            Rate::SleepDrain => "sleep_drain",
            Rate::Lateness => "lateness",
        }
    }

    /// The rate with this name, if there is one.
    pub fn named(name: &str) -> Option<Rate> {
        Rate::ALL.into_iter().find(|rate| rate.name() == name)
    }
}

/// A trait's multipliers, one for each rate. Each is 0 or more; 1 changes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Temper {
    values: [f32; RATES],
}

impl Default for Temper {
    /// [`Temper::NEUTRAL`].
    fn default() -> Self {
        Temper::NEUTRAL
    }
}

impl Temper {
    /// 1 for everything: the game's own settings, unchanged.
    pub const NEUTRAL: Temper = Temper {
        values: [1.0; RATES],
    };

    /// One multiplier.
    pub fn get(&self, rate: Rate) -> f32 {
        self.values[rate.index()]
    }

    /// This temper with one multiplier changed. Below 0 is taken as 0, and what isn't a finite
    /// number as 1.
    #[must_use]
    pub fn with(mut self, rate: Rate, value: f32) -> Temper {
        self.values[rate.index()] = multiplier(value);
        self
    }

    /// Its four fade multipliers: drives, moods, places, memories.
    pub(crate) fn fades(&self) -> [f32; 4] {
        [
            self.get(Rate::DrivesFade),
            self.get(Rate::MoodsFade),
            self.get(Rate::PlacesFade),
            self.get(Rate::MemoriesFade),
        ]
    }
}

/// A trait's number in the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TraitId(pub u16);

/// An NPC's temperament: which trait it has, and that trait's multipliers. A component, 112
/// bytes.
///
/// Give it to an NPC with [`set_temperament`], not by spawning or inserting it: its fade
/// multipliers live with the NPC's pace, in the parts that fade.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Temperament {
    which: TraitId,
    temper: Temper,
}

impl Component for Temperament {}

impl Temperament {
    pub fn new(which: TraitId, temper: Temper) -> Temperament {
        Temperament { which, temper }
    }

    /// Which trait of the catalogue it is.
    pub fn which(&self) -> TraitId {
        self.which
    }

    pub fn temper(&self) -> &Temper {
        &self.temper
    }

    /// One of its multipliers.
    pub fn get(&self, rate: Rate) -> f32 {
        self.temper.get(rate)
    }
}

/// One multiplier of an NPC that may have no temperament: 1 for one with none.
pub(crate) fn of(temperament: Option<&Temperament>, rate: Rate) -> f32 {
    temperament.map_or(1.0, |held| held.get(rate))
}

/// How an event's change to a place feeling lands on an NPC: a frightening change by its
/// [`Rate::Fright`], a pleasant one by its [`Rate::Comfort`].
pub(crate) fn felt(temperament: Option<&Temperament>, change: f32) -> f32 {
    let rate = if change < 0.0 {
        Rate::Fright
    } else {
        Rate::Comfort
    };
    change * of(temperament, rate)
}

/// Gives an NPC its temperament, or changes it. Like [`set_pace`](crate::pace::set_pace), it
/// first brings the NPC's drives, moods, place feelings and memories up to the world's game time
/// at the rates they had, so what has already faded stays as it is. The pace the game set is
/// kept, and the two multiply.
///
/// False, with nothing changed, if the entity is gone or the world lacks something a part the NPC
/// has needs to be settled (see [`set_pace`](crate::pace::set_pace)).
pub fn set_temperament(world: &mut World, npc: Entity, temperament: Temperament) -> bool {
    let pace = world.get::<Pace>(npc).copied().unwrap_or_default();
    if !give(world, npc, pace.with_trait(temperament.temper.fades())) {
        return false;
    }
    world.insert(npc, temperament);
    true
}
