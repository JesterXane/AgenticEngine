//! A set of components spawned together: one component or a tuple of them.

use crate::archetype::GroupKey;
use crate::commands::{ConstItem, ItemRef, ItemStores, Pended, PerChunkItem, RowItem, SharedItem};
use crate::component::{
    ChunkComponent, Component, ComponentId, Components, SharedComponent, Storage,
};
use crate::entity::Entity;
use crate::error::EcsError;
use crate::shared::SharedStores;
use crate::sparse::SparseSets;
use crate::storage::RowWriter;
use std::any::TypeId;
use std::marker::PhantomData;

/// Marks an item with no column of its own, such as a tag.
pub(crate) const NO_COLUMN: u32 = u32::MAX;

/// One component in a bundle.
pub trait BundleItem: Send + Sync + 'static {
    /// Adds this item's id to `out`.
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError>;

    /// Before a chunk is chosen: files a const-shared value and adds it to the group key.
    fn prepare(&mut self, _: &Components, _: &mut SharedStores, _: &mut GroupKey) {}

    /// Writes this item's value in the next planned place.
    fn write(self, writer: &mut BundleWriter<'_, '_>);

    /// Files this item in a command buffer's waiting values.
    fn record(self, items: &mut ItemStores) -> ItemRef;
}

impl<T: Component> BundleItem for T {
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        let id = components.register::<T>()?;
        if T::STORAGE == Storage::Sparse {
            assert!(
                !components.is_sparse_in_bundle(id),
                "a bundle names `{}` twice",
                std::any::type_name::<T>()
            );
            components.mark_sparse_in_bundle(id);
        } else {
            out.push(id);
        }
        Ok(())
    }

    fn write(self, writer: &mut BundleWriter<'_, '_>) {
        if T::STORAGE == Storage::Sparse {
            writer.sparse.insert(writer.entity, self, writer.tick);
        } else {
            writer.put(self);
        }
    }

    fn record(self, items: &mut ItemStores) -> ItemRef {
        items.push(RowItem(self))
    }
}

/// Asks for a chunk component in a bundle: the entity's chunk then has one `T`, shared by its rows
/// and starting as the default.
#[derive(Debug)]
pub struct PerChunk<T>(PhantomData<fn() -> T>);

impl<T> PerChunk<T> {
    pub fn new() -> PerChunk<T> {
        PerChunk(PhantomData)
    }
}

impl<T> Default for PerChunk<T> {
    fn default() -> PerChunk<T> {
        PerChunk::new()
    }
}

impl<T: ChunkComponent> BundleItem for PerChunk<T> {
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        out.push(components.register_per_chunk::<T>()?);
        Ok(())
    }

    fn write(self, writer: &mut BundleWriter<'_, '_>) {
        writer.next += 1;
    }

    fn record(self, items: &mut ItemStores) -> ItemRef {
        items.push(PerChunkItem::<T>(PhantomData))
    }
}

/// Gives an entity a shared value in a bundle. Equal values are stored once, and each row holds a
/// reference to its value.
#[derive(Debug)]
pub struct Shared<T>(T);

impl<T> Shared<T> {
    pub fn new(value: T) -> Shared<T> {
        Shared(value)
    }
}

impl<T: SharedComponent> BundleItem for Shared<T> {
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        out.push(components.register_shared::<T>());
        Ok(())
    }

    fn write(self, writer: &mut BundleWriter<'_, '_>) {
        let reference = writer.shared.intern(self.0);
        writer.put(reference);
    }

    fn record(self, items: &mut ItemStores) -> ItemRef {
        items.push(SharedItem(Pended::Value(self.0)))
    }
}

/// Gives an entity a const-shared value in a bundle: the entity's chunk holds only rows with this
/// value, so a visit reads it once per chunk, and changing it moves the row to another chunk.
#[derive(Debug)]
pub struct ConstShared<T>(Option<T>);

impl<T> ConstShared<T> {
    pub fn new(value: T) -> ConstShared<T> {
        ConstShared(Some(value))
    }
}

