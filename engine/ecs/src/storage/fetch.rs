//! Reaching a chunk's rows for a query: what a query can ask for, and the row iterator. The unsafe
//! part of [`crate::query`], which holds the safe interface.
//!
//! A [`QueryData`] term is `&T`, `&mut T`, `Option<term>`, `Entity`, `Has<T>` or a tuple of them. A
//! [`QueryFilter`] is `With<T>`, `Without<T>`, `Disabled<T>` or a tuple of them. A row whose enableable
//! component is off counts as not having it, so `&T` and `With<T>` skip it and `Without<T>` keeps it.
//! [`ChunkRef`] and [`ChunkMut`] sit with the filters: they declare a chunk's per-chunk value and keep
//! every row.

use super::chunk::{Chunk, ChunkLayout};
use crate::component::{ChunkComponent, Component, ComponentId, Components, Storage};
use crate::entity::Entity;
use crate::sparse::{SparseSet, SparseSets};
use std::marker::PhantomData;
use std::ptr::NonNull;

/// What a query touches and which archetypes it can match, gathered when it is built.
#[derive(Clone, Debug, Default)]
pub struct Terms {
    pub(crate) reads: Vec<ComponentId>,
    pub(crate) writes: Vec<ComponentId>,
    /// An archetype must have these.
    pub(crate) required: Vec<ComponentId>,
    /// An archetype must not have these.
    pub(crate) excluded: Vec<ComponentId>,
    /// A row must have these, on: they are sparse or enableable, so an archetype can't say.
    pub(crate) row_on: Vec<ComponentId>,
    /// A row must lack these, or have them off.
    pub(crate) row_off: Vec<ComponentId>,
    /// A row must have these, off.
    pub(crate) row_disabled: Vec<ComponentId>,
}

/// Registers a component for a query. Panics if it can never be stored.
fn register<T: Component>(components: &mut Components) -> ComponentId {
    match components.register::<T>() {
        Ok(id) => id,
        Err(error) => panic!("{error}"),
    }
}

/// Where a component is in one archetype, worked out once per archetype.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    column: Option<u32>,
    mask: Option<u32>,
    has: bool,
}

fn slot_of(id: ComponentId, layout: &ChunkLayout, has: bool) -> Slot {
    Slot {
        column: layout.column_of(id),
        mask: layout.enable_of(id),
        has,
    }
}

/// One chunk, as a query reaches it.
#[derive(Debug)]
pub struct FetchContext<'w> {
    block: NonNull<u8>,
    layout: &'w ChunkLayout,
    sparse: &'w SparseSets,
}

impl<'w> FetchContext<'w> {
    /// Holds the chunk's block and the world's sparse sets for one visit. Reaching them later is
    /// what's unsafe.
    pub fn new(chunk: &Chunk, layout: &'w ChunkLayout, sparse: &'w SparseSets) -> Self {
        FetchContext {
            block: chunk.base(),
            layout,
            sparse,
        }
    }

    fn mask_words(&self, slot: Slot) -> *const u64 {
        match slot.mask {
            Some(mask) => {
                // SAFETY: the mask index comes from this layout, so the words lie in this block.
                unsafe {
                    self.block
                        .as_ptr()
                        .add(self.layout.mask_offset(mask) as usize)
                        .cast::<u64>()
                }
            }
            None => std::ptr::null(),
        }
    }

    /// The typed start of a column, or a dangling pointer for a tag, which reads no bytes.
    fn column_start<T: Component>(&self, slot: Slot) -> *mut T {
        match slot.column {
            Some(column) => {
                let column = self.layout.checked_column::<T>(column);
                // SAFETY: the column's offset comes from this layout, so it lies in this block.
                unsafe {
                    self.block
                        .as_ptr()
                        .add(column.offset() as usize)
                        .cast::<T>()
                }
            }
            None => NonNull::<T>::dangling().as_ptr(),
        }
    }

    /// The sparse set of `T`, or null if it has never held a value.
    fn sparse_set<T: Component>(&self) -> *const SparseSet<T> {
        self.sparse.raw_set::<T>()
    }
}

