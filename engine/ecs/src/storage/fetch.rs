//! Reaching a chunk's rows for a query: what a query can ask for, and the row iterator. The unsafe
//! part of [`crate::query`], which holds the safe interface.
//!
//! A [`QueryData`] term is `&T`, `&mut T`, `Option<term>`, `Entity`, `Has<T>` or a tuple of them. A
//! [`QueryFilter`] is `With<T>`, `Without<T>`, `Disabled<T>` or a tuple of them. A row whose enableable
//! component is off counts as not having it, so `&T` and `With<T>` skip it and `Without<T>` keeps it.
//! [`ChunkRef`] and [`ChunkMut`] sit with the filters: they declare a chunk's per-chunk value and keep
//! every row. [`Changed`] and [`Added`] keep rows whose component changed or was added since the
//! visitor last ran: per chunk, or per row for a component tracked per entity or stored sparse
//! (`DECISIONS.md`, "ECS change ticks, step 1"). Taking `&mut T` is a change.

use super::chunk::{Chunk, ChunkLayout, HEADER_BYTES, Ticks};
use crate::component::{ChunkComponent, Component, ComponentId, Components, Storage};
use crate::entity::Entity;
use crate::relation::{PairTerm, Relations};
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
    /// A row must have changed these since the visitor last ran.
    pub(crate) changed: Vec<ComponentId>,
    /// A row must have gained these since the visitor last ran.
    pub(crate) added: Vec<ComponentId>,
    /// A row must have a pair matching each of these.
    pub(crate) pairs: Vec<PairTerm>,
    /// A row must have no pair matching any of these.
    pub(crate) no_pairs: Vec<PairTerm>,
    /// Reads, also in `reads`, that reach rows outside the matched archetypes, such as `Up`'s
    /// ancestors, so archetype signatures can't keep a writer apart.
    pub(crate) reads_beyond: Vec<ComponentId>,
    /// A row must have these on, owned or inherited from a prefab: inheriting components.
    pub(crate) row_inherit: Vec<ComponentId>,
    /// A row must have none of these on, owned or inherited.
    pub(crate) row_no_inherit: Vec<ComponentId>,
}

/// What a visit reads beside chunks: the world's sparse sets and its relation index.
#[derive(Clone, Copy, Debug)]
pub struct Stores<'w> {
    pub(crate) sparse: &'w SparseSets,
    pub(crate) relations: &'w Relations,
    /// The whole world, for a term that reads beyond the row, such as `Up`'s ancestors.
    pub(crate) world: &'w crate::world::World,
}

/// The ticks of the run a visit belongs to: changes after `last_run` are new to it, and its own
/// writes are recorded at `this_run`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunTicks {
    pub last_run: u64,
    pub this_run: u64,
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
    /// Its chunk ticks, if it's a row component of this archetype.
    tick: Option<u32>,
    /// Its row ticks, if it's tracked per row.
    tracked: Option<u32>,
    has: bool,
}

fn slot_of(id: ComponentId, layout: &ChunkLayout, has: bool) -> Slot {
    Slot {
        column: layout.column_of(id),
        mask: layout.enable_of(id),
        tick: layout.tick_of(id),
        tracked: layout.tracked_of(id),
        has,
    }
}

/// One chunk, as a query reaches it.
#[derive(Debug)]
pub struct FetchContext<'w> {
    block: NonNull<u8>,
    layout: &'w ChunkLayout,
    sparse: &'w SparseSets,
    relations: &'w Relations,
    world: &'w crate::world::World,
    /// The chunk's first row's entity, if it has rows.
    first: Option<Entity>,
    ticks: RunTicks,
}

impl<'w> FetchContext<'w> {
    /// Holds the chunk's block and the world's sparse sets for one visit, in a run with these ticks.
    /// Reaching them later is what's unsafe.
    pub fn new(
        chunk: &Chunk,
        layout: &'w ChunkLayout,
        stores: Stores<'w>,
        ticks: RunTicks,
    ) -> Self {
        FetchContext {
            block: chunk.base(),
            layout,
            sparse: stores.sparse,
            relations: stores.relations,
            world: stores.world,
            first: chunk.entities(layout).first().copied(),
            ticks,
        }
    }

