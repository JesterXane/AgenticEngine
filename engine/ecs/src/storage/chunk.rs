//! One fixed block of memory holding an archetype's rows (`docs/design/ecs.md`, "Archetypes and
//! chunks").
//!
//! The block is laid out as: a 64-byte header; one change tick per column; one enable bitmask per
//! enableable component; one value per chunk component; the entity array; then one column per
//! component, each on a 64-byte boundary or its type's alignment if larger.
//!
//! Rows `0..len` hold live values and everything past them is uninitialized. Removal is by
//! swap-remove (`DECISIONS.md`, "ECS row order").

use super::fetch::ChunkFetch;
use crate::component::{ChunkComponent, Component, ComponentId};
use crate::entity::Entity;
use std::alloc::{self, Layout};
use std::any::TypeId;
use std::ptr::NonNull;

/// Bytes at the start of every chunk for its own bookkeeping.
pub const HEADER_BYTES: u32 = 64;

/// Columns start on this boundary, so the compiler can vectorize over them.
const COLUMN_ALIGN: u32 = 64;

/// The most columns in one archetype, so a row writer can track them in one number (my judgment).
pub const MAX_COLUMNS: u32 = 128;

#[repr(C)]
struct Header {
    len: u32,
    reserved: u32,
    /// Bumped by Phase 3's snapshots.
    version: u64,
}

const _: () = assert!(size_of::<Header>() <= HEADER_BYTES as usize);
const _: () = assert!(align_of::<Header>() <= COLUMN_ALIGN as usize);
const _: () = assert!(align_of::<Entity>() <= 8 && size_of::<Entity>() == 8);

unsafe fn drop_cell<T>(cell: *mut u8) {
    // SAFETY: the caller passes a live `T`, which `CellSpec::of::<T>` paired with this function.
    unsafe { cell.cast::<T>().drop_in_place() }
}

unsafe fn init_cell<T: Default>(cell: *mut u8) {
    // SAFETY: the caller passes an uninitialized, aligned place for a `T`.
    unsafe { cell.cast::<T>().write(T::default()) }
}

/// The size, alignment, identity and drop of a component's values, with its type erased.
#[derive(Clone, Copy, Debug)]
pub struct CellSpec {
    size: u64,
    align: u32,
    type_id: TypeId,
    drop: Option<unsafe fn(*mut u8)>,
    /// How a chunk component's value starts; row components have none.
    init: Option<unsafe fn(*mut u8)>,
}

impl CellSpec {
    pub fn of<T: Component>() -> CellSpec {
        CellSpec {
            size: size_of::<T>() as u64,
            align: align_of::<T>() as u32,
            type_id: TypeId::of::<T>(),
            drop: std::mem::needs_drop::<T>().then_some(drop_cell::<T> as unsafe fn(*mut u8)),
            init: None,
        }
    }

    /// The spec of a chunk component, whose value starts as its default in every new chunk.
    pub fn per_chunk_of<T: ChunkComponent>() -> CellSpec {
        CellSpec {
            size: size_of::<T>() as u64,
            align: align_of::<T>() as u32,
            type_id: TypeId::of::<T>(),
            drop: std::mem::needs_drop::<T>().then_some(drop_cell::<T> as unsafe fn(*mut u8)),
            init: Some(init_cell::<T> as unsafe fn(*mut u8)),
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn align(&self) -> u32 {
        self.align
    }
}

/// A zero-sized component's value, for an entity that has it. Panics if `T` has a size. Only
/// [`Component`]s qualify: spawning one proves a value was made, which is what lets a tag with a
/// private constructor be read back.
pub(crate) fn tag_value<'a, T: Component>() -> &'a T {
    assert!(size_of::<T>() == 0, "only a zero-sized component is a tag");
    // SAFETY: `T` has no bytes to read, and a dangling pointer is aligned and valid for zero
    // bytes.
    unsafe { NonNull::<T>::dangling().as_ref() }
}

/// A zero-sized component's value by value, for an entity losing it. Panics if `T` has a size.
pub(crate) fn take_tag<T: Component>() -> T {
    assert!(size_of::<T>() == 0, "only a zero-sized component is a tag");
    // SAFETY: `T` has no bytes to read, a dangling pointer is aligned and valid for zero bytes,
    // and the entity having the tag proves a value was made. A tag can't need dropping
    // (`Components::register` refuses one that does), so nothing is duplicated.
    unsafe { NonNull::<T>::dangling().read() }
}

/// One component's place in a chunk.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    component: ComponentId,
    spec: CellSpec,
    offset: u32,
    size: u32,
}

impl Column {
    pub fn component(&self) -> ComponentId {
        self.component
    }