/// Reads a bit from a chunk's mask words. Null words mean the component has no mask, so it's on.
///
/// # Safety
///
/// `words` is null or covers `row`.
#[inline]
unsafe fn bit_on(words: *const u64, row: usize) -> bool {
    if words.is_null() {
        return true;
    }
    // SAFETY: the caller promises the words cover this row.
    let word = unsafe { words.add(row / 64).read() };
    word >> (row % 64) & 1 == 1
}

/// What one row can be asked for.
///
/// # Safety
///
/// [`QueryData::declare`] must name everything [`QueryData::row`] reaches, since a query's aliasing
/// check trusts it.
pub unsafe trait QueryData {
    /// What a row gives the visitor.
    type Row<'a>;
    /// The registered ids this term needs.
    type Ids: Copy + Send + Sync;
    /// Where this term is in one archetype.
    type Cached: Clone + Send + Sync;
    /// This term's pointers into one chunk.
    type Fetch<'a>;

    fn ids(components: &mut Components) -> Self::Ids;

    /// Adds what this term reads and writes, and what an archetype must have.
    fn declare(ids: Self::Ids, terms: &mut Terms);

    /// Whether an archetype with this signature can give this term. Used by `Option`.
    fn matches(ids: Self::Ids, has: &dyn Fn(ComponentId) -> bool) -> bool;

    fn cache(
        ids: Self::Ids,
        layout: &ChunkLayout,
        has: &dyn Fn(ComponentId) -> bool,
    ) -> Self::Cached;

    /// # Safety
    ///
    /// The context's chunk is the one `cached` was made for, and the query was checked for aliasing.
    unsafe fn fetch<'a>(context: &FetchContext<'a>, cached: &Self::Cached) -> Self::Fetch<'a>;

    /// The row's value, or `None` if this row doesn't qualify.
    ///
    /// # Safety
    ///
    /// `row` is live in the fetched chunk, `entity` is its entity, and each row is asked for once
    /// while its value lives.
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, row: usize, entity: Entity)
    -> Option<Self::Row<'a>>;
}

/// A term that only reads, so a shared borrow of a query can reach a row.
///
/// # Safety
///
/// [`QueryData::declare`] names no writes, and rows reached at once can't alias.
pub unsafe trait ReadOnlyQueryData: QueryData {}

// SAFETY: `&T` declares one read.
unsafe impl<T: Component> ReadOnlyQueryData for &T {}
// SAFETY: `Entity` reaches nothing in the chunk.
unsafe impl ReadOnlyQueryData for Entity {}
// SAFETY: `Has<T>` declares one read.
unsafe impl<T: Component> ReadOnlyQueryData for Has<T> {}
// SAFETY: this adds nothing to a read-only term's declaration.
unsafe impl<D: ReadOnlyQueryData> ReadOnlyQueryData for Option<D> {}

/// Pointers for a `&T` term.
#[derive(Debug)]
pub struct CellFetch<T> {
    start: *mut T,
    mask: *const u64,
    set: *const SparseSet<T>,
}

/// Pointers for a `&mut T` term.
#[derive(Debug)]
pub struct CellFetchMut<T> {
    start: *mut T,
    mask: *const u64,
    set: *const SparseSet<T>,
}

fn cell_fetch<T: Component>(context: &FetchContext<'_>, slot: Slot) -> CellFetch<T> {
    if T::STORAGE == Storage::Sparse {
        CellFetch {
            start: std::ptr::null_mut(),
            mask: std::ptr::null(),
            set: context.sparse_set::<T>(),
        }
    } else {
        CellFetch {
            start: context.column_start::<T>(slot),
            mask: context.mask_words(slot),
            set: std::ptr::null(),
        }
    }
}

fn cell_fetch_mut<T: Component>(context: &FetchContext<'_>, slot: Slot) -> CellFetchMut<T> {
    if T::STORAGE == Storage::Sparse {
        CellFetchMut {
            start: std::ptr::null_mut(),
            mask: std::ptr::null(),
            set: context.sparse_set::<T>(),
        }
    } else {
        CellFetchMut {
            start: context.column_start::<T>(slot),
            mask: context.mask_words(slot),
            set: std::ptr::null(),
        }
    }
}

