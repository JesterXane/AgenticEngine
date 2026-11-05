//! One value per type, per world (`DECISIONS.md`, "ECS systems"). Any `Send + Sync + 'static` type can
//! be one, so a game should wrap a bare `u32` in its own type to keep it from another's.

use crate::fast_hash::FastMap;
use crate::storage::SyncCell;
use std::any::{Any, TypeId};

/// A world's resources, looked up and never iterated, so their order can't reach the simulation.
#[derive(Default)]
pub(crate) struct Resources {
    by_type: FastMap<TypeId, Box<dyn Any + Send + Sync>>,
    /// What's set, in the order first set, for lints.
    names: Vec<(TypeId, &'static str)>,
}

impl std::fmt::Debug for Resources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resources")
            .field("types", &self.by_type.len())
            .finish()
    }
}

impl Resources {
    /// Sets a resource, returning the old value.
    pub(crate) fn insert<T: Send + Sync + 'static>(&mut self, value: T) -> Option<T> {
        if let Some(cell) = self.cell_mut::<T>() {
            return Some(std::mem::replace(cell.get_mut(), value));
        }
        self.by_type
            .insert(TypeId::of::<T>(), Box::new(SyncCell::new(value)));
        self.names
            .push((TypeId::of::<T>(), std::any::type_name::<T>()));
        None
    }

    pub(crate) fn remove<T: Send + Sync + 'static>(&mut self) -> Option<T> {
        let boxed = self.by_type.remove(&TypeId::of::<T>())?;
        self.names.retain(|(id, _)| *id != TypeId::of::<T>());
        let cell = boxed.downcast::<SyncCell<T>>().ok()?;
        Some(cell.into_inner())
    }

    pub(crate) fn names(&self) -> &[(TypeId, &'static str)] {
        &self.names
    }

    pub(crate) fn contains(&self, id: TypeId) -> bool {
        self.by_type.contains_key(&id)
    }

    #[inline]
    pub(crate) fn cell<T: Send + Sync + 'static>(&self) -> Option<&SyncCell<T>> {
        self.by_type.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub(crate) fn cell_mut<T: Send + Sync + 'static>(&mut self) -> Option<&mut SyncCell<T>> {
        self.by_type.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }
}
