//! Sparse sets, for components added and removed often (`docs/design/ecs.md`, "Other storage
//! classes"): a dense array of values plus a paged index from entity slot to dense position, so
//! adding and removing are O(1) and never move the entity's row.
//!
//! Iteration is over the dense array, whose order comes from swap-remove, so it's deterministic.

use crate::component::Component;
use crate::entity::Entity;
use crate::fast_hash::FastMap;
use std::any::{Any, TypeId};

/// Slots per page of the index, so a set touching few slots allocates few pages (my judgment).
const PAGE_SLOTS: usize = 4096;

/// One component type's values.
pub struct SparseSet<T> {
    /// Per page, per slot: the dense position plus one, or 0 for none.
    pages: Vec<Option<Box<[u32; PAGE_SLOTS]>>>,
    entities: Vec<Entity>,
    values: Vec<T>,
}

impl<T> SparseSet<T> {
    fn new() -> SparseSet<T> {
        SparseSet {
            pages: Vec::new(),
            entities: Vec::new(),
            values: Vec::new(),
        }
    }

    fn position(&self, entity: Entity) -> Option<usize> {
        let slot = entity.index() as usize;
        let page = self.pages.get(slot / PAGE_SLOTS)?.as_ref()?;
        let position = (page[slot % PAGE_SLOTS] as usize).checked_sub(1)?;
        // A slot's entity is removed before the slot is reused, so this always holds for a handle
        // the world has checked; comparing costs little and guards the rest.
        (self.entities[position] == entity).then_some(position)
    }

    fn set_position(&mut self, entity: Entity, plus_one: u32) {
        let slot = entity.index() as usize;
        let page = slot / PAGE_SLOTS;
        if self.pages.len() <= page {
            self.pages.resize_with(page + 1, || None);
        }
        let page = self.pages[page].get_or_insert_with(|| Box::new([0; PAGE_SLOTS]));
        page[slot % PAGE_SLOTS] = plus_one;
    }

    /// Adds or replaces a value, returning the old one.
    fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        if let Some(position) = self.position(entity) {
            return Some(std::mem::replace(&mut self.values[position], value));
        }
        self.entities.push(entity);
        self.values.push(value);
        let plus_one = u32::try_from(self.values.len()).expect("under 2^32 sparse values");
        self.set_position(entity, plus_one);
        None
    }

    fn remove(&mut self, entity: Entity) -> Option<T> {
        let position = self.position(entity)?;
        self.set_position(entity, 0);
        self.entities.swap_remove(position);
        let value = self.values.swap_remove(position);
        if let Some(moved) = self.entities.get(position).copied() {
            self.set_position(moved, position as u32 + 1);
        }
        Some(value)
    }
}

impl<T> SparseSet<T> {
    /// A pointer to an entity's value, for a query reading rows. It goes through a shared reference
    /// and takes no reference to the values, so other rows' borrows stay valid.
    pub(crate) fn value_ptr(&self, entity: Entity) -> Option<*const T> {
        let position = self.position(entity)?;
        Some(self.values.as_ptr().wrapping_add(position))
    }

    /// A pointer to an entity's value, for a query writing rows. It takes no reference to the values,
    /// so other rows' borrows stay valid.
    pub(crate) fn value_ptr_mut(&mut self, entity: Entity) -> Option<*mut T> {
        let position = self.position(entity)?;
        Some(self.values.as_mut_ptr().wrapping_add(position))
    }
}

/// A set with its type erased, so despawn can reach every set.
trait AnySet: Send + Sync {
    /// Removes and drops an entity's value, if it has one.
    fn discard(&mut self, entity: Entity);

    /// Whether an entity has a value.
    fn contains(&self, entity: Entity) -> bool;

    fn as_any(&self) -> &dyn Any;

    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Component> AnySet for SparseSet<T> {
    fn discard(&mut self, entity: Entity) {
        self.remove(entity);
    }

    fn contains(&self, entity: Entity) -> bool {
        self.position(entity).is_some()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Every sparse component type's values.
#[derive(Default)]
pub struct SparseSets {
    /// In first-use order, which is the order a despawn drops them in.
    sets: Vec<Box<dyn AnySet>>,
    /// Looked up, never iterated, so its order can't reach the simulation.
    by_type: FastMap<TypeId, usize>,
}

impl std::fmt::Debug for SparseSets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SparseSets")
            .field("types", &self.sets.len())
            .finish()
    }
}

impl SparseSets {
    fn set<T: Component>(&self) -> Option<&SparseSet<T>> {
        let index = *self.by_type.get(&TypeId::of::<T>())?;
        self.sets[index].as_any().downcast_ref()
    }

    fn existing_mut<T: Component>(&mut self) -> Option<&mut SparseSet<T>> {
        let index = *self.by_type.get(&TypeId::of::<T>())?;
        self.sets[index].as_any_mut().downcast_mut()
    }

    fn set_mut<T: Component>(&mut self) -> &mut SparseSet<T> {
        let index = *self.by_type.entry(TypeId::of::<T>()).or_insert_with(|| {
            self.sets.push(Box::new(SparseSet::<T>::new()));
            self.sets.len() - 1
        });
        self.sets[index]
            .as_any_mut()
            .downcast_mut()
            .expect("sets are keyed by their type")
    }

    /// A pointer to the set of `T` for reading, or null if it has never held a value.
    pub(crate) fn raw_set<T: Component>(&self) -> *const SparseSet<T> {
        match self.set::<T>() {
            Some(set) => set,
            None => std::ptr::null(),
        }
    }

    /// A pointer to the set of `T` for writing, or null if it has never held a value.
    pub(crate) fn raw_set_mut<T: Component>(&mut self) -> *mut SparseSet<T> {
        match self.existing_mut::<T>() {
            Some(set) => set,
            None => std::ptr::null_mut(),
        }
    }

    /// Adds or replaces an entity's value, returning the old one.
    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) -> Option<T> {
        self.set_mut::<T>().insert(entity, value)
    }

    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        self.existing_mut::<T>()?.remove(entity)
    }

    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        let set = self.set::<T>()?;
        set.position(entity).map(|position| &set.values[position])
    }

    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        let set = self.existing_mut::<T>()?;
        let position = set.position(entity)?;
        Some(&mut set.values[position])
    }

    /// How many entities have a value of `T`.
    pub fn count<T: Component>(&self) -> u32 {
        self.set::<T>().map_or(0, |set| set.values.len() as u32)
    }

    /// Visits every value, in the dense array's order.
    pub fn for_each<T: Component>(&mut self, mut visit: impl FnMut(Entity, &mut T)) {
        if let Some(set) = self.existing_mut::<T>() {
            for (entity, value) in set.entities.iter().zip(&mut set.values) {
                visit(*entity, value);
            }
        }
    }

    /// Whether an entity has a value of the sparse type with this id, with the type erased.
    pub(crate) fn contains_erased(&self, type_id: TypeId, entity: Entity) -> bool {
        self.by_type
            .get(&type_id)
            .is_some_and(|index| self.sets[*index].contains(entity))
    }

    /// Removes and drops an entity's values, for a despawn. This looks at every sparse type, so a
    /// despawn's cost grows with how many there are.
    pub fn discard(&mut self, entity: Entity) {
        for set in &mut self.sets {
            set.discard(entity);
        }
    }
}