// SAFETY: `declare` names the one component `row` reads.
unsafe impl<T: Component> QueryData for &T {
    type Row<'a> = &'a T;
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = CellFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.reads.push(id);
        if T::STORAGE != Storage::Sparse {
            terms.required.push(id);
        }
        if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
            terms.row_on.push(id);
        }
    }

    fn matches(id: ComponentId, has: &dyn Fn(ComponentId) -> bool) -> bool {
        T::STORAGE == Storage::Sparse || has(id)
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> CellFetch<T> {
        cell_fetch(context, *slot)
    }

    #[inline]
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, row: usize, entity: Entity) -> Option<&'a T> {
        if T::STORAGE == Storage::Sparse {
            if fetch.set.is_null() {
                return None;
            }
            // SAFETY: a non-null set is live for this visit, and its structure can't change during it.
            let value = unsafe { (*fetch.set).value_ptr(entity) }?;
            // SAFETY: the query's aliasing check rules out a writer of this component.
            return Some(unsafe { &*value });
        }
        if T::ENABLEABLE {
            // SAFETY: the caller promises the row is live, so the mask covers it.
            if !unsafe { bit_on(fetch.mask, row) } {
                return None;
            }
        }
        // SAFETY: the row is live in this column, or `T` is a tag and no bytes are read.
        Some(unsafe { &*fetch.start.add(row) })
    }
}

// SAFETY: `declare` names the one component `row` writes.
unsafe impl<T: Component> QueryData for &mut T {
    type Row<'a> = &'a mut T;
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = CellFetchMut<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.writes.push(id);
        if T::STORAGE != Storage::Sparse {
            terms.required.push(id);
        }
        if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
            terms.row_on.push(id);
        }
    }

    fn matches(id: ComponentId, has: &dyn Fn(ComponentId) -> bool) -> bool {
        T::STORAGE == Storage::Sparse || has(id)
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> CellFetchMut<T> {
        cell_fetch_mut(context, *slot)
    }

    #[inline]
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, row: usize, entity: Entity) -> Option<&'a mut T> {
        if T::STORAGE == Storage::Sparse {
            if fetch.set.is_null() {
                return None;
            }
            // SAFETY: a non-null set is live for this visit, and the aliasing check makes this term
            // its only user. An entity has one row, so each value is handed out once.
            let value = unsafe { (*fetch.set).value_ptr(entity) }?;
            // SAFETY: as above.
            return Some(unsafe { &mut *value });
        }
        if T::ENABLEABLE {
            // SAFETY: the caller promises the row is live, so the mask covers it.
            if !unsafe { bit_on(fetch.mask, row) } {
                return None;
            }
        }
        // SAFETY: the row is live in this column, or `T` is a tag and no bytes are reached. The
        // caller asks for each row once, so this is the row's only borrow.
        Some(unsafe { &mut *fetch.start.add(row) })
    }
}

// SAFETY: this term reaches nothing in the chunk.
unsafe impl QueryData for Entity {
    type Row<'a> = Entity;
    type Ids = ();
    type Cached = ();
    type Fetch<'a> = ();

    fn ids(_: &mut Components) {}

    fn declare((): (), _: &mut Terms) {}

    fn matches((): (), _: &dyn Fn(ComponentId) -> bool) -> bool {
        true
    }

    fn cache((): (), _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(_: &FetchContext<'a>, (): &()) {}

    #[inline]
    unsafe fn row<'a>(_: &Self::Fetch<'a>, _: usize, entity: Entity) -> Option<Entity>
    where
        // Names `'a` as the trait's method does, since nothing else here mentions it.
        'a: 'a,
    {
        Some(entity)
    }
}

// SAFETY: `declare` adds the inner term's reads and writes, and `row` reaches only what it does.
unsafe impl<D: QueryData> QueryData for Option<D> {
    type Row<'a> = Option<D::Row<'a>>;
    type Ids = D::Ids;
    /// The inner term's place, if this archetype can give it.
    type Cached = Option<D::Cached>;
    type Fetch<'a> = Option<D::Fetch<'a>>;

    fn ids(components: &mut Components) -> D::Ids {
        D::ids(components)
    }

    fn declare(ids: D::Ids, terms: &mut Terms) {
        // An optional term still touches its component, but requires nothing of an archetype.
        let (required, row_on) = (terms.required.len(), terms.row_on.len());
        D::declare(ids, terms);
        terms.required.truncate(required);
        terms.row_on.truncate(row_on);
    }

    fn matches(_: D::Ids, _: &dyn Fn(ComponentId) -> bool) -> bool {
        true
    }

