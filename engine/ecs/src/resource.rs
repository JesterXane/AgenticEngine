//! One value per type, per world (`DECISIONS.md`, "ECS systems"). Any `Send + Sync + 'static` type can
//! be one, so a game should wrap a bare `u32` in its own type to keep it from another's. Each has a
//! change tick, so a system can ask whether it changed since it last ran (`DECISIONS.md`, "ECS change
//! ticks, step 1").

use crate::fast_hash::FastMap;
use crate::storage::SyncCell;
use std::any::{Any, TypeId};

/// A resource's value and the tick it last changed at.
pub(crate) struct ResourceCell<T> {
    value: SyncCell<T>,
    changed: SyncCell<u64>,
}

impl<T> ResourceCell<T> {
    #[inline]
    pub(crate) fn shared(&self) -> &T {
        self.value.shared()
    }

    /// The value to change, recording a change at `tick`.
    ///
    /// Safe to call only from within the crate, whose callers keep this condition: nothing else reaches
    /// this resource while the result lives, since a schedule's build gave this system the only write
    /// access and kept readers away from it.
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub(crate) fn exclusive(&self, tick: u64) -> &mut T {
        let changed = self.changed.exclusive();
        *changed = (*changed).max(tick);
        self.value.exclusive()
    }

    /// The tick it last changed at.
    #[inline]
    pub(crate) fn changed(&self) -> u64 {
        *self.changed.shared()
    }

    fn get_mut(&mut self, tick: u64) -> &mut T {
        let changed = self.changed.get_mut();
        *changed = (*changed).max(tick);
        self.value.get_mut()
    }
}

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
    /// Sets a resource at `tick`, returning the old value. Setting is a change.
    pub(crate) fn insert<T: Send + Sync + 'static>(&mut self, value: T, tick: u64) -> Option<T> {
        if let Some(cell) = self.cell_mut::<T>() {
            return Some(std::mem::replace(cell.get_mut(tick), value));
        }
        self.by_type.insert(
            TypeId::of::<T>(),
            Box::new(ResourceCell {
                value: SyncCell::new(value),
                changed: SyncCell::new(tick),
            }),
        );
        self.names
            .push((TypeId::of::<T>(), std::any::type_name::<T>()));
        None
    }

    pub(crate) fn remove<T: Send + Sync + 'static>(&mut self) -> Option<T> {
        let boxed = self.by_type.remove(&TypeId::of::<T>())?;
        self.names.retain(|(id, _)| *id != TypeId::of::<T>());
        let cell = boxed.downcast::<ResourceCell<T>>().ok()?;
        Some(cell.value.into_inner())
    }

    pub(crate) fn names(&self) -> &[(TypeId, &'static str)] {
        &self.names
    }

    pub(crate) fn contains(&self, id: TypeId) -> bool {
        self.by_type.contains_key(&id)
    }

    #[inline]
    pub(crate) fn cell<T: Send + Sync + 'static>(&self) -> Option<&ResourceCell<T>> {
        self.by_type.get(&TypeId::of::<T>())?.downcast_ref()
    }

    fn cell_mut<T: Send + Sync + 'static>(&mut self) -> Option<&mut ResourceCell<T>> {
        self.by_type.get_mut(&TypeId::of::<T>())?.downcast_mut()
    }

    /// A resource to change, recording a change at `tick`.
    pub(crate) fn get_mut<T: Send + Sync + 'static>(&mut self, tick: u64) -> Option<&mut T> {
        Some(self.cell_mut::<T>()?.get_mut(tick))
    }
}
