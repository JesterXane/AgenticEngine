//! The relationships part: how an NPC regards up to 32 others.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds relationships,
//! step 5"):
//! - **32 fixed slots in a component,** not ECS relation pairs. Each slot is the other's full
//!   entity handle with trust, affection and fear, so a newcomer that reuses a dead NPC's slot
//!   number is still a stranger.
//! - **Every value is from 0 to 1,** kept as 16 bits. A stranger is all zeros.
//! - **No fading:** only interactions, gossip and, later, consolidated episodes change a slot.
//! - **Eviction:** meeting a 33rd evicts the weakest slot.
//! - **Cold:** the component lives in a sparse set, as the ECS design has the cold part of a mind.
//!
//! The part's set is [`Part::Relationships`](crate::Part::Relationships). Details:
//! `docs/spec/minds.md`.

use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::message::Despawned;
use engine_ecs::query::{Has, Query};
use engine_ecs::signal::Asleep;

/// How many others an NPC can hold a relationship with.
pub const SLOTS: usize = 32;

/// An empty slot. No live entity has these bits: the ECS retires a slot number before its
/// generation reaches `u32::MAX` (`docs/spec/ecs.md`, "Entities").
const NOBODY: u64 = u64::MAX;

/// The largest stored value, standing for 1.
const FULL: f32 = 65_535.0;

/// How one NPC regards another: each value from 0 to 1, and all zeros for a stranger.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Regard {
    pub trust: f32,
    pub affection: f32,
    pub fear: f32,
}

/// A value from 0 to 1 as 16 bits. Anything that isn't a number becomes 0.
fn pack(value: f32) -> u16 {
    if value.is_nan() {
        0
    } else {
        (value.clamp(0.0, 1.0) * FULL).round() as u16
    }
}

fn unpack(stored: u16) -> f32 {
    f32::from(stored) / FULL
}

/// An NPC's relationships: up to [`SLOTS`] others, in the order they were made. 448 bytes.
///
/// A component, in a sparse set. The used slots come first, so an empty slot ends the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationships {
    who: [u64; SLOTS],
    felt: [[u16; 3]; SLOTS],
}

impl Component for Relationships {
    const STORAGE: Storage = Storage::Sparse;
}

impl Default for Relationships {
    fn default() -> Self {
        Relationships {
            who: [NOBODY; SLOTS],
            felt: [[0; 3]; SLOTS],
        }
    }
}

impl Relationships {
    /// How many relationships the NPC has.
    pub fn len(&self) -> usize {
        self.who
            .iter()
            .position(|&who| who == NOBODY)
            .unwrap_or(SLOTS)
    }

    /// Whether the NPC knows nobody.
    pub fn is_empty(&self) -> bool {
        self.who[0] == NOBODY
    }

    fn slot_of(&self, other: Entity) -> Option<usize> {
        let bits = other.to_bits();
        self.who[..self.len()].iter().position(|&who| who == bits)
    }

    fn regard_at(&self, slot: usize) -> Regard {
        let [trust, affection, fear] = self.felt[slot];
        Regard {
            trust: unpack(trust),
            affection: unpack(affection),
            fear: unpack(fear),
        }
    }

    /// How the NPC regards `other`, or nothing for a stranger.
    pub fn toward(&self, other: Entity) -> Option<Regard> {
        self.slot_of(other).map(|slot| self.regard_at(slot))
    }

    /// Every relationship, in the order they were made.
    pub fn iter(&self) -> impl Iterator<Item = (Entity, Regard)> + '_ {
        (0..self.len()).map(|slot| (Entity::from_bits(self.who[slot]), self.regard_at(slot)))
    }

    /// The weakest relationship: the least trust, affection and fear added together. Among equals
    /// it is the one held longest.
    pub fn weakest(&self) -> Option<Entity> {
        self.weakest_slot()
            .map(|slot| Entity::from_bits(self.who[slot]))
    }

    fn weakest_slot(&self) -> Option<usize> {
        let strength = |slot: usize| self.felt[slot].iter().map(|&v| u32::from(v)).sum::<u32>();
        // `min_by_key` keeps the first of equal minimums, which is the slot held longest.
        (0..self.len()).min_by_key(|&slot| strength(slot))
    }

    /// Sets how the NPC regards `other`. If `other` is new and every slot is taken, the weakest
    /// relationship is evicted to make room, and returned.
    pub fn set(&mut self, other: Entity, regard: Regard) -> Option<Entity> {
        let felt = [
            pack(regard.trust),
            pack(regard.affection),
            pack(regard.fear),
        ];
        if let Some(slot) = self.slot_of(other) {
            self.felt[slot] = felt;
            return None;
        }
        debug_assert_ne!(other.to_bits(), NOBODY, "not a live entity's handle");
        let evicted = if self.len() == SLOTS {
            let slot = self.weakest_slot().expect("a full list has a weakest slot");
            let evicted = Entity::from_bits(self.who[slot]);
            self.remove_slot(slot);
            Some(evicted)
        } else {
            None
        };
        let slot = self.len();
        self.who[slot] = other.to_bits();
        self.felt[slot] = felt;
        evicted
    }

    /// Adds `change` to how the NPC regards `other` (a negative value takes away), starting from
    /// a stranger's zeros if they hadn't met. Returns who was evicted to make room, if anyone.
    pub fn adjust(&mut self, other: Entity, change: Regard) -> Option<Entity> {
        let now = self.toward(other).unwrap_or_default();
        self.set(
            other,
            Regard {
                trust: now.trust + change.trust,
                affection: now.affection + change.affection,
                fear: now.fear + change.fear,
            },
        )
    }

    /// Forgets `other`. The rest keep their order. Returns whether there was anything to forget.
    pub fn forget(&mut self, other: Entity) -> bool {
        match self.slot_of(other) {
            Some(slot) => {
                self.remove_slot(slot);
                true
            }
            None => false,
        }
    }

    /// Keeps only the relationships `keep` says to, in their order.
    pub fn retain(&mut self, mut keep: impl FnMut(Entity) -> bool) {
        let mut slot = 0;
        while slot < self.len() {
            if keep(Entity::from_bits(self.who[slot])) {
                slot += 1;
            } else {
                self.remove_slot(slot);
            }
        }
    }

    /// Takes one slot out and closes the gap, so the used slots stay first and in order.
    fn remove_slot(&mut self, slot: usize) {
        let len = self.len();
        self.who.copy_within(slot + 1..len, slot);
        self.felt.copy_within(slot + 1..len, slot);
        self.who[len - 1] = NOBODY;
        self.felt[len - 1] = [0; 3];
    }
}

/// Makes every NPC, asleep or awake, forget the entities despawned since it last ran. It wakes
/// nobody, and does nothing on a step with no despawns.
///
/// A game adds it to a step phase, in the relationships set:
/// `forget_the_despawned.in_set(Part::Relationships.set_name())`.
pub fn forget_the_despawned(
    mut despawned: Despawned,
    mut npcs: Query<(&mut Relationships, Has<Asleep>)>,
) {
    let gone: Vec<Entity> = despawned.read().collect();
    if gone.is_empty() {
        return;
    }
    npcs.for_each(|(relationships, _asleep)| {
        relationships.retain(|who| !gone.contains(&who));
    });
}