    fn cache(
        ids: D::Ids,
        layout: &ChunkLayout,
        has: &dyn Fn(ComponentId) -> bool,
    ) -> Option<D::Cached> {
        D::matches(ids, has).then(|| D::cache(ids, layout, has))
    }

    unsafe fn fetch<'a>(
        context: &FetchContext<'a>,
        cached: &Option<D::Cached>,
    ) -> Option<D::Fetch<'a>> {
        // SAFETY: the caller's promises carry over to the inner term.
        cached
            .as_ref()
            .map(|inner| unsafe { D::fetch(context, inner) })
    }

    #[inline]
    unsafe fn row<'a>(
        fetch: &Option<D::Fetch<'a>>,
        row: usize,
        entity: Entity,
    ) -> Option<Option<D::Row<'a>>> {
        Some(match fetch {
            // SAFETY: the caller's promises carry over to the inner term.
            Some(inner) => unsafe { D::row(inner, row, entity) },
            None => None,
        })
    }
}

/// Whether a row has a component, with an enableable one counted only while on.
#[derive(Clone, Copy, Debug)]
pub struct Has<T>(PhantomData<fn() -> T>);

/// Pointers for testing whether a row has a component.
#[derive(Debug)]
pub struct PresenceFetch<T> {
    has: bool,
    mask: *const u64,
    set: *const SparseSet<T>,
}

fn presence_fetch<T: Component>(context: &FetchContext<'_>, slot: Slot) -> PresenceFetch<T> {
    PresenceFetch {
        has: slot.has,
        mask: context.mask_words(slot),
        set: if T::STORAGE == Storage::Sparse {
            context.sparse_set::<T>()
        } else {
            std::ptr::null()
        },
    }
}

/// Whether the row has the component, on.
///
/// # Safety
///
/// `row` is live in the fetched chunk, and `entity` is its entity.
#[inline]
unsafe fn present<T: Component>(fetch: &PresenceFetch<T>, row: usize, entity: Entity) -> bool {
    if T::STORAGE == Storage::Sparse {
        // SAFETY: a non-null set is live for this visit, and this only reads it. A query can't also
        // write `T` here, since its aliasing check counts this as a read.
        return !fetch.set.is_null() && unsafe { (*fetch.set).value_ptr(entity) }.is_some();
    }
    // SAFETY: the caller promises the row is live, so the mask covers it.
    fetch.has && unsafe { bit_on(fetch.mask, row) }
}

// SAFETY: `declare` names the component `row` tests.
unsafe impl<T: Component> QueryData for Has<T> {
    type Row<'a> = bool;
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = PresenceFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.reads.push(id);
    }

    fn matches(_: ComponentId, _: &dyn Fn(ComponentId) -> bool) -> bool {
        true
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> PresenceFetch<T> {
        presence_fetch(context, *slot)
    }

    #[inline]
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, row: usize, entity: Entity) -> Option<bool>
    where
        // Names `'a` as the trait's method does, since nothing else here mentions it.
        'a: 'a,
    {
        // SAFETY: the caller's promises are `present`'s.
        Some(unsafe { present(fetch, row, entity) })
    }
}

/// Decides which rows a query visits, and touches no component data beyond enable bits.
///
/// # Safety
///
/// [`QueryFilter::passes`] may read only enable bits and sparse-set membership.
pub unsafe trait QueryFilter {
    type Ids: Copy + Send + Sync;
    type Cached: Clone + Send + Sync;
    type Fetch<'a>;

    fn ids(components: &mut Components) -> Self::Ids;

    /// Adds what an archetype must have or lack, and any reads.
    fn declare(ids: Self::Ids, terms: &mut Terms);

    fn cache(
        ids: Self::Ids,
        layout: &ChunkLayout,
        has: &dyn Fn(ComponentId) -> bool,
    ) -> Self::Cached;

    /// # Safety
    ///
    /// The context's chunk is the one `cached` was made for.
    unsafe fn fetch<'a>(context: &FetchContext<'a>, cached: &Self::Cached) -> Self::Fetch<'a>;

    /// # Safety
    ///
    /// `row` is live in the fetched chunk, and `entity` is its entity.
    unsafe fn passes(fetch: &Self::Fetch<'_>, row: usize, entity: Entity) -> bool;
}