    pub fn offset(&self) -> u32 {
        self.offset
    }

    pub fn size(&self) -> u32 {
        self.size
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// Not even one row fits in a chunk.
    RowTooLarge { row_bytes: u64, chunk_bytes: u32 },
    /// More columns than [`MAX_COLUMNS`].
    TooManyColumns { columns: u32 },
}

/// What goes in a chunk, besides its rows' entities.
#[derive(Clone, Copy, Debug)]
pub struct LayoutSpec<'a> {
    /// Sorted by component, none zero-sized.
    pub columns: &'a [(ComponentId, CellSpec)],
    /// Sorted. Each gets a bitmask, whether or not it has a column.
    pub enableable: &'a [ComponentId],
    /// Sorted, none zero-sized: one value per chunk.
    pub per_chunk: &'a [(ComponentId, CellSpec)],
}

/// How one archetype divides its chunks.
#[derive(Clone, Debug)]
pub struct ChunkLayout {
    bytes: u32,
    block_align: u32,
    capacity: u32,
    enable_offset: u32,
    enable_words: u32,
    enableable: Box<[ComponentId]>,
    per_chunk: Box<[Column]>,
    entities_offset: u32,
    columns: Box<[Column]>,
}

fn align_up(value: u64, align: u64) -> u64 {
    value.next_multiple_of(align)
}

/// Where everything falls for a number of rows.
struct Placement {
    enable_offset: u32,
    enable_words: u32,
    per_chunk: Vec<u32>,
    entities_offset: u32,
    columns: Vec<u32>,
}

/// Where everything falls for `rows` rows, or `None` if it doesn't fit.
fn place(bytes: u32, spec: &LayoutSpec<'_>, rows: u32) -> Option<Placement> {
    let mut at = u64::from(HEADER_BYTES) + 8 * spec.columns.len() as u64;
    at = align_up(at, 8);
    let enable_offset = u32::try_from(at).ok()?;
    let enable_words = rows.div_ceil(64);
    at += 8 * u64::from(enable_words) * spec.enableable.len() as u64;

    let mut per_chunk = Vec::with_capacity(spec.per_chunk.len());
    for (_, cell) in spec.per_chunk {
        at = align_up(at, u64::from(cell.align));
        per_chunk.push(u32::try_from(at).ok()?);
        at += cell.size;
    }

    at = align_up(at, 8);
    let entities_offset = u32::try_from(at).ok()?;
    at += 8 * u64::from(rows);

    let mut columns = Vec::with_capacity(spec.columns.len());
    for (_, cell) in spec.columns {
        at = align_up(at, u64::from(COLUMN_ALIGN.max(cell.align)));
        columns.push(u32::try_from(at).ok()?);
        at += cell.size * u64::from(rows);
    }
    (at <= u64::from(bytes)).then_some(Placement {
        enable_offset,
        enable_words,
        per_chunk,
        entities_offset,
        columns,
    })
}

fn sorted(ids: impl Iterator<Item = ComponentId> + Clone) -> bool {
    ids.clone().zip(ids.skip(1)).all(|(a, b)| a < b)
}

impl ChunkLayout {
    /// A layout with only columns. `columns` are sorted by component and none is zero-sized.
    pub fn new(
        bytes: u32,
        columns: &[(ComponentId, CellSpec)],
    ) -> Result<ChunkLayout, LayoutError> {
        ChunkLayout::build(
            bytes,
            &LayoutSpec {
                columns,
                enableable: &[],
                per_chunk: &[],
            },
        )
    }

