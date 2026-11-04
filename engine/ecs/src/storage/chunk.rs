//! One fixed block of memory holding an archetype's rows (`docs/design/ecs.md`, "Archetypes and
//! chunks").
//!
//! The block is laid out as: a 64-byte header; one change tick per column; the entity array; then
//! one column per component, each on a 64-byte boundary or its type's alignment if larger.
//!
//! Rows `0..len` hold live values and everything past them is uninitialized. Removal is by
//! swap-remove (`DECISIONS.md`, "ECS row order").

use crate::component::{Component, ComponentId};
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

/// The size, alignment, identity and drop of a component's values, with its type erased.
#[derive(Clone, Copy, Debug)]
pub struct CellSpec {
    size: u64,
    align: u32,
    type_id: TypeId,
    drop: Option<unsafe fn(*mut u8)>,
}

impl CellSpec {
    pub fn of<T: Component>() -> CellSpec {
        CellSpec {
            size: size_of::<T>() as u64,
            align: align_of::<T>() as u32,
            type_id: TypeId::of::<T>(),
            drop: std::mem::needs_drop::<T>().then_some(drop_cell::<T> as unsafe fn(*mut u8)),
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
pub fn tag_value<'a, T: Component>() -> &'a T {
    assert!(size_of::<T>() == 0, "only a zero-sized component is a tag");
    // SAFETY: `T` has no bytes to read, and a dangling pointer is aligned and valid for zero
    // bytes.
    unsafe { NonNull::<T>::dangling().as_ref() }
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

/// How one archetype divides its chunks.
#[derive(Clone, Debug)]
pub struct ChunkLayout {
    bytes: u32,
    block_align: u32,
    capacity: u32,
    entities_offset: u32,
    columns: Box<[Column]>,
}

fn align_up(value: u64, align: u64) -> u64 {
    value.next_multiple_of(align)
}

/// Where the columns fall for `rows` rows, or `None` if they don't fit.
fn place_columns(
    bytes: u32,
    entities_offset: u32,
    rows: u32,
    columns: &[(ComponentId, CellSpec)],
) -> Option<Vec<u32>> {
    let mut at = u64::from(entities_offset) + 8 * u64::from(rows);
    let mut offsets = Vec::with_capacity(columns.len());
    for (_, spec) in columns {
        at = align_up(at, u64::from(COLUMN_ALIGN.max(spec.align)));
        offsets.push(u32::try_from(at).ok()?);
        at += spec.size * u64::from(rows);
    }
    (at <= u64::from(bytes)).then_some(offsets)
}

impl ChunkLayout {
    /// `columns` are sorted by component and none is zero-sized.
    pub fn new(
        bytes: u32,
        columns: &[(ComponentId, CellSpec)],
    ) -> Result<ChunkLayout, LayoutError> {
        if columns.len() as u64 > u64::from(MAX_COLUMNS) {
            return Err(LayoutError::TooManyColumns {
                columns: columns.len() as u32,
            });
        }
        assert!(
            columns.windows(2).all(|w| w[0].0 < w[1].0),
            "columns are sorted by component, with no repeats"
        );
        assert!(
            columns.iter().all(|(_, spec)| spec.size > 0),
            "a zero-sized component has no column"
        );

        let ticks = 8 * columns.len() as u64;
        let entities_offset = u32::try_from(align_up(u64::from(HEADER_BYTES) + ticks, 8))
            .expect("under 2^32 bytes of ticks");
        let row_bytes = 8 + columns.iter().map(|(_, s)| s.size).sum::<u64>();
        let too_large = LayoutError::RowTooLarge {
            row_bytes,
            chunk_bytes: bytes,
        };
        let room = u64::from(bytes)
            .checked_sub(u64::from(entities_offset))
            .ok_or(too_large.clone())?;
        // The most rows ignoring padding; padding can only lower it.
        let mut rows = u32::try_from(room / row_bytes).unwrap_or(u32::MAX);
        let offsets = loop {
            if rows == 0 {
                return Err(too_large);
            }
            if let Some(offsets) = place_columns(bytes, entities_offset, rows, columns) {
                break offsets;
            }
            rows -= 1;
        };

        let block_align = columns
            .iter()
            .map(|(_, spec)| spec.align)
            .fold(COLUMN_ALIGN, u32::max);
        let columns = columns
            .iter()
            .zip(offsets)
            .map(|((component, spec), offset)| Column {
                component: *component,
                spec: *spec,
                offset,
                // It fits below `bytes`, which is a u32, since rows is at least 1.
                size: spec.size as u32,
            })
            .collect();
        Ok(ChunkLayout {
            bytes,
            block_align,
            capacity: rows,
            entities_offset,
            columns,
        })
    }

    /// How many rows one chunk holds.
    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn entities_offset(&self) -> u32 {
        self.entities_offset
    }

    pub fn block_align(&self) -> u32 {
        self.block_align
    }

    pub fn column_count(&self) -> u32 {
        self.columns.len() as u32
    }

    pub fn column(&self, index: u32) -> &Column {
        &self.columns[index as usize]
    }

    /// The index of a component's column, by binary search.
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

    /// Panics unless column `index` holds `T`.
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
        // SAFETY: the header and ticks end at `entities_offset`, inside the new block, and
        // all-zero bytes are a valid header and valid ticks.
        unsafe { block.write_bytes(0, layout.entities_offset as usize) };
        Chunk { block }
    }

    fn header(&self) -> *mut Header {
        self.block.cast::<Header>().as_ptr()
    }

    /// How many rows are live.
    pub fn len(&self) -> u32 {
        // SAFETY: the block starts with a header, written when it was made.
        unsafe { (*self.header()).len }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn set_len(&mut self, len: u32) {
        // SAFETY: as in `len`, with `&mut self` for exclusive access.
        unsafe { (*self.header()).len = len }
    }

    fn at(&self, offset: u32) -> *mut u8 {
        // SAFETY: every offset comes from the layout this block was made with, so it's inside
        // the block.
        unsafe { self.block.as_ptr().add(offset as usize) }
    }

    fn cell(&self, column: &Column, row: u32) -> *mut u8 {
        // SAFETY: rows are below the capacity, so the cell is inside its column.
        unsafe {
            self.at(column.offset)
                .add(row as usize * column.size as usize)
        }
    }

    fn entity_at(&self, layout: &ChunkLayout, row: u32) -> *mut Entity {
        // SAFETY: rows are below the capacity, so the slot is inside the entity array.
        unsafe {
            self.at(layout.entities_offset)
                .cast::<Entity>()
                .add(row as usize)
        }
    }

    /// The entities of the live rows, in row order.
    pub fn entities(&self, layout: &ChunkLayout) -> &[Entity] {
        // SAFETY: rows `0..len` of the entity array are initialized, and the pointer is aligned
        // since the array starts on an 8-byte boundary.
        unsafe { std::slice::from_raw_parts(self.entity_at(layout, 0), self.len() as usize) }
    }

    /// A column's live values. Panics if it doesn't hold `T`.
    pub fn column<T: 'static>(&self, layout: &ChunkLayout, index: u32) -> &[T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: the type was checked; rows `0..len` are initialized; the column's offset meets
        // `T`'s alignment.
        unsafe { std::slice::from_raw_parts(self.at(column.offset).cast(), self.len() as usize) }
    }

    /// A column's live values, to change. Panics if it doesn't hold `T`.
    pub fn column_mut<T: 'static>(&mut self, layout: &ChunkLayout, index: u32) -> &mut [T] {
        let column = layout.checked_column::<T>(index);
        // SAFETY: as in `column`, with `&mut self` for exclusive access.
        unsafe {
            std::slice::from_raw_parts_mut(self.at(column.offset).cast(), self.len() as usize)
        }
    }

    pub(super) fn base(&mut self) -> NonNull<u8> {
        self.block
    }

    /// Starts writing a new row after the last one. Panics if the chunk is full. The row joins
    /// the chunk only at [`RowWriter::finish`].
    pub fn begin_row<'a>(&'a mut self, layout: &'a ChunkLayout) -> RowWriter<'a> {
        assert!(self.len() < layout.capacity, "the chunk is full");
        RowWriter {
            chunk: self,
            layout,
            written: 0,
        }
    }

    /// Removes a row, dropping its values, and moves the last row into its place. Returns the
    /// entity that moved, if one did. Panics if the row isn't live.
    pub fn swap_remove(&mut self, layout: &ChunkLayout, row: u32) -> Option<Entity> {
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
        for column in &layout.columns {
            if row != last {
                // SAFETY: both cells are live and in different rows, so they don't overlap. The
                // swap leaves the doomed value in the last row, where the loop below drops it.
                unsafe {
                    std::ptr::swap_nonoverlapping(
                        self.cell(column, row),
                        self.cell(column, last),
                        column.size as usize,
                    );
                }
            }
        }
        // Out of range first: a panicking drop then leaks the rest rather than dropping twice.
        self.set_len(last);
        for column in &layout.columns {
            if let Some(drop) = column.spec.drop {
                // SAFETY: the doomed value is live, now in the last row, past the new length, so
                // nothing will read or drop it again.
                unsafe { drop(self.cell(column, last)) };
            }
        }
        moved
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
        // SAFETY: the block came from `alloc` with this layout's memory and isn't used again,
        // since this call takes the chunk by value.
        unsafe { alloc::dealloc(self.block.as_ptr(), layout.memory()) };
    }
}

/// Writes one new row's values. Each column is written once, and the row joins the chunk only
/// when every column has been: a row can't go live with an uninitialized cell.
#[derive(Debug)]
pub struct RowWriter<'a> {
    chunk: &'a mut Chunk,
    layout: &'a ChunkLayout,
    written: u128,
}

impl RowWriter<'_> {
    /// Panics if the column doesn't hold `T` or was already written.
    pub fn write<T: 'static>(&mut self, index: u32, value: T) {
        let column = self.layout.checked_column::<T>(index);
        let bit = 1u128 << index;
        assert!(self.written & bit == 0, "column {index} was written twice");
        let row = self.chunk.len();
        // SAFETY: `begin_row` checked there's room for this row, the type was checked, and the
        // cell is uninitialized, so nothing is overwritten. If the row never finishes, the value
        // leaks, which is safe.
        unsafe { self.chunk.cell(column, row).cast::<T>().write(value) };
        self.written |= bit;
    }

    /// Makes the row live and returns its number. Panics unless every column was written.
    pub fn finish(self, entity: Entity) -> u32 {
        let columns = self.layout.column_count();
        let all = if columns == 128 {
            u128::MAX
        } else {
            (1u128 << columns) - 1
        };
        assert!(self.written == all, "a new row is missing a column");
        let row = self.chunk.len();
        // SAFETY: `begin_row` checked there's room for this row.
        unsafe { self.chunk.entity_at(self.layout, row).write(entity) };
        self.chunk.set_len(row + 1);
        row
    }
}