/// Keeps rows that have this component on.
#[derive(Clone, Copy, Debug)]
pub struct With<T>(PhantomData<fn() -> T>);

/// Keeps rows that lack this component, or have it off.
#[derive(Clone, Copy, Debug)]
pub struct Without<T>(PhantomData<fn() -> T>);

/// Keeps rows that have this enableable component off.
#[derive(Clone, Copy, Debug)]
pub struct Disabled<T>(PhantomData<fn() -> T>);

// SAFETY: `passes` reads only presence.
unsafe impl<T: Component> QueryFilter for With<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = PresenceFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        if T::STORAGE != Storage::Sparse {
            terms.required.push(id);
        }
        if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
            terms.reads.push(id);
            terms.row_on.push(id);
        }
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> PresenceFetch<T> {
        presence_fetch(context, *slot)
    }

    #[inline]
    unsafe fn passes(fetch: &PresenceFetch<T>, row: usize, entity: Entity) -> bool {
        if T::STORAGE != Storage::Sparse && !T::ENABLEABLE {
            return true;
        }
        // SAFETY: the caller's promises are `present`'s.
        unsafe { present(fetch, row, entity) }
    }
}

// SAFETY: `passes` reads only presence.
unsafe impl<T: Component> QueryFilter for Without<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = PresenceFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        // An enableable component's rows are told apart by their bits, and a sparse one's by its
        // set, so only a plain component can rule out a whole archetype.
        if T::STORAGE != Storage::Sparse && !T::ENABLEABLE {
            terms.excluded.push(id);
        } else {
            terms.reads.push(id);
            terms.row_off.push(id);
        }
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> PresenceFetch<T> {
        presence_fetch(context, *slot)
    }

    #[inline]
    unsafe fn passes(fetch: &PresenceFetch<T>, row: usize, entity: Entity) -> bool {
        if T::STORAGE != Storage::Sparse && !T::ENABLEABLE {
            return true;
        }
        // SAFETY: the caller's promises are `present`'s.
        !unsafe { present(fetch, row, entity) }
    }
}

// SAFETY: `passes` reads only presence.
unsafe impl<T: Component> QueryFilter for Disabled<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = PresenceFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        assert!(
            T::ENABLEABLE,
            "`{}` isn't marked ENABLEABLE, so it can't be off",
            std::any::type_name::<T>()
        );
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.required.push(id);
        terms.reads.push(id);
        terms.row_disabled.push(id);
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> PresenceFetch<T> {
        presence_fetch(context, *slot)
    }

    #[inline]
    unsafe fn passes(fetch: &PresenceFetch<T>, row: usize, entity: Entity) -> bool {
        // SAFETY: the caller's promises are `present`'s.
        !unsafe { present(fetch, row, entity) }
    }
}

/// Declares that a query reads this chunk component, through [`crate::query::ChunkView::per_chunk`].
/// It keeps every row, since a chunk view says when a chunk has no such value.
#[derive(Clone, Copy, Debug)]
pub struct ChunkRef<T>(PhantomData<fn() -> T>);

/// Declares that a query changes this chunk component, through
/// [`crate::query::ChunkView::per_chunk_mut`]. It keeps every row.
#[derive(Clone, Copy, Debug)]
pub struct ChunkMut<T>(PhantomData<fn() -> T>);

/// Registers a chunk component for a query. Panics if it can never be stored.
fn register_per_chunk<T: ChunkComponent>(components: &mut Components) -> ComponentId {
    match components.register_per_chunk::<T>() {
        Ok(id) => id,
        Err(error) => panic!("{error}"),
    }
}

// SAFETY: `passes` reads nothing.
unsafe impl<T: ChunkComponent> QueryFilter for ChunkRef<T> {
    type Ids = ComponentId;
    type Cached = ();
    type Fetch<'a> = ();

    fn ids(components: &mut Components) -> ComponentId {
        register_per_chunk::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.reads.push(id);
    }