    pub fn build(bytes: u32, spec: &LayoutSpec<'_>) -> Result<ChunkLayout, LayoutError> {
        if spec.columns.len() as u64 > u64::from(MAX_COLUMNS) {
            return Err(LayoutError::TooManyColumns {
                columns: spec.columns.len() as u32,
            });
        }
        assert!(
            sorted(spec.columns.iter().map(|c| c.0))
                && sorted(spec.enableable.iter().copied())
                && sorted(spec.per_chunk.iter().map(|c| c.0)),
            "a layout's lists are sorted by component, with no repeats"
        );
        assert!(
            spec.columns
                .iter()
                .chain(spec.per_chunk)
                .all(|(_, c)| c.size > 0),
            "a zero-sized component has no storage in a chunk"
        );

        let row_bytes = 8 + spec.columns.iter().map(|(_, c)| c.size).sum::<u64>();
        let too_large = LayoutError::RowTooLarge {
            row_bytes,
            chunk_bytes: bytes,
        };
        // The most rows ignoring masks and padding, which can only lower it.
        let room = u64::from(bytes)
            .checked_sub(u64::from(HEADER_BYTES))
            .ok_or(too_large.clone())?;
        let mut rows = u32::try_from(room / row_bytes).unwrap_or(u32::MAX);
        let placement = loop {
            if rows == 0 {
                return Err(too_large);
            }
            if let Some(placement) = place(bytes, spec, rows) {
                break placement;
            }
            rows -= 1;
        };

        let block_align = spec
            .columns
            .iter()
            .chain(spec.per_chunk)
            .map(|(_, cell)| cell.align)
            .fold(COLUMN_ALIGN, u32::max);
        let to_columns = |list: &[(ComponentId, CellSpec)], offsets: Vec<u32>| -> Box<[Column]> {
            list.iter()
                .zip(offsets)
                .map(|((component, cell), offset)| Column {
                    component: *component,
                    spec: *cell,
                    offset,
                    // It fits below `bytes`, which is a u32, since rows is at least 1.
                    size: cell.size as u32,
                })
                .collect()
        };
        Ok(ChunkLayout {
            bytes,
            block_align,
            capacity: rows,
            enable_offset: placement.enable_offset,
            enable_words: placement.enable_words,
            enableable: spec.enableable.into(),
            per_chunk: to_columns(spec.per_chunk, placement.per_chunk),
            entities_offset: placement.entities_offset,
            columns: to_columns(spec.columns, placement.columns),
        })
    }

    /// How many rows one chunk holds.
    #[inline]
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn entities_offset(&self) -> u32 {
        self.entities_offset
    }

    pub fn block_align(&self) -> u32 {
        self.block_align
    }

    #[inline]
    pub fn column_count(&self) -> u32 {
        self.columns.len() as u32
    }

    #[inline]
    pub fn column(&self, index: u32) -> &Column {
        &self.columns[index as usize]
    }

    /// How many enableable components have a bitmask here.
    #[inline]
    pub fn enable_count(&self) -> u32 {
        self.enableable.len() as u32
    }

    /// The index of a component's enable bitmask, by binary search.
    #[inline]
    pub fn enable_of(&self, component: ComponentId) -> Option<u32> {
        self.enableable
            .binary_search(&component)
            .ok()
            .map(|i| i as u32)
    }

    /// The index of a chunk component's value, by binary search.
    pub fn per_chunk_of(&self, component: ComponentId) -> Option<u32> {
        self.per_chunk
            .binary_search_by_key(&component, |c| c.component)
            .ok()
            .map(|i| i as u32)
    }

    /// The index of a component's column, by binary search.
    #[inline]
    pub fn column_of(&self, component: ComponentId) -> Option<u32> {
        self.columns
            .binary_search_by_key(&component, |c| c.component)
            .ok()
            .map(|i| i as u32)
    }

    fn memory(&self) -> Layout {
        Layout::from_size_align(self.bytes as usize, self.block_align as usize)
            .expect("a chunk's size is a checked power of two, and so is its alignment")
    }

    /// Panics unless chunk-component slot `index` holds `T`.
    fn checked_slot<T: 'static>(&self, index: u32) -> &Column {
        let slot = &self.per_chunk[index as usize];
        assert!(
            slot.spec.type_id == TypeId::of::<T>(),
            "chunk component {index} does not hold {}",
            std::any::type_name::<T>()
        );
        slot
    }

