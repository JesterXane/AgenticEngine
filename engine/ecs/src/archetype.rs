//! An archetype: every entity with one exact set of components, in fixed chunks (`docs/design/
//! ecs.md`, "Archetypes and chunks").

use crate::component::{ComponentId, Components};
use crate::storage::{Chunk, ChunkLayout, LayoutError, LayoutSpec};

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
    /// The archetype reached by adding the component with this index, or [`NO_EDGE`] until
    /// computed. Indexed directly, since a transition is the hot path of add and remove.
    add_edges: Vec<u32>,
    /// The same for removing a component.
    remove_edges: Vec<u32>,
}

const NO_EDGE: u32 = u32::MAX;

fn edge(edges: &[u32], component: ComponentId) -> Option<u32> {
    edges
        .get(component.index() as usize)
        .copied()
        .filter(|to| *to != NO_EDGE)
}

fn set_edge(edges: &mut Vec<u32>, component: ComponentId, to: u32) {
    let at = component.index() as usize;
    if edges.len() <= at {
        edges.resize(at + 1, NO_EDGE);
    }
    edges[at] = to;
}

impl Archetype {
    pub fn new(
        signature: Box<[ComponentId]>,
        components: &Components,
        chunk_bytes: u32,
    ) -> Result<Archetype, LayoutError> {
        let of = |per_chunk: bool| -> Vec<_> {
            signature
                .iter()
                .map(|id| (*id, components.info(*id)))
                .filter(|(_, info)| info.per_chunk == per_chunk && info.spec.size() > 0)
                .map(|(id, info)| (id, info.spec))
                .collect()
        };
        let (columns, per_chunk) = (of(false), of(true));
        let enableable: Vec<_> = signature
            .iter()
            .copied()
            .filter(|id| components.info(*id).enableable)
            .collect();
        let layout = ChunkLayout::build(
            chunk_bytes,
            &LayoutSpec {
                columns: &columns,
                enableable: &enableable,
                per_chunk: &per_chunk,
            },
        )?;
        Ok(Archetype {
            signature,
            layout,
            chunks: Vec::new(),
            open: Vec::new(),
            add_edges: Vec::new(),
            remove_edges: Vec::new(),
        })
    }

    /// The archetype adding this component leads to, if computed yet.
    pub fn add_edge(&self, component: ComponentId) -> Option<u32> {
        edge(&self.add_edges, component)
    }

    /// The archetype removing this component leads to, if computed yet.
    pub fn remove_edge(&self, component: ComponentId) -> Option<u32> {
        edge(&self.remove_edges, component)
    }

    pub fn set_add_edge(&mut self, component: ComponentId, to: u32) {
        set_edge(&mut self.add_edges, component, to);
    }

    pub fn set_remove_edge(&mut self, component: ComponentId, to: u32) {
        set_edge(&mut self.remove_edges, component, to);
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