    /// The chunk's first row's entity, if it has rows.
    pub(crate) fn first_entity(&self) -> Option<Entity> {
        self.first
    }

    /// The world, for a term that reads beyond the row.
    pub(crate) fn world(&self) -> &'w crate::world::World {
        self.world
    }

    /// The world's relation index.
    pub(crate) fn relations(&self) -> &'w Relations {
        self.relations
    }

    /// The run's ticks.
    pub fn ticks(&self) -> RunTicks {
        self.ticks
    }

    /// A component's chunk ticks, if it has them here.
    fn chunk_ticks_at(&self, slot: Slot) -> Option<*mut Ticks> {
        let index = slot.tick?;
        // SAFETY: chunk ticks lie end to end after the header, 16 bytes each, for this layout's ticked
        // components, so this one is inside the block.
        Some(unsafe {
            self.block
                .as_ptr()
                .add(HEADER_BYTES as usize + index as usize * size_of::<Ticks>())
                .cast::<Ticks>()
        })
    }

    /// A component's chunk ticks, or none if it has no ticks here.
    fn chunk_ticks(&self, slot: Slot) -> Option<Ticks> {
        // SAFETY: the tick area was zeroed when the chunk was made and only ever holds ticks. A
        // writer of these ticks fights over the component with this reader, so a schedule's build
        // ordered them and they can't overlap.
        self.chunk_ticks_at(slot).map(|at| unsafe { at.read() })
    }

    /// Records this run's write to a component in its chunk ticks.
    ///
    /// # Safety
    ///
    /// The query declared a write of the component, so nothing else reaches these ticks meanwhile.
    unsafe fn mark_chunk(&self, slot: Slot) {
        if let Some(at) = self.chunk_ticks_at(slot) {
            // SAFETY: as in `chunk_ticks`, and the caller's promise makes this the only access.
            unsafe {
                let mut ticks = at.read();
                ticks.changed = ticks.changed.max(self.ticks.this_run);
                at.write(ticks);
            }
        }
    }

    /// The words of an enable mask, or null for none.
    fn mask_at(&self, mask: Option<u32>) -> *const u64 {
        self.mask_words(Slot {
            column: None,
            mask,
            tick: None,
            tracked: None,
            has: mask.is_some(),
        })
    }

    /// The start of a tracked component's row ticks, or null if it isn't tracked here.
    fn row_ticks(&self, slot: Slot) -> *mut Ticks {
        match slot.tracked {
            Some(tracked) => {
                // SAFETY: the offset comes from this layout, so the row ticks lie in this block.
                unsafe {
                    self.block
                        .as_ptr()
                        .add(self.layout.row_ticks_offset(tracked) as usize)
                        .cast::<Ticks>()
                }
            }
            None => std::ptr::null_mut(),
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
    /// Whether this archetype has the column, for an inheriting component.
    owned: bool,
    /// The world, for an inheriting component's prefabs, else null.
    world: *const crate::world::World,
}

/// The world, for an inheriting component's fetch, else null.
fn inherit_world<T: Component>(context: &FetchContext<'_>) -> *const crate::world::World {
    if T::INSTANCE == crate::component::Instance::Inherit {
        context.world()
    } else {
        std::ptr::null()
    }
}

/// Pointers for a `&mut T` term, with what it needs to record each row's change.
#[derive(Debug)]
pub struct CellFetchMut<T> {
    start: *mut T,
    mask: *const u64,
    set: *const SparseSet<T>,
    /// Row ticks, if `T` is tracked per row here, else null.
    row_ticks: *mut Ticks,
    this_run: u64,
}

/// Records a change at `tick` in one row's ticks.
///
/// # Safety
///
/// `at` points at a live row's ticks, and nothing else reaches them meanwhile.
#[inline]
unsafe fn mark_ticks(at: *mut Ticks, tick: u64) {
    // SAFETY: the caller's promise.
    unsafe {
        let mut ticks = at.read();
        ticks.changed = ticks.changed.max(tick);
        at.write(ticks);
    }
}

fn cell_fetch<T: Component>(context: &FetchContext<'_>, slot: Slot) -> CellFetch<T> {
    if T::STORAGE == Storage::Sparse {
        CellFetch {
            start: std::ptr::null_mut(),
            mask: std::ptr::null(),
            set: context.sparse_set::<T>(),
            owned: false,
            world: inherit_world::<T>(context),
        }
    } else {
        CellFetch {
            start: context.column_start::<T>(slot),
            mask: context.mask_words(slot),
            set: std::ptr::null(),
            owned: slot.has,
            world: inherit_world::<T>(context),
        }
    }
}

/// The fetch for a `&mut T` term, which takes write access to the column and so records a change to
/// the chunk.
///
/// # Safety
///
/// The query declared this write, and was checked for aliasing.
unsafe fn cell_fetch_mut<T: Component>(context: &FetchContext<'_>, slot: Slot) -> CellFetchMut<T> {
    let this_run = context.ticks.this_run;
    if T::STORAGE == Storage::Sparse {
        CellFetchMut {
            start: std::ptr::null_mut(),
            mask: std::ptr::null(),
            set: context.sparse_set::<T>(),
            row_ticks: std::ptr::null_mut(),
            this_run,
        }
    } else {
        // SAFETY: the caller's promise is `mark_chunk`'s.
        unsafe { context.mark_chunk(slot) };
        CellFetchMut {
            start: context.column_start::<T>(slot),
            mask: context.mask_words(slot),
            set: std::ptr::null(),
            row_ticks: context.row_ticks(slot),
            this_run,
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
        if T::INSTANCE == crate::component::Instance::Inherit {
            // Owned or inherited: any archetype can hold such rows, and a prefab's can be anywhere.
            terms.reads_beyond.push(id);
            terms.row_inherit.push(id);
            return;
        }
        if T::STORAGE != Storage::Sparse {
            terms.required.push(id);
        }
        if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
            terms.row_on.push(id);
        }
    }

    fn matches(id: ComponentId, has: &dyn Fn(ComponentId) -> bool) -> bool {
        T::STORAGE == Storage::Sparse
            || T::INSTANCE == crate::component::Instance::Inherit
            || has(id)
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        slot_of(id, layout, has(id))
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> CellFetch<T> {
        cell_fetch(context, *slot)
    }

    #[inline]
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, row: usize, entity: Entity) -> Option<&'a T> {
        if T::INSTANCE == crate::component::Instance::Inherit {
            let owned = if T::STORAGE == Storage::Sparse {
                // SAFETY: a non-null set is live for this visit, and this only reads it.
                !fetch.set.is_null() && unsafe { (*fetch.set).value_ptr(entity) }.is_some()
            } else {
                fetch.owned
            };
            if !owned {
                // SAFETY: an inheriting component's fetch holds the visit's world, live for the visit;
                // the query declared this read beyond its archetypes, so nothing writes `T` meanwhile.
                return unsafe { (*fetch.world).inherited::<T>(entity) };
            }
        }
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
        // SAFETY: `declare` names this write, and the caller promises the aliasing check.
        unsafe { cell_fetch_mut(context, *slot) }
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
            // SAFETY: as above; the ticks sit beside the value.
            unsafe {
                if let Some(ticks) = (*fetch.set).ticks_ptr(entity) {
                    mark_ticks(ticks, fetch.this_run);
                }
            }
            // SAFETY: as above.
            return Some(unsafe { &mut *value });
        }
        if T::ENABLEABLE {
            // SAFETY: the caller promises the row is live, so the mask covers it.
            if !unsafe { bit_on(fetch.mask, row) } {
                return None;
            }
        }
        // Only a component tracked per row has row ticks; for the rest the check compiles away, so a
        // visit's loop keeps one block per row (`DECISIONS.md`, "ECS Gate 2, layout-sensitive loops").
        if T::TRACK == crate::component::Track::Entity && !fetch.row_ticks.is_null() {
            // SAFETY: the row is live, so its ticks were written, and this term is its only writer.
            unsafe { mark_ticks(fetch.row_ticks.add(row), fetch.this_run) };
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
        let (required, row_on, row_inherit) = (
            terms.required.len(),
            terms.row_on.len(),
            terms.row_inherit.len(),
        );
        D::declare(ids, terms);
        terms.required.truncate(required);
        terms.row_on.truncate(row_on);
        terms.row_inherit.truncate(row_inherit);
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
    /// The world, for an inheriting component's prefabs, else null.
    world: *const crate::world::World,
}

fn presence_fetch<T: Component>(context: &FetchContext<'_>, slot: Slot) -> PresenceFetch<T> {
    PresenceFetch {
        has: slot.has,
        world: inherit_world::<T>(context),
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
    if T::INSTANCE == crate::component::Instance::Inherit {
        let owned = if T::STORAGE == Storage::Sparse {
            // SAFETY: a non-null set is live for this visit, and this only reads it.
            !fetch.set.is_null() && unsafe { (*fetch.set).value_ptr(entity) }.is_some()
        } else {
            fetch.has
        };
        if !owned {
            // SAFETY: an inheriting component's fetch holds the visit's world, live for the visit.
            return unsafe { (*fetch.world).inherits_on::<T>(entity) };
        }
    }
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
        if T::INSTANCE == crate::component::Instance::Inherit {
            terms.reads_beyond.push(id);
        }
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
/// [`QueryFilter::passes`] may read only enable bits and sparse-set membership, and for an inheriting
/// component the same of prefabs, found through the relation index.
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

    /// Whether any row of the context's chunk could pass, so a visit can skip the chunk without
    /// looking at a row. It reads only chunk ticks.
    fn chunk_passes(_context: &FetchContext<'_>, _cached: &Self::Cached) -> bool {
        true
    }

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

/// Keeps rows whose component changed since the visitor last ran, or was added, which is a change. For a
/// component tracked per chunk, that's every row of a chunk where any changed.
#[derive(Clone, Copy, Debug)]
pub struct Changed<T>(PhantomData<fn() -> T>);

/// Keeps rows that gained this component since the visitor last ran. For a component tracked per chunk,
/// that's every row of a chunk where any gained it.
#[derive(Clone, Copy, Debug)]
pub struct Added<T>(PhantomData<fn() -> T>);

/// Pointers for a tick filter.
#[derive(Debug)]
pub struct TickFetch<T> {
    presence: PresenceFetch<T>,
    /// Whether the chunk's ticks pass, for a component tracked per chunk.
    chunk: bool,
    /// Row ticks, if `T` is tracked per row here, else null.
    rows: *const Ticks,
    last_run: u64,
}

/// Which tick a filter compares.
fn tick_of(ticks: Ticks, added: bool) -> u64 {
    if added { ticks.added } else { ticks.changed }
}

fn tick_cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
    slot_of(id, layout, has(id))
}

/// A tick filter reads ticks, not values, so it isn't a read for the aliasing check, and `&mut T` beside
/// `Changed<T>` is allowed. A schedule still counts it as touching `T`, through the plan's lists.
fn tick_declare<T: Component>(id: ComponentId, terms: &mut Terms, added: bool) {
    if T::STORAGE != Storage::Sparse {
        terms.required.push(id);
    }
    if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
        terms.row_on.push(id);
    }
    if added {
        terms.added.push(id);
    } else {
        terms.changed.push(id);
    }
}

fn tick_chunk_passes<T: Component>(context: &FetchContext<'_>, slot: Slot, added: bool) -> bool {
    if T::STORAGE == Storage::Sparse {
        return true;
    }
    // A tracked component's chunk ticks are the latest of its rows', so they rule a chunk out too.
    context
        .chunk_ticks(slot)
        .is_some_and(|ticks| tick_of(ticks, added) > context.ticks.last_run)
}

fn tick_fetch<T: Component>(context: &FetchContext<'_>, slot: Slot, added: bool) -> TickFetch<T> {
    TickFetch {
        presence: presence_fetch(context, slot),
        chunk: tick_chunk_passes::<T>(context, slot, added),
        rows: context.row_ticks(slot),
        last_run: context.ticks.last_run,
    }
}

/// Whether a row's component is present and new enough.
///
/// # Safety
///
/// `row` is live in the fetched chunk, and `entity` is its entity.
#[inline]
unsafe fn tick_passes<T: Component>(
    fetch: &TickFetch<T>,
    row: usize,
    entity: Entity,
    added: bool,
) -> bool {
    if T::STORAGE == Storage::Sparse {
        let set = fetch.presence.set;
        // SAFETY: a non-null set is live for this visit, and this only reads it. A writer of `T`
        // fights over it with this reader, so the two can't overlap.
        return !set.is_null()
            && unsafe { (*set).ticks_ptr(entity) }
                .is_some_and(|ticks| tick_of(unsafe { ticks.read() }, added) > fetch.last_run);
    }
    // SAFETY: the caller's promises are `present`'s.
    if !fetch.chunk || !unsafe { present(&fetch.presence, row, entity) } {
        return false;
    }
    if fetch.rows.is_null() {
        return true;
    }
    // SAFETY: the row is live, so its ticks were written; a writer can't overlap this reader.
    tick_of(unsafe { fetch.rows.add(row).read() }, added) > fetch.last_run
}

// SAFETY: `passes` reads only presence and ticks.
unsafe impl<T: Component> QueryFilter for Changed<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = TickFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        tick_declare::<T>(id, terms, false);
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        tick_cache(id, layout, has)
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> TickFetch<T> {
        tick_fetch(context, *slot, false)
    }

    fn chunk_passes(context: &FetchContext<'_>, slot: &Slot) -> bool {
        tick_chunk_passes::<T>(context, *slot, false)
    }

    #[inline]
    unsafe fn passes(fetch: &TickFetch<T>, row: usize, entity: Entity) -> bool {
        // SAFETY: the caller's promises are `tick_passes`'s.
        unsafe { tick_passes(fetch, row, entity, false) }
    }
}