    /// Panics unless column `index` holds `T`.
    #[inline]
    pub(super) fn checked_column<T: 'static>(&self, index: u32) -> &Column {
        let column = self.column(index);
        assert!(
            column.spec.type_id == TypeId::of::<T>(),
            "column {index} does not hold {}",
            std::any::type_name::<T>()
        );
        column
    }
}

/// One block of memory. It holds no layout of its own, so every call is given the [`ChunkLayout`]
/// it was made with; the archetype that owns both keeps them together.
///
/// Dropping one leaks it, so its owner calls [`Chunk::destroy`].
#[derive(Debug)]
pub struct Chunk {
    block: NonNull<u8>,
}

// SAFETY: a chunk uniquely owns its block. Its values are all `Component`s, which are `Send +
// Sync` (`CellSpec::of` and `RowWriter::write` both require that or the type's own spec).
unsafe impl Send for Chunk {}
// SAFETY: as above; `&Chunk` gives out only `&` to those values.
unsafe impl Sync for Chunk {}

impl Chunk {
    pub fn new(layout: &ChunkLayout) -> Chunk {
        let memory = layout.memory();
        // SAFETY: `memory` has a non-zero size: a layout holds at least the header.
        let raw = unsafe { alloc::alloc(memory) };
        let Some(block) = NonNull::new(raw) else {
            alloc::handle_alloc_error(memory);
        };
        // SAFETY: the header, ticks and masks end before `entities_offset`, inside the new block,
        // and all-zero bytes are valid for each.
        unsafe { block.write_bytes(0, layout.entities_offset as usize) };
        let chunk = Chunk { block };
        for slot in &layout.per_chunk {
            let init = slot
                .spec
                .init
                .expect("a chunk component's spec has an init");
            // SAFETY: the slot is inside the block, aligned for its type and uninitialized.
            unsafe { init(chunk.at(slot.offset)) };
        }
        chunk
    }

    #[inline]
    fn header(&self) -> *mut Header {
        self.block.cast::<Header>().as_ptr()
    }

    /// How many rows are live.
    #[inline]
    pub fn len(&self) -> u32 {
        // SAFETY: the block starts with a header, written when it was made.
        unsafe { (*self.header()).len }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    fn set_len(&mut self, len: u32) {
        // SAFETY: as in `len`, with `&mut self` for exclusive access.
        unsafe { (*self.header()).len = len }
    }

    #[inline]
    fn at(&self, offset: u32) -> *mut u8 {
        // SAFETY: every offset comes from the layout this block was made with, so it's inside
        // the block.
        unsafe { self.block.as_ptr().add(offset as usize) }
    }

    #[inline]
    fn cell(&self, column: &Column, row: u32) -> *mut u8 {
        // SAFETY: rows are below the capacity, so the cell is inside its column.
        unsafe {
            self.at(column.offset)
                .add(row as usize * column.size as usize)
        }
    }

    #[inline]
    fn entity_at(&self, layout: &ChunkLayout, row: u32) -> *mut Entity {
        // SAFETY: rows are below the capacity, so the slot is inside the entity array.
        unsafe {
            self.at(layout.entities_offset)
                .cast::<Entity>()
                .add(row as usize)
        }
    }

    /// The entities of the live rows, in row order.
    #[inline]
    pub fn entities(&self, layout: &ChunkLayout) -> &[Entity] {
        // SAFETY: rows `0..len` of the entity array are initialized, and the pointer is aligned
        // since the array starts on an 8-byte boundary.
        unsafe { std::slice::from_raw_parts(self.entity_at(layout, 0), self.len() as usize) }
    }

    /// A column's live values. Panics if it doesn't hold `T`.
    #[inline]
    pub fn column<T: 'static>(&self, layout: &ChunkLayout, index: u32) -> &[T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: the type was checked; rows `0..len` are initialized; the column's offset meets
        // `T`'s alignment.
        unsafe { std::slice::from_raw_parts(self.at(column.offset).cast(), self.len() as usize) }
    }

