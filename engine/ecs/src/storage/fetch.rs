//! Borrowing several of a chunk's columns at once, some of them mutably. Phase 1's queries build
//! on this.

use super::chunk::{Chunk, ChunkLayout};
use crate::component::Component;
use crate::entity::Entity;
use std::any::TypeId;
use std::ptr::NonNull;

/// One column in a visit: `&T` reads it and `&mut T` writes it.
pub trait ChunkParam {
    /// What the visitor gets: a slice of the column's live values.
    type Item<'a>;

    fn type_id() -> TypeId;

    /// # Safety
    ///
    /// `chunk` is a live block, column `index` of `layout` holds this type, and no other live
    /// borrow overlaps the column for `'a`.
    unsafe fn slice<'a>(
        chunk: NonNull<u8>,
        layout: &ChunkLayout,
        index: u32,
        len: usize,
    ) -> Self::Item<'a>;
}

impl<T: Component> ChunkParam for &T {
    type Item<'a> = &'a [T];

    fn type_id() -> TypeId {
        TypeId::of::<T>()
    }

    unsafe fn slice<'a>(
        chunk: NonNull<u8>,
        layout: &ChunkLayout,
        index: u32,
        len: usize,
    ) -> &'a [T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: the caller promises a live block and no overlapping borrow; the type was
        // checked; rows `0..len` are initialized; the offset meets `T`'s alignment.
        unsafe {
            std::slice::from_raw_parts(chunk.as_ptr().add(column.offset() as usize).cast(), len)
        }
    }
}

impl<T: Component> ChunkParam for &mut T {
    type Item<'a> = &'a mut [T];

    fn type_id() -> TypeId {
        TypeId::of::<T>()
    }

    unsafe fn slice<'a>(
        chunk: NonNull<u8>,
        layout: &ChunkLayout,
        index: u32,
        len: usize,
    ) -> &'a mut [T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: as for `&T`, and the caller promises the borrow is the only one of the column.
        unsafe {
            std::slice::from_raw_parts_mut(chunk.as_ptr().add(column.offset() as usize).cast(), len)
        }
    }
}

/// The columns one visit borrows: a single [`ChunkParam`] or a tuple of them.
pub trait ChunkFetch {
    type Item<'a>;

    /// Each column's type, in the order `fetch` expects its column numbers.
    fn type_ids(out: &mut Vec<TypeId>);

    /// The chunk's entities and the named columns. Panics if a column is named twice.
    fn fetch<'a>(
        chunk: &'a mut Chunk,
        layout: &'a ChunkLayout,
        columns: &[u32],
    ) -> (&'a [Entity], Self::Item<'a>);
}

fn assert_distinct(columns: &[u32]) {
    for (i, column) in columns.iter().enumerate() {
        assert!(
            !columns[..i].contains(column),
            "a visit names one component twice, which would alias its column"
        );
    }
}

impl<P: ChunkParam> ChunkFetch for P {
    type Item<'a> = P::Item<'a>;

    fn type_ids(out: &mut Vec<TypeId>) {
        out.push(P::type_id());
    }

    fn fetch<'a>(
        chunk: &'a mut Chunk,
        layout: &'a ChunkLayout,
        columns: &[u32],
    ) -> (&'a [Entity], P::Item<'a>) {
        let len = chunk.len() as usize;
        let base = chunk.base();
        let entities = chunk.entities(layout);
        // SAFETY: `chunk` is live and borrowed mutably for `'a`, and the entity array doesn't
        // overlap any column, so this is the column's only borrow.
        (entities, unsafe { P::slice(base, layout, columns[0], len) })
    }
}

macro_rules! tuple_fetch {
    ($($name:ident $index:tt),+) => {
        impl<$($name: ChunkParam),+> ChunkFetch for ($($name,)+) {
            type Item<'a> = ($($name::Item<'a>,)+);

            fn type_ids(out: &mut Vec<TypeId>) {
                $(out.push($name::type_id());)+
            }

            fn fetch<'a>(
                chunk: &'a mut Chunk,
                layout: &'a ChunkLayout,
                columns: &[u32],
            ) -> (&'a [Entity], Self::Item<'a>) {
                assert_distinct(columns);
                let len = chunk.len() as usize;
                let base = chunk.base();
                let entities = chunk.entities(layout);
                // SAFETY: `chunk` is live and borrowed mutably for `'a`; the columns were just
                // checked to be distinct and don't overlap each other or the entity array, so
                // each slice is its column's only borrow.
                (entities, ($(unsafe { $name::slice(base, layout, columns[$index], len) },)+))
            }
        }
    };
}

tuple_fetch!(A 0);
tuple_fetch!(A 0, B 1);
tuple_fetch!(A 0, B 1, C 2);
tuple_fetch!(A 0, B 1, C 2, D 3);
tuple_fetch!(A 0, B 1, C 2, D 3, E 4);
tuple_fetch!(A 0, B 1, C 2, D 3, E 4, F 5);
tuple_fetch!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple_fetch!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);
