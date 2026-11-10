//! Shared component values (`docs/design/ecs.md`, "Other storage classes"; `DECISIONS.md`, "ECS
//! shared components").
//!
//! Each `SharedComponent` type has a store of distinct values. A value handed in is deduplicated
//! against the store, and rows hold a small reference to it. An edit in place changes a value for
//! everyone sharing it, and leaves it separate even if it now equals another. Values stay until the
//! world drops.

use crate::component::{Component, SharedComponent};
use crate::fast_hash::FastMap;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// The number of distinct values of one type past which a lint warns that a game may be minting
/// new values (my judgment). Values are never freed, and a const value holds at least one chunk.
const LINT_VALUES: u32 = 1024;

/// A row's reference to a shared value, stored in a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedRef(pub(crate) u32);

impl Component for SharedRef {
    const INSTANCE: crate::component::Instance = crate::component::Instance::Skip;
}

fn hash_of<T: Hash>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The distinct values of one type.
struct Store<T> {
    values: Vec<T>,
    /// Which values have each hash, in the order they got it. Looked up, never iterated, so its
    /// order can't reach the simulation.
    by_hash: HashMap<u64, Vec<u32>>,
    linted: bool,
}

impl<T: SharedComponent> Store<T> {
    /// The reference to a value equal to this one, adding it if there is none.
    fn intern(&mut self, value: T) -> u32 {
        let hash = hash_of(&value);
        let bucket = self.by_hash.entry(hash).or_default();
        if let Some(found) = bucket.iter().find(|i| self.values[**i as usize] == value) {
            return *found;
        }
        let index = u32::try_from(self.values.len()).expect("under 2^32 shared values");
        bucket.push(index);
        self.values.push(value);
        index
    }

    /// Edits a value in place, refiling it under its new contents.
    fn update(&mut self, index: u32, edit: impl FnOnce(&mut T)) {
        let old = hash_of(&self.values[index as usize]);
        edit(&mut self.values[index as usize]);
        let new = hash_of(&self.values[index as usize]);
        if old != new {
            if let Some(bucket) = self.by_hash.get_mut(&old) {
                bucket.retain(|i| *i != index);
            }
            let bucket = self.by_hash.entry(new).or_default();
            // Kept in index order, so the first equal value found doesn't depend on edit history.
            let at = bucket.partition_point(|i| *i < index);
            bucket.insert(at, index);
        }
    }
}

/// Every shared component type's values.
#[derive(Default)]
pub struct SharedStores {
    /// Looked up by type, never iterated, so its order can't reach the simulation.
    stores: FastMap<TypeId, Box<dyn Any + Send + Sync>>,
    lints: Vec<String>,
}

impl std::fmt::Debug for SharedStores {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedStores")
            .field("types", &self.stores.len())
            .finish()
    }
}

impl SharedStores {
    fn store<T: SharedComponent>(&self) -> Option<&Store<T>> {
        self.stores
            .get(&TypeId::of::<T>())
            .and_then(|store| store.downcast_ref())
    }

    fn store_mut<T: SharedComponent>(&mut self) -> &mut Store<T> {
        self.stores
            .entry(TypeId::of::<T>())
            .or_insert_with(|| {
                Box::new(Store::<T> {
                    values: Vec::new(),
                    by_hash: HashMap::new(),
                    linted: false,
                })
            })
            .downcast_mut()
            .expect("stores are keyed by their type")
    }

    /// The reference to a value equal to this one, adding it if there is none. An equal value
    /// already here is kept, and this one dropped.
    pub fn intern<T: SharedComponent>(&mut self, value: T) -> SharedRef {
        let store = self.store_mut::<T>();
        let index = store.intern(value);
        if store.values.len() as u32 > LINT_VALUES && !store.linted {
            store.linted = true;
            self.lints.push(format!(
                "shared component `{}` has over {LINT_VALUES} distinct values; shared values are \
                 kept until the world drops, so a game minting new ones keeps growing",
                std::any::type_name::<T>()
            ));
        }
        SharedRef(index)
    }

    /// The value a reference names.
    pub fn get<T: SharedComponent>(&self, reference: SharedRef) -> Option<&T> {
        self.store::<T>()?.values.get(reference.0 as usize)
    }

    /// Edits a value for everyone sharing it.
    pub fn update<T: SharedComponent>(&mut self, reference: SharedRef, edit: impl FnOnce(&mut T)) {
        self.store_mut::<T>().update(reference.0, edit);
    }

    /// How many distinct values of `T` are stored.
    pub fn count<T: SharedComponent>(&self) -> u32 {
        self.store::<T>()
            .map_or(0, |store| store.values.len() as u32)
    }

    /// Warnings about stored values, for agents and tools.
    pub fn lints(&self) -> &[String] {
        &self.lints
    }
}