    /// A column's live values, to change. Panics if it doesn't hold `T`.
    #[inline]
    pub fn column_mut<T: 'static>(&mut self, layout: &ChunkLayout, index: u32) -> &mut [T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: as in `column`, with `&mut self` for exclusive access.
        unsafe {
            std::slice::from_raw_parts_mut(self.at(column.offset).cast(), self.len() as usize)
        }
    }

    /// The first of a mask's words. Panics unless `mask` is below the layout's enable count.
    fn mask_words(&self, layout: &ChunkLayout, mask: u32) -> *mut u64 {
        assert!(mask < layout.enable_count(), "no enable mask {mask}");
        // SAFETY: the masks lie end to end from `enable_offset`, inside the block, on an 8-byte
        // boundary.
        unsafe {
            self.at(layout.enable_offset)
                .cast::<u64>()
                .add(mask as usize * layout.enable_words as usize)
        }
    }

    /// Whether a live row's component is on. Panics if the row isn't live.
    #[inline]
    pub fn is_enabled(&self, layout: &ChunkLayout, mask: u32, row: u32) -> bool {
        assert!(row < self.len(), "row {row} is not live");
        // SAFETY: the row is below the capacity, so its word is inside the mask, which is
        // initialized (zeroed when the chunk was made).
        let word = unsafe { self.mask_words(layout, mask).add(row as usize / 64).read() };
        word >> (row % 64) & 1 == 1
    }

    /// Turns a live row's component on or off. Panics if the row isn't live.
    #[inline]
    pub fn set_enabled(&mut self, layout: &ChunkLayout, mask: u32, row: u32, on: bool) {
        assert!(row < self.len(), "row {row} is not live");
        self.write_bit(layout, mask, row, on);
    }

    #[inline]
    fn write_bit(&mut self, layout: &ChunkLayout, mask: u32, row: u32, on: bool) {
        assert!(
            row < layout.capacity,
            "row {row} is past the chunk's capacity"
        );
        // SAFETY: the row is below the capacity, so its word is inside the mask, which is
        // initialized; `&mut self` gives exclusive access.
        unsafe {
            let word = self.mask_words(layout, mask).add(row as usize / 64);
            let bit = 1u64 << (row % 64);
            word.write(if on {
                word.read() | bit
            } else {
                word.read() & !bit
            });
        }
    }

    /// A chunk component's value. Panics if the slot doesn't hold `T`.
    pub fn per_chunk<T: 'static>(&self, layout: &ChunkLayout, slot: u32) -> &T {
        let slot = layout.checked_slot::<T>(slot);
        // SAFETY: the type was checked, and the value was made with the chunk and lives as long.
        unsafe { &*self.at(slot.offset).cast::<T>() }
    }

    /// A chunk component's value, to change. Panics if the slot doesn't hold `T`.
    pub fn per_chunk_mut<T: 'static>(&mut self, layout: &ChunkLayout, slot: u32) -> &mut T {
        let slot = layout.checked_slot::<T>(slot);
        // SAFETY: as in `per_chunk`, with `&mut self` for exclusive access.
        unsafe { &mut *self.at(slot.offset).cast::<T>() }
    }

    /// A chunk component's value to change, and the chunk's entities.
    pub fn per_chunk_and_entities<'a, T: 'static>(
        &'a mut self,
        layout: &'a ChunkLayout,
        slot: u32,
    ) -> (&'a mut T, &'a [Entity]) {
        let slot = layout.checked_slot::<T>(slot);
        let value = self.at(slot.offset).cast::<T>();
        // SAFETY: as in `per_chunk_mut`; the slot and the entity array don't overlap.
        (unsafe { &mut *value }, self.entities(layout))
    }

    /// As [`ChunkFetch::fetch`], with a chunk component's value as well, to change. Panics if the
    /// slot doesn't hold `T`.
    pub fn fetch_with_value<'a, F: ChunkFetch, T: 'static>(
        &'a mut self,
        layout: &'a ChunkLayout,
        columns: &[u32],
        slot: u32,
    ) -> (&'a [Entity], F::Item<'a>, &'a mut T) {
        let slot = layout.checked_slot::<T>(slot);
        let value = self.at(slot.offset).cast::<T>();
        let (entities, item) = F::fetch(self, layout, columns);
        // SAFETY: the type was checked and the value lives as long as the chunk. Its slot lies apart
        // from the columns and entities that `fetch` borrows, and this borrow of the chunk is the
        // only one, so nothing else reaches it for `'a`.
        (entities, item, unsafe { &mut *value })
    }

    /// As [`ChunkFetch::fetch`], with one component's enable bits as well.
    pub fn fetch_masked<'a, F: ChunkFetch>(
        &'a mut self,
        layout: &'a ChunkLayout,
        columns: &[u32],
        mask: u32,
    ) -> (&'a [Entity], F::Item<'a>, EnableMask<'a>) {
        let len = self.len() as usize;
        // SAFETY: the mask's words are initialized and lie apart from the columns and entities
        // that `fetch` borrows, and nothing writes them while this borrow of the chunk lasts.
        let words = unsafe {
            std::slice::from_raw_parts(self.mask_words(layout, mask), layout.enable_words as usize)
        };
        let (entities, item) = F::fetch(self, layout, columns);
        (entities, item, EnableMask { words, len })
    }

    #[inline]
    pub(super) fn base(&mut self) -> NonNull<u8> {
        self.block
    }

    /// Starts writing a new row after the last one. Panics if the chunk is full. The row joins
    /// the chunk only at [`RowWriter::finish`].
    #[inline]
    pub fn begin_row<'a>(&'a mut self, layout: &'a ChunkLayout) -> RowWriter<'a> {
        assert!(self.len() < layout.capacity, "the chunk is full");
        RowWriter {
            row: self.len(),
            chunk: self,
            layout,
            written: 0,
        }
    }

    /// Removes a row, dropping its values, and moves the last row into its place. Returns the
    /// entity that moved, if one did. Panics if the row isn't live.
    pub fn swap_remove(&mut self, layout: &ChunkLayout, row: u32) -> Option<Entity> {
        let needs_drop = layout
            .columns
            .iter()
            .enumerate()
            .filter(|(_, column)| column.spec.drop.is_some())
            .fold(0u128, |bits, (index, _)| bits | 1u128 << index);
        let moved = self.swap_out(layout, row, needs_drop);
        let last = self.len();
        for column in &layout.columns {
            if let Some(drop) = column.spec.drop {
                // SAFETY: the doomed value is live, now in the last row, past the new length, so
                // nothing will read or drop it again.
                unsafe { drop(self.cell(column, last)) };
            }
        }
        moved
    }

    /// Moves the last row into `row` and shortens the chunk by one. Columns with a bit in `keep`
    /// are swapped instead, so the old values sit just past the new length, still live, for the
    /// caller to deal with; other columns' old values must already have been moved out. The length
    /// drops before any value is dropped, so a panicking drop leaks the rest rather than dropping
    /// twice. Returns the entity that moved, if one did. Panics if the row isn't live.
    fn swap_out(&mut self, layout: &ChunkLayout, row: u32, keep: u128) -> Option<Entity> {
        let len = self.len();
        assert!(row < len, "row {row} is not live in a chunk of {len}");
        let last = len - 1;
        let moved = (row != last).then(|| {
            // SAFETY: both rows are live and different, so these are two valid, separate slots.
            unsafe {
                let entity = self.entity_at(layout, last).read();
                self.entity_at(layout, row).write(entity);
                entity
            }
        });
        if row != last {
            for mask in 0..layout.enable_count() {
                let on = self.is_enabled(layout, mask, last);
                self.write_bit(layout, mask, row, on);
            }
        }
        if row != last {
            for (index, column) in layout.columns.iter().enumerate() {
                let (at, end) = (self.cell(column, row), self.cell(column, last));
                let size = column.size as usize;
                // SAFETY: both cells are live and in different rows, so they don't overlap. A
                // column that stops counting its old value is overwritten with the last row's,
                // which then stops counting at the last row.
                unsafe {
                    if keep & (1u128 << index) != 0 {
                        std::ptr::swap_nonoverlapping(at, end, size);
                    } else {
                        std::ptr::copy_nonoverlapping(end, at, size);
                    }
                }
            }
        }
        self.set_len(last);
        moved
    }

    /// Moves a row to a new row of `dst`, whose layout may differ. Columns both layouts share are
    /// moved. `write` fills in what only `dst` has. Then the row is swapped out of this chunk.
    ///
    /// Returns the new row, the entity that took the old row if one did, and the values only
    /// this chunk had, which are dropped when that [`Doomed`] goes away, so the caller can
    /// finish its bookkeeping first. Panics if `write` writes a shared column or misses one of
    /// `dst`'s, leaving this chunk's row as it was.
    pub fn move_row<'a>(
        &'a mut self,
        layout: &'a ChunkLayout,
        row: u32,
        dst: &mut Chunk,
        dst_layout: &ChunkLayout,
        write: impl FnOnce(&mut RowWriter<'_>),
    ) -> (u32, Option<Entity>, Doomed<'a>) {
        let len = self.len();
        assert!(row < len, "row {row} is not live in a chunk of {len}");
        // SAFETY: the row is live, so its entity slot is initialized.
        let entity = unsafe { self.entity_at(layout, row).read() };
        let mut writer = dst.begin_row(dst_layout);
        let dst_row = writer.row;
        let mut doomed = 0u128;
        // Both lists are sorted by component, so one walk pairs them.
        let mut dst_index = 0;
        for (index, column) in layout.columns.iter().enumerate() {
            while dst_index < dst_layout.columns.len()
                && dst_layout.columns[dst_index].component < column.component
            {
                dst_index += 1;
            }
            let shared = dst_layout
                .columns
                .get(dst_index)
                .is_some_and(|d| d.component == column.component);
            match shared {
                true => {
                    let dst_column = &dst_layout.columns[dst_index];
                    assert!(
                        column.spec.type_id == dst_column.spec.type_id,
                        "one component id, two types"
                    );
                    // SAFETY: the source cell is live; the destination cell is in a new row, so
                    // it's uninitialized and in another block; both hold the same type. The
                    // source's copy stops counting when it is swapped out below, and until the
                    // row finishes the destination's doesn't count, so neither can drop twice.
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            self.cell(column, row),
                            writer.chunk.cell(dst_column, dst_row),
                            column.size as usize,
                        );
                    }
                    writer.written |= 1u128 << dst_index;
                }
                false => doomed |= 1u128 << index,
            }
        }
        write(&mut writer);
        let new_row = writer.finish(entity);
        for (mask, component) in layout.enableable.iter().enumerate() {
            if let Some(dst_mask) = dst_layout.enable_of(*component) {
                let on = self.is_enabled(layout, mask as u32, row);
                dst.write_bit(dst_layout, dst_mask, new_row, on);
            }
        }
        let moved = self.swap_out(layout, row, doomed);
        let row = self.len();
        (
            new_row,
            moved,
            Doomed {
                chunk: self,
                layout,
                row,
                columns: doomed,
            },
        )
    }

    /// A [`Doomed`] holding nothing, for a move whose columns all came along.
    pub fn nothing_doomed<'a>(&'a mut self, layout: &'a ChunkLayout) -> Doomed<'a> {
        Doomed {
            row: self.len(),
            chunk: self,
            layout,
            columns: 0,
        }
    }

    /// Drops every live value and frees the block.
    pub fn destroy(mut self, layout: &ChunkLayout) {
        let len = self.len();
        self.set_len(0);
        for column in &layout.columns {
            if let Some(drop) = column.spec.drop {
                for row in 0..len {
                    // SAFETY: each of these rows was live, and the length is now 0, so each
                    // value is dropped only here.
                    unsafe { drop(self.cell(column, row)) };
                }
            }
        }
        for slot in &layout.per_chunk {
            if let Some(drop) = slot.spec.drop {
                // SAFETY: the value was made with the chunk, and this is the chunk's last use.
                unsafe { drop(self.at(slot.offset)) };
            }
        }
        // SAFETY: the block came from `alloc` with this layout's memory and isn't used again,
        // since this call takes the chunk by value.
        unsafe { alloc::dealloc(self.block.as_ptr(), layout.memory()) };
    }
}

