//! The choice trace (`DECISIONS.md`, "Living Minds mind inspector, step 15"): an NPC's last four
//! choices, each with its four likeliest candidates and their chances, for the mind inspector's
//! "last intents with their probabilities".
//!
//! - **Every NPC records, always** (the owner's choice): a game gives each NPC a [`ChoiceTrace`]
//!   at spawn, and [`decide`](crate::decisions::decide) fills it on every choice, in release
//!   builds too. As with every part, an NPC without the component simply isn't traced.
//! - **It changes nothing about what is chosen:** the chances are worked out after the draw, and
//!   no draw is made for them.
//! - **296 bytes an NPC,** in a sparse set, so it doesn't thin the chunks the hot systems visit.
//!   A chance is kept in 16 bits, which is exact to about a 65,000th.

use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;

use crate::affordances::AffordanceId;
use crate::decisions::{Candidate, Choice};
use crate::geography::RegionId;

/// How many choices a trace keeps.
pub const TRACED_CHOICES: usize = 4;
/// How many of a choice's likeliest candidates are kept.
pub const TRACED_CANDIDATES: usize = 4;

/// One candidate as a choice saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Considered {
    pub choice: Choice,
    /// Its chance of being drawn, from 0 to 1: its intent's chance times its own among that
    /// intent's targets.
    pub chance: f32,
}

/// One choice an NPC made.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    /// The game time it was made.
    pub when: f64,
    /// What was drawn, with the chance it had.
    pub chose: Considered,
    /// The likeliest candidates, likeliest first: up to [`TRACED_CANDIDATES`].
    pub likeliest: Vec<Considered>,
    /// How many candidates there were in all.
    pub candidates: usize,
}

/// The stored form's code for idling, where an affordance's number would be.
const IDLE: u16 = u16::MAX;
/// The stored form's code for a journey.
const GO: u16 = u16::MAX - 1;
/// A chance of 1, stored.
const CERTAIN: f32 = 65_535.0;

/// A candidate in 12 bytes: what it is, its two numbers, and its chance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Packed {
    /// An entity's index, or a journey's destination.
    a: u32,
    /// An entity's generation, or a journey's next region.
    b: u32,
    /// An affordance's number, [`IDLE`] or [`GO`].
    what: u16,
    /// The chance, out of [`CERTAIN`].
    chance: u16,
}

impl Packed {
    fn store(choice: Choice, chance: f32) -> Packed {
        let (a, b, what) = match choice {
            Choice::Idle => (0, 0, IDLE),
            Choice::Go { to, next } => (u32::from(to.0), u32::from(next.0), GO),
            Choice::Do { affordance, target } => {
                let bits = target.to_bits();
                ((bits >> 32) as u32, bits as u32, affordance.0)
            }
        };
        let chance = if chance.is_nan() { 0.0 } else { chance };
        Packed {
            a,
            b,
            what,
            chance: (chance.clamp(0.0, 1.0) * CERTAIN).round() as u16,
        }
    }

    fn considered(self) -> Considered {
        let choice = match self.what {
            IDLE => Choice::Idle,
            GO => Choice::Go {
                to: RegionId(self.a as u8),
                next: RegionId(self.b as u8),
            },
            affordance => Choice::Do {
                affordance: AffordanceId(affordance),
                target: Entity::from_bits(u64::from(self.a) << 32 | u64::from(self.b)),
            },
        };
        Considered {
            choice,
            chance: f32::from(self.chance) / CERTAIN,
        }
    }
}

/// A choice in 72 bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Slot {
    when: f64,
    chose: Packed,
    likeliest: [Packed; TRACED_CANDIDATES],
    /// How many of `likeliest` are filled.
    kept: u8,
    /// How many candidates there were, up to what 16 bits hold.
    candidates: u16,
}

/// An NPC's last choices, for the mind inspector. A component, in a sparse set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChoiceTrace {
    /// The choices kept, in a ring.
    slots: [Slot; TRACED_CHOICES],
    /// Where the next choice goes.
    next: u8,
    /// How many are kept.
    len: u8,
}

impl Component for ChoiceTrace {
    const STORAGE: Storage = Storage::Sparse;
}

impl ChoiceTrace {
    /// How many choices are kept: up to [`TRACED_CHOICES`].
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Records a choice made at game time `when`: what was drawn from `candidates`, and each
    /// candidate's chance, in the same order ([`chances`](crate::decisions::chances)). The
    /// oldest choice gives way once [`TRACED_CHOICES`] are kept.
    pub fn record(&mut self, when: f64, chose: Choice, candidates: &[Candidate], chances: &[f32]) {
        let chance_of = |at: usize| chances.get(at).copied().unwrap_or(0.0);
        let drawn = candidates
            .iter()
            .position(|candidate| candidate.choice == chose)
            .map_or(0.0, chance_of);

        // The likeliest few, likeliest first; among equals, the earlier candidate.
        let mut likeliest = [Packed::default(); TRACED_CANDIDATES];
        let mut kept_chances = [f32::NEG_INFINITY; TRACED_CANDIDATES];
        let mut kept = 0;
        for (at, candidate) in candidates.iter().enumerate() {
            let chance = chance_of(at);
            let place = kept_chances[..kept]
                .iter()
                .position(|&held| chance > held)
                .unwrap_or(kept);
            if place == TRACED_CANDIDATES {
                continue;
            }
            let last = kept.min(TRACED_CANDIDATES - 1);
            likeliest.copy_within(place..last, place + 1);
            kept_chances.copy_within(place..last, place + 1);
            likeliest[place] = Packed::store(candidate.choice, chance);
            kept_chances[place] = chance;
            kept = (kept + 1).min(TRACED_CANDIDATES);
        }

        self.slots[usize::from(self.next)] = Slot {
            when,
            chose: Packed::store(chose, drawn),
            likeliest,
            kept: kept as u8,
            candidates: candidates.len().min(usize::from(u16::MAX)) as u16,
        };
        self.next = (self.next + 1) % TRACED_CHOICES as u8;
        self.len = (self.len + 1).min(TRACED_CHOICES as u8);
    }

    /// The choices kept, newest first.
    pub fn iter(&self) -> impl Iterator<Item = Chosen> + '_ {
        (1..=self.len()).map(|back| {
            let at = (usize::from(self.next) + TRACED_CHOICES - back) % TRACED_CHOICES;
            let slot = &self.slots[at];
            Chosen {
                when: slot.when,
                chose: slot.chose.considered(),
                likeliest: slot.likeliest[..usize::from(slot.kept)]
                    .iter()
                    .map(|packed| packed.considered())
                    .collect(),
                candidates: usize::from(slot.candidates),
            }
        })
    }
}