impl<T: SharedComponent> BundleItem for ConstShared<T> {
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        out.push(components.register_const_shared::<T>());
        Ok(())
    }

    fn prepare(&mut self, components: &Components, stores: &mut SharedStores, key: &mut GroupKey) {
        let value = self.0.take().expect("a bundle is prepared once");
        let id = components
            .id_of(TypeId::of::<ConstShared<T>>())
            .expect("a bundle is registered before it is prepared");
        key.push((id, stores.intern(value).0));
    }

    fn write(self, writer: &mut BundleWriter<'_, '_>) {
        writer.next += 1;
    }

    fn record(self, items: &mut ItemStores) -> ItemRef {
        items.push(ConstItem(self.0))
    }
}

/// Writes a bundle's items in order, each to the column planned for it.
#[derive(Debug)]
pub struct BundleWriter<'a, 'b> {
    pub(crate) row: RowWriter<'a>,
    pub(crate) columns: &'b [u32],
    pub(crate) next: usize,
    pub(crate) shared: &'b mut SharedStores,
    pub(crate) sparse: &'b mut SparseSets,
    /// The entity being made, for sparse values, which are filed by entity.
    pub(crate) entity: Entity,
    /// The tick the new entity's components are added at.
    pub(crate) tick: u64,
}

impl BundleWriter<'_, '_> {
    fn put<T: 'static>(&mut self, value: T) {
        let column = self.columns[self.next];
        self.next += 1;
        if column != NO_COLUMN {
            self.row.write(column, value);
        }
    }
}

/// What [`crate::world::World::spawn`] takes.
pub trait Bundle: Send + Sync + 'static {
    /// The items' ids, in the order `write` writes them.
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError>;

    /// Before a chunk is chosen: files const-shared values and adds them to the group key.
    fn prepare(&mut self, components: &Components, stores: &mut SharedStores, key: &mut GroupKey);

    fn write(self, writer: &mut BundleWriter<'_, '_>);

    /// Files this bundle's items in a command buffer's waiting values, handing each to `out`.
    fn record(self, items: &mut ItemStores, out: &mut dyn FnMut(ItemRef));
}

impl<T: BundleItem> Bundle for T {
    fn register(components: &mut Components, out: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        T::register(components, out)
    }

    fn prepare(&mut self, components: &Components, stores: &mut SharedStores, key: &mut GroupKey) {
        BundleItem::prepare(self, components, stores, key);
    }

    fn write(self, writer: &mut BundleWriter<'_, '_>) {
        BundleItem::write(self, writer);
    }

    fn record(self, items: &mut ItemStores, out: &mut dyn FnMut(ItemRef)) {
        out(BundleItem::record(self, items));
    }
}

impl Bundle for () {
    fn register(_: &mut Components, _: &mut Vec<ComponentId>) -> Result<(), EcsError> {
        Ok(())
    }

    fn prepare(&mut self, _: &Components, _: &mut SharedStores, _: &mut GroupKey) {}

    fn write(self, _: &mut BundleWriter<'_, '_>) {}

    fn record(self, _: &mut ItemStores, _: &mut dyn FnMut(ItemRef)) {}
}

macro_rules! tuple_bundle {
    ($($name:ident $index:tt),+) => {
        impl<$($name: BundleItem),+> Bundle for ($($name,)+) {
            fn register(
                components: &mut Components,
                out: &mut Vec<ComponentId>,
            ) -> Result<(), EcsError> {
                $($name::register(components, out)?;)+
                Ok(())
            }

            fn prepare(
                &mut self,
                components: &Components,
                stores: &mut SharedStores,
                key: &mut GroupKey,
            ) {
                $(BundleItem::prepare(&mut self.$index, components, stores, key);)+
            }

            fn write(self, writer: &mut BundleWriter<'_, '_>) {
                $(BundleItem::write(self.$index, writer);)+
            }

            fn record(self, items: &mut ItemStores, out: &mut dyn FnMut(ItemRef)) {
                $(out(BundleItem::record(self.$index, items));)+
            }
        }
    };
}

tuple_bundle!(A 0);
tuple_bundle!(A 0, B 1);
tuple_bundle!(A 0, B 1, C 2);
tuple_bundle!(A 0, B 1, C 2, D 3);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10);
tuple_bundle!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11);