/// One component's enable bits across a chunk's live rows.
#[derive(Clone, Copy, Debug)]
pub struct EnableMask<'a> {
    words: &'a [u64],
    len: usize,
}

impl EnableMask<'_> {
    /// How many live rows the mask covers.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether a live row's component is on. Panics if the row isn't live.
    pub fn is_enabled(&self, row: usize) -> bool {
        assert!(row < self.len, "row {row} is not live");
        self.words[row / 64] >> (row % 64) & 1 == 1
    }

    /// The live rows whose component is on, in order.
    pub fn enabled_rows(&self) -> impl Iterator<Item = usize> + '_ {
        let len = self.len;
        self.words.iter().enumerate().flat_map(move |(i, word)| {
            let mut bits = *word;
            std::iter::from_fn(move || {
                let at = bits.trailing_zeros() as usize;
                (bits != 0).then(|| {
                    bits &= bits - 1;
                    i * 64 + at
                })
            })
            .take_while(move |row| *row < len)
        })
    }
}

/// The values a moved row left behind, just past its old chunk's length. They are dropped when
/// this goes away, and [`Doomed::take`] claims one first.
#[derive(Debug)]
pub struct Doomed<'a> {
    chunk: &'a mut Chunk,
    layout: &'a ChunkLayout,
    row: u32,
    /// A bit per column still holding a live value here.
    columns: u128,
}

