//! An archetype: every entity with one exact set of components, in fixed chunks (`docs/design/
//! ecs.md`, "Archetypes and chunks").

use crate::component::{ComponentId, Components};
use crate::storage::{Chunk, ChunkLayout, LayoutError};

#[derive(Debug)]
pub struct Archetype {
    /// Sorted component ids, tags included.
    signature: Box<[ComponentId]>,
    layout: ChunkLayout,
    /// In creation order. A chunk that empties stays here, ready to fill again (my judgment:
    /// freeing it would cost an allocation on the next spawn).
    chunks: Vec<Chunk>,
    /// Chunks with room; the last is filled first. Only the last can fill, so a chunk is here
    /// exactly when it has room.
    open: Vec<u32>,
}

impl Archetype {
    pub fn new(
        signature: Box<[ComponentId]>,
        components: &Components,
        chunk_bytes: u32,
    ) -> Result<Archetype, LayoutError> {
        let columns: Vec<_> = signature
            .iter()
            .map(|id| (*id, components.info(*id).spec))
            .filter(|(_, spec)| spec.size() > 0)
            .collect();
        Ok(Archetype {
            signature,
            layout: ChunkLayout::new(chunk_bytes, &columns)?,
            chunks: Vec::new(),
            open: Vec::new(),
        })
    }

    pub fn signature(&self) -> &[ComponentId] {
        &self.signature
    }

    pub fn has(&self, component: ComponentId) -> bool {
        self.signature.binary_search(&component).is_ok()
    }

    pub fn layout(&self) -> &ChunkLayout {
        &self.layout
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    pub fn chunk(&self, index: u32) -> &Chunk {
        &self.chunks[index as usize]
    }

    /// The chunk and layout together, so a caller can write to one while reading the other.
    pub fn chunk_and_layout(&mut self, index: u32) -> (&mut Chunk, &ChunkLayout) {
        (&mut self.chunks[index as usize], &self.layout)
    }

    pub fn chunks_and_layout(&mut self) -> (&mut [Chunk], &ChunkLayout) {
        (&mut self.chunks, &self.layout)
    }

    /// The chunk the next row goes in, made if none has room.
    pub fn open_chunk(&mut self) -> u32 {
        if let Some(index) = self.open.last() {
            return *index;
        }
        let index = u32::try_from(self.chunks.len()).expect("under 2^32 chunks");
        self.chunks.push(Chunk::new(&self.layout));
        self.open.push(index);
        index
    }

    /// Call after adding a row to [`Archetype::open_chunk`]'s chunk.
    pub fn row_added(&mut self, chunk: u32) {
        debug_assert_eq!(self.open.last(), Some(&chunk));
        if self.chunks[chunk as usize].len() == self.layout.capacity() {
            self.open.pop();
        }
    }

    /// Call before removing a row from a chunk.
    pub fn row_removing(&mut self, chunk: u32) {
        if self.chunks[chunk as usize].len() == self.layout.capacity() {
            self.open.push(chunk);
        }
    }
}

impl Drop for Archetype {
    fn drop(&mut self) {
        for chunk in std::mem::take(&mut self.chunks) {
            chunk.destroy(&self.layout);
        }
    }
}