    fn cache(_: ComponentId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(_: &FetchContext<'a>, (): &()) {}

    #[inline]
    unsafe fn passes((): &(), _: usize, _: Entity) -> bool {
        true
    }
}

// SAFETY: `passes` reads nothing.
unsafe impl<T: ChunkComponent> QueryFilter for ChunkMut<T> {
    type Ids = ComponentId;
    type Cached = ();
    type Fetch<'a> = ();

    fn ids(components: &mut Components) -> ComponentId {
        register_per_chunk::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.writes.push(id);
    }

    fn cache(_: ComponentId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(_: &FetchContext<'a>, (): &()) {}

    #[inline]
    unsafe fn passes((): &(), _: usize, _: Entity) -> bool {
        true
    }
}

// SAFETY: no filter passes everything, reading nothing.
unsafe impl QueryFilter for () {
    type Ids = ();
    type Cached = ();
    type Fetch<'a> = ();

    fn ids(_: &mut Components) {}

    fn declare((): (), _: &mut Terms) {}

    fn cache((): (), _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(_: &FetchContext<'a>, (): &()) {}

    #[inline]
    unsafe fn passes((): &(), _: usize, _: Entity) -> bool {
        true
    }
}

macro_rules! tuple_terms {
    ($($name:ident $index:tt),+) => {
        // SAFETY: `declare` adds each term's declaration, and `row` reaches only what they do.
        unsafe impl<$($name: QueryData),+> QueryData for ($($name,)+) {
            type Row<'a> = ($($name::Row<'a>,)+);
            type Ids = ($($name::Ids,)+);
            type Cached = ($($name::Cached,)+);
            type Fetch<'a> = ($($name::Fetch<'a>,)+);

            fn ids(components: &mut Components) -> Self::Ids {
                ($($name::ids(components),)+)
            }

            fn declare(ids: Self::Ids, terms: &mut Terms) {
                $($name::declare(ids.$index, terms);)+
            }

            fn matches(ids: Self::Ids, has: &dyn Fn(ComponentId) -> bool) -> bool {
                $($name::matches(ids.$index, has) &&)+ true
            }

            fn cache(
                ids: Self::Ids,
                layout: &ChunkLayout,
                has: &dyn Fn(ComponentId) -> bool,
            ) -> Self::Cached {
                ($($name::cache(ids.$index, layout, has),)+)
            }

            unsafe fn fetch<'a>(
                context: &FetchContext<'a>,
                cached: &Self::Cached,
            ) -> Self::Fetch<'a> {
                // SAFETY: the caller's promises carry over to each term.
                ($(unsafe { $name::fetch(context, &cached.$index) },)+)
            }

            #[inline]
            unsafe fn row<'a>(
                fetch: &Self::Fetch<'a>,
                row: usize,
                entity: Entity,
            ) -> Option<Self::Row<'a>> {
                // SAFETY: the caller's promises carry over to each term.
                Some(($(unsafe { $name::row(&fetch.$index, row, entity) }?,)+))
            }
        }

        // SAFETY: these add nothing to read-only terms' declarations.
        unsafe impl<$($name: ReadOnlyQueryData),+> ReadOnlyQueryData for ($($name,)+) {}

        // SAFETY: every term's `passes` reads only presence.
        unsafe impl<$($name: QueryFilter),+> QueryFilter for ($($name,)+) {
            type Ids = ($($name::Ids,)+);
            type Cached = ($($name::Cached,)+);
            type Fetch<'a> = ($($name::Fetch<'a>,)+);

            fn ids(components: &mut Components) -> Self::Ids {
                ($($name::ids(components),)+)
            }

            fn declare(ids: Self::Ids, terms: &mut Terms) {
                $($name::declare(ids.$index, terms);)+
            }

            fn cache(
                ids: Self::Ids,
                layout: &ChunkLayout,
                has: &dyn Fn(ComponentId) -> bool,
            ) -> Self::Cached {
                ($($name::cache(ids.$index, layout, has),)+)
            }

            unsafe fn fetch<'a>(
                context: &FetchContext<'a>,
                cached: &Self::Cached,
            ) -> Self::Fetch<'a> {
                // SAFETY: the caller's promises carry over to each term.
                ($(unsafe { $name::fetch(context, &cached.$index) },)+)
            }

            #[inline]
            unsafe fn passes(fetch: &Self::Fetch<'_>, row: usize, entity: Entity) -> bool {
                // SAFETY: the caller's promises carry over to each term.
                let passed = true $(&& unsafe { $name::passes(&fetch.$index, row, entity) })+;
                passed
            }
        }
    };
}