impl Doomed<'_> {
    /// The value left in a column. Panics if the column doesn't hold `T` or has no value here.
    pub fn take<T: 'static>(&mut self, index: u32) -> T {
        let column = self.layout.checked_column::<T>(index);
        let bit = 1u128 << index;
        assert!(self.columns & bit != 0, "column {index} has no value here");
        self.columns &= !bit;
        // SAFETY: the bit says the cell is live, the type was checked, and clearing the bit means
        // nothing here will read or drop it again.
        unsafe { self.chunk.cell(column, self.row).cast::<T>().read() }
    }
}

impl Drop for Doomed<'_> {
    fn drop(&mut self) {
        for (index, column) in self.layout.columns.iter().enumerate() {
            let bit = 1u128 << index;
            if self.columns & bit != 0 {
                self.columns &= !bit;
                if let Some(drop) = column.spec.drop {
                    // SAFETY: the bit says the cell is live, and clearing it means no later pass
                    // drops it again, even if this drop panics.
                    unsafe { drop(self.chunk.cell(column, self.row)) };
                }
            }
        }
    }
}

/// Writes one new row's values. Each column is written once, and the row joins the chunk only
/// when every column has been: a row can't go live with an uninitialized cell.
#[derive(Debug)]
pub struct RowWriter<'a> {
    chunk: &'a mut Chunk,
    layout: &'a ChunkLayout,
    /// The new row's number: the chunk's length until it finishes.
    row: u32,
    written: u128,
}