// SAFETY: `passes` reads only presence and ticks.
unsafe impl<T: Component> QueryFilter for Added<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = TickFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        tick_declare::<T>(id, terms, true);
    }

    fn cache(id: ComponentId, layout: &ChunkLayout, has: &dyn Fn(ComponentId) -> bool) -> Slot {
        tick_cache(id, layout, has)
    }

    unsafe fn fetch<'a>(context: &FetchContext<'a>, slot: &Slot) -> TickFetch<T> {
        tick_fetch(context, *slot, true)
    }

    fn chunk_passes(context: &FetchContext<'_>, slot: &Slot) -> bool {
        tick_chunk_passes::<T>(context, *slot, true)
    }

    #[inline]
    unsafe fn passes(fetch: &TickFetch<T>, row: usize, entity: Entity) -> bool {
        // SAFETY: the caller's promises are `tick_passes`'s.
        unsafe { tick_passes(fetch, row, entity, true) }
    }
}

// SAFETY: `passes` reads only presence.
unsafe impl<T: Component> QueryFilter for With<T> {
    type Ids = ComponentId;
    type Cached = Slot;
    type Fetch<'a> = PresenceFetch<T>;

    fn ids(components: &mut Components) -> ComponentId {
        register::<T>(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        if T::INSTANCE == crate::component::Instance::Inherit {
            terms.row_inherit.push(id);
            if T::STORAGE == Storage::Sparse || T::ENABLEABLE {
                terms.reads.push(id);
                terms.reads_beyond.push(id);
            }
            return;
        }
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
        if T::STORAGE != Storage::Sparse
            && !T::ENABLEABLE
            && !(T::INSTANCE == crate::component::Instance::Inherit)
        {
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
        if T::INSTANCE == crate::component::Instance::Inherit {
            // An owner of a plain one is ruled out by its archetype; an heir only row by row.
            terms.row_no_inherit.push(id);
            if T::STORAGE != Storage::Sparse && !T::ENABLEABLE {
                terms.excluded.push(id);
            } else {
                terms.reads.push(id);
                terms.reads_beyond.push(id);
            }
            return;
        }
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
        if T::STORAGE != Storage::Sparse
            && !T::ENABLEABLE
            && !(T::INSTANCE == crate::component::Instance::Inherit)
        {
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

            fn chunk_passes(context: &FetchContext<'_>, cached: &Self::Cached) -> bool {
                true $(&& $name::chunk_passes(context, &cached.$index))+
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
    /// `Asleep`'s mask words, for a query that skips sleepers in an archetype that has it, else null.
    asleep: *const u64,
    row: usize,
}

impl<'a, D: QueryData, F: QueryFilter> ChunkRows<'a, D, F> {
    /// Rows of the context's chunk.
    ///
    /// # Safety
    ///
    /// `entities` are the chunk's live rows; the cached places are for its archetype; the query was
    /// checked for aliasing; and nothing else reaches those columns while this lives.
    ///
    /// `asleep` is the index of `Asleep`'s enable mask in this layout, for a query that skips sleepers.
    pub unsafe fn new(
        context: &FetchContext<'a>,
        data: &D::Cached,
        filter: &F::Cached,
        entities: &'a [Entity],
        asleep: Option<u32>,
    ) -> Self {
        // The filter reads its ticks before the data takes write access, which records a change.
        // SAFETY: the caller's promises are `fetch`'s.
        let filter = unsafe { F::fetch(context, filter) };
        ChunkRows {
            // SAFETY: as above.
            data: unsafe { D::fetch(context, data) },
            filter,
            entities,
            asleep: context.mask_at(asleep),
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
            // SAFETY: the row is live, so a mask covers it.
            if !self.asleep.is_null() && unsafe { bit_on(self.asleep, row) } {
                continue;
            }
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
    sparse: Stores<'a>,
    data: &D::Cached,
    filter: &F::Cached,
    ticks: RunTicks,
    asleep: Option<u32>,
) -> ChunkRows<'a, D, F> {
    let context = FetchContext::new(chunk, layout, sparse, ticks);
    let entities = chunk.entities_for_rows(layout);
    // SAFETY: the conditions above. `entities` are its live rows, which can't change during a visit.
    unsafe { ChunkRows::new(&context, data, filter, entities, asleep) }
}

/// One row, if it qualifies, for a query's lookup.
///
/// Safe to call only from within the crate, for the conditions of [`rows_for_query`], with the row below
/// the chunk's length and the entity its row's. The caller keeps two results for one row from living
/// together when they could alias, by holding the query mutably unless its terms only read.
pub(crate) fn one_row<'a, D: QueryData, F: QueryFilter>(
    chunk: &'a Chunk,
    layout: &'a ChunkLayout,
    sparse: Stores<'a>,
    (data, filter): (&D::Cached, &F::Cached),
    (row, entity): (u32, Entity),
    ticks: RunTicks,
    asleep: Option<u32>,
) -> Option<D::Row<'a>> {
    if asleep.is_some_and(|mask| chunk.is_enabled(layout, mask, row)) {
        return None;
    }
    let context = FetchContext::new(chunk, layout, sparse, ticks);
    let row = row as usize;
    if !F::chunk_passes(&context, filter) {
        return None;
    }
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

/// Whether a query's filter could pass any row of this chunk, for a visit to skip it without looking at
/// a row. It reads only chunk ticks.
pub(crate) fn chunk_may_pass<F: QueryFilter>(
    chunk: &Chunk,
    layout: &ChunkLayout,
    sparse: Stores<'_>,
    filter: &F::Cached,
    ticks: RunTicks,
) -> bool {
    F::chunk_passes(&FetchContext::new(chunk, layout, sparse, ticks), filter)
}