tuple_terms!(A 0);
tuple_terms!(A 0, B 1);
tuple_terms!(A 0, B 1, C 2);
tuple_terms!(A 0, B 1, C 2, D 3);
tuple_terms!(A 0, B 1, C 2, D 3, E 4);
tuple_terms!(A 0, B 1, C 2, D 3, E 4, F 5);
tuple_terms!(A 0, B 1, C 2, D 3, E 4, F 5, G 6);
tuple_terms!(A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7);

/// The rows of one chunk that qualify, each handed out once.
pub struct ChunkRows<'a, D: QueryData, F: QueryFilter> {
    data: D::Fetch<'a>,
    filter: F::Fetch<'a>,
    entities: &'a [Entity],
    row: usize,
}

impl<'a, D: QueryData, F: QueryFilter> ChunkRows<'a, D, F> {
    /// Rows of the context's chunk.
    ///
    /// # Safety
    ///
    /// `entities` are the chunk's live rows; the cached places are for its archetype; the query was
    /// checked for aliasing; and nothing else reaches those columns while this lives.
    pub unsafe fn new(
        context: &FetchContext<'a>,
        data: &D::Cached,
        filter: &F::Cached,
        entities: &'a [Entity],
    ) -> Self {
        ChunkRows {
            // SAFETY: the caller's promises are `fetch`'s.
            data: unsafe { D::fetch(context, data) },
            // SAFETY: as above.
            filter: unsafe { F::fetch(context, filter) },
            entities,
            row: 0,
        }
    }
}

impl<'a, D: QueryData, F: QueryFilter> Iterator for ChunkRows<'a, D, F> {
    type Item = D::Row<'a>;

    #[inline]
    fn next(&mut self) -> Option<D::Row<'a>> {
        while let Some(entity) = self.entities.get(self.row).copied() {
            let row = self.row;
            self.row += 1;
            // SAFETY: the row is live, since `entities` holds exactly the live rows, and `next`
            // moves past it, so it is handed out once. `new`'s caller promised the rest.
            unsafe {
                if F::passes(&self.filter, row, entity)
                    && let Some(item) = D::row(&self.data, row, entity)
                {
                    return Some(item);
                }
            }
        }
        None
    }
}

/// The qualifying rows of one chunk, for a query's chunk view.
///
/// This is safe to call only from within the crate because its callers keep its conditions: `data` and
/// `filter` were cached for this chunk's archetype by a `QueryState`, which checked its terms for
/// aliasing when it was built; `sparse` is the sets of the world being visited; and for as long as the
/// rows live, nothing else reaches this query's columns, since the visit holds `&mut World`, or a
/// schedule's build found this system's access doesn't overlap anything running beside it. A chunk view
/// keeps each set of rows from overlapping another by borrowing itself mutably for them.
pub(crate) fn rows_for_query<'a, D: QueryData, F: QueryFilter>(
    chunk: &'a Chunk,
    layout: &'a ChunkLayout,
    sparse: &'a SparseSets,
    data: &D::Cached,
    filter: &F::Cached,
) -> ChunkRows<'a, D, F> {
    let context = FetchContext::new(chunk, layout, sparse);
    let entities = chunk.entities_for_rows(layout);
    // SAFETY: the conditions above. `entities` are its live rows, which can't change during a visit.
    unsafe { ChunkRows::new(&context, data, filter, entities) }
}

/// One row, if it qualifies, for a query's lookup.
///
/// Safe to call only from within the crate, for the conditions of [`rows_for_query`], with `row` below
/// the chunk's length and `entity` the row's entity. The caller keeps two results for one row from
/// living together when they could alias, by holding the query mutably unless its terms only read.
pub(crate) fn one_row<'a, D: QueryData, F: QueryFilter>(
    chunk: &'a Chunk,
    layout: &'a ChunkLayout,
    sparse: &'a SparseSets,
    data: &D::Cached,
    filter: &F::Cached,
    row: u32,
    entity: Entity,
) -> Option<D::Row<'a>> {
    let context = FetchContext::new(chunk, layout, sparse);
    let row = row as usize;
    // SAFETY: the conditions above.
    unsafe {
        let filter = F::fetch(&context, filter);
        if !F::passes(&filter, row, entity) {
            return None;
        }
        let data = D::fetch(&context, data);
        D::row(&data, row, entity)
    }
}