impl RowWriter<'_> {
    /// The new row's number, once it finishes.
    #[inline]
    pub fn row(&self) -> u32 {
        self.row
    }

    /// Panics if the column doesn't hold `T` or was already written.
    #[inline]
    pub fn write<T: 'static>(&mut self, index: u32, value: T) {
        let column = self.layout.checked_column::<T>(index);
        let bit = 1u128 << index;
        assert!(self.written & bit == 0, "column {index} was written twice");
        // SAFETY: `begin_row` checked there's room for this row, the type was checked, and the
        // cell is uninitialized, so nothing is overwritten. If the row never finishes, the value
        // leaks, which is safe.
        unsafe { self.chunk.cell(column, self.row).cast::<T>().write(value) };
        self.written |= bit;
    }

    /// Makes the row live and returns its number. Panics unless every column was written.
    #[inline]
    pub fn finish(self, entity: Entity) -> u32 {
        let columns = self.layout.column_count();
        let all = if columns == 128 {
            u128::MAX
        } else {
            (1u128 << columns) - 1
        };
        assert!(self.written == all, "a new row is missing a column");
        let row = self.row;
        // SAFETY: `begin_row` checked there's room for this row.
        unsafe { self.chunk.entity_at(self.layout, row).write(entity) };
        for mask in 0..self.layout.enable_count() {
            self.chunk.write_bit(self.layout, mask, row, true);
        }
        self.chunk.set_len(row + 1);
        row
    }
}
