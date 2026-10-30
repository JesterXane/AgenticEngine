//! The fat-struct world (`DECISIONS.md`, "Phase 2 plan" and "World"): the game's own entity
//! struct, one per slot, in a growable array.
//!
//! - **Handles** are generational: a slot index plus the slot's generation, which goes up
//!   each time the slot is freed. A handle to a despawned entity reads as gone even after the
//!   slot is reused. A slot whose generation reaches `u32::MAX` is retired rather than wrap.
//! - **Despawn** is immediate; the freed slot can be reused by the next spawn.
//! - **Reuse:** the most recently freed slot first (a stack); with none free, the array grows.
//! - **Flags:** a `u64` per entity, named by the game's own constants, so kinds become flag
//!   combinations. `iter_matching(mask)` visits entities with every bit of `mask` set.
//! - **Iteration** is in slot order, so it is deterministic.

use crate::state_hash::{StateHash, StateHasher};

/// Refers to one entity; stale once that entity is despawned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle {
    index: u32,
    generation: u32,
}

impl Handle {
    pub fn index(self) -> u32 {
        self.index
    }

    pub fn generation(self) -> u32 {
        self.generation
    }
}

impl StateHash for Handle {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.index.hash_state(hasher);
        self.generation.hash_state(hasher);
    }
}

#[derive(Clone, Debug)]
struct Slot<E> {
    generation: u32,
    flags: u64,
    entity: Option<E>,
}

/// The game's entities of type `E`.
#[derive(Clone, Debug)]
pub struct World<E> {
    slots: Vec<Slot<E>>,
    /// Freed slot indices; the last is reused first.
    free: Vec<u32>,
    len: usize,
}

impl<E> Default for World<E> {
    fn default() -> Self {
        World {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }
}

fn matches(flags: u64, mask: u64) -> bool {
    flags & mask == mask
}

impl<E> World<E> {
    pub fn new() -> Self {
        Self::default()
    }

    /// A world with room for `capacity` entities before it first grows.
    pub fn with_capacity(capacity: usize) -> Self {
        World {
            slots: Vec::with_capacity(capacity),
            ..Self::default()
        }
    }

    /// Live entities.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn spawn(&mut self, entity: E, flags: u64) -> Handle {
        self.len += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.flags = flags;
            slot.entity = Some(entity);
            return Handle {
                index,
                generation: slot.generation,
            };
        }
        let index = u32::try_from(self.slots.len()).expect("more than u32::MAX entity slots");
        self.slots.push(Slot {
            generation: 0,
            flags,
            entity: Some(entity),
        });
        Handle {
            index,
            generation: 0,
        }
    }

    fn slot(&self, handle: Handle) -> Option<&Slot<E>> {
        self.slots
            .get(handle.index as usize)
            .filter(|s| s.generation == handle.generation && s.entity.is_some())
    }

    fn slot_mut(&mut self, handle: Handle) -> Option<&mut Slot<E>> {
        self.slots
            .get_mut(handle.index as usize)
            .filter(|s| s.generation == handle.generation && s.entity.is_some())
    }

    /// Removes the entity and frees its slot at once. `None` if the handle is stale.
    pub fn despawn(&mut self, handle: Handle) -> Option<E> {
        let slot = self.slot_mut(handle)?;
        let entity = slot.entity.take();
        slot.flags = 0;
        if slot.generation == u32::MAX {
            // Retired: reusing it would make a new handle equal to an old one.
        } else {
            slot.generation += 1;
            self.free.push(handle.index);
        }
        self.len -= 1;
        entity
    }

    pub fn contains(&self, handle: Handle) -> bool {
        self.slot(handle).is_some()
    }

    pub fn get(&self, handle: Handle) -> Option<&E> {
        self.slot(handle).and_then(|s| s.entity.as_ref())
    }

    pub fn get_mut(&mut self, handle: Handle) -> Option<&mut E> {
        self.slot_mut(handle).and_then(|s| s.entity.as_mut())
    }

    pub fn flags(&self, handle: Handle) -> Option<u64> {
        self.slot(handle).map(|s| s.flags)
    }

    /// Replaces the entity's flags; false if the handle is stale.
    pub fn set_flags(&mut self, handle: Handle, flags: u64) -> bool {
        match self.slot_mut(handle) {
            Some(slot) => {
                slot.flags = flags;
                true
            }
            None => false,
        }
    }

    /// Live entities in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (Handle, &E)> {
        self.iter_matching(0)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Handle, &mut E)> {
        self.iter_matching_mut(0)
    }

    /// Live entities with every bit of `mask` set, in slot order.
    pub fn iter_matching(&self, mask: u64) -> impl Iterator<Item = (Handle, &E)> {
        self.slots.iter().enumerate().filter_map(move |(i, s)| {
            let entity = s.entity.as_ref().filter(|_| matches(s.flags, mask))?;
            let handle = Handle {
                index: i as u32,
                generation: s.generation,
            };
            Some((handle, entity))
        })
    }

    pub fn iter_matching_mut(&mut self, mask: u64) -> impl Iterator<Item = (Handle, &mut E)> {
        self.slots.iter_mut().enumerate().filter_map(move |(i, s)| {
            let generation = s.generation;
            let entity = s.entity.as_mut().filter(|_| matches(s.flags, mask))?;
            let handle = Handle {
                index: i as u32,
                generation,
            };
            Some((handle, entity))
        })
    }

    /// Handles of live entities in slot order. Collect them to despawn while looping.
    pub fn handles(&self) -> impl Iterator<Item = Handle> {
        self.iter().map(|(h, _)| h)
    }
}

/// Every slot (generation, flags, and the entity if live), then the free stack, since it
/// decides future handles.
impl<E: StateHash> StateHash for World<E> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.slots.len() as u64).hash_state(hasher);
        for slot in &self.slots {
            slot.generation.hash_state(hasher);
            slot.flags.hash_state(hasher);
            slot.entity.is_some().hash_state(hasher);
            if let Some(entity) = &slot.entity {
                entity.hash_state(hasher);
            }
        }
        self.free.hash_state(hasher);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_at_the_last_generation_is_retired_not_reused() {
        let mut world = World::new();
        let a = world.spawn(1, 0);
        world.slots[0].generation = u32::MAX;
        let a = Handle {
            generation: u32::MAX,
            ..a
        };
        assert_eq!(world.despawn(a), Some(1));
        let b = world.spawn(2, 0);
        assert_eq!(b.index, 1, "slot 0 is retired");
        assert_eq!(world.get(a), None);
        assert_eq!(world.len(), 1);
    }
}
