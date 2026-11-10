//! An archetype: every entity with one exact set of components, in fixed chunks (`docs/design/
//! ecs.md`, "Archetypes and chunks").

use crate::component::{ComponentId, Components};
use crate::fast_hash::FastMap;
use crate::storage::{Chunk, ChunkLayout, LayoutError, LayoutSpec};

/// Which const-shared values a chunk's rows all have: each component and its value's reference,
/// sorted by component.
pub type GroupKey = Vec<(ComponentId, u32)>;

/// The chunks of an archetype whose rows share one set of const-shared values.
#[derive(Debug)]
struct Group {
    key: GroupKey,
    /// Chunks with room; the last is filled first. Only the last can fill, so a chunk is here
    /// exactly when it has room.
    open: Vec<u32>,
    /// How many chunks this group has had.
    chunks: u32,
}

#[derive(Debug)]
pub struct Archetype {
    /// Sorted component ids, tags included.
    signature: Box<[ComponentId]>,
    layout: ChunkLayout,
    /// In creation order. A chunk that empties stays here, ready to fill again (my judgment:
    /// freeing it would cost an allocation on the next spawn).
    chunks: Vec<Chunk>,
    /// Each chunk's group, by chunk index.
    chunk_groups: Vec<u32>,
    /// Each chunk's place among its group's chunks, by chunk index, which spreads a band's work.
    chunk_places: Vec<u32>,
    /// Group 0 has the empty key, the only group of an archetype with no const-shared component.
    groups: Vec<Group>,
    /// Looked up, never iterated, so its order can't reach the simulation.
    group_index: FastMap<GroupKey, u32>,
    /// The signature's const-shared components, sorted.
    const_shared: Box<[ComponentId]>,
    /// The archetype reached by adding the component with this index, or [`NO_EDGE`] until
    /// computed. Indexed directly, since a transition is the hot path of add and remove.
    add_edges: Vec<u32>,
    /// The same for removing a component.
    remove_edges: Vec<u32>,
}

const NO_EDGE: u32 = u32::MAX;

#[inline]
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
        let const_shared = signature
            .iter()
            .copied()
            .filter(|id| components.info(*id).const_shared)
            .collect();
        let enableable: Vec<_> = signature
            .iter()
            .copied()
            .filter(|id| components.info(*id).enableable)
            .collect();
        // Every row component, tags included, has chunk ticks; the kinds that hold no row value don't.
        let ticked: Vec<_> = signature
            .iter()
            .copied()
            .filter(|id| {
                let info = components.info(*id);
                !info.per_chunk && !info.const_shared
            })
            .collect();
        let tracked: Vec<_> = ticked
            .iter()
            .copied()
            .filter(|id| components.info(*id).tracked)
            .collect();
        let layout = ChunkLayout::build(
            chunk_bytes,
            &LayoutSpec {
                columns: &columns,
                enableable: &enableable,
                per_chunk: &per_chunk,
                ticked: &ticked,
                tracked: &tracked,
            },
        )?;
        Ok(Archetype {
            signature,
            layout,
            chunks: Vec::new(),
            chunk_groups: Vec::new(),
            chunk_places: Vec::new(),
            groups: vec![Group {
                key: Vec::new(),
                open: Vec::new(),
                chunks: 0,
            }],
            group_index: FastMap::from_iter([(Vec::new(), 0)]),
            const_shared,
            add_edges: Vec::new(),
            remove_edges: Vec::new(),
        })
    }

    /// The archetype adding this component leads to, if computed yet.
    #[inline]
    pub fn add_edge(&self, component: ComponentId) -> Option<u32> {
        edge(&self.add_edges, component)
    }

    /// The archetype removing this component leads to, if computed yet.
    #[inline]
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

    #[inline]
    pub fn has(&self, component: ComponentId) -> bool {
        self.signature.binary_search(&component).is_ok()
    }

    #[inline]
    pub fn layout(&self) -> &ChunkLayout {
        &self.layout
    }

    pub fn chunks(&self) -> &[Chunk] {
        &self.chunks
    }

    #[inline]
    pub fn chunk(&self, index: u32) -> &Chunk {
        &self.chunks[index as usize]
    }

    /// The chunk and layout together, so a caller can write to one while reading the other.
    #[inline]
    pub fn chunk_and_layout(&mut self, index: u32) -> (&mut Chunk, &ChunkLayout) {
        (&mut self.chunks[index as usize], &self.layout)
    }

    /// Visits each chunk with its layout and its group's key, in creation order.
    #[inline]
    pub fn each_chunk(&mut self, mut visit: impl FnMut(&mut Chunk, &ChunkLayout, &GroupKey)) {
        for (chunk, group) in self.chunks.iter_mut().zip(&self.chunk_groups) {
            visit(chunk, &self.layout, &self.groups[*group as usize].key);
        }
    }

    /// Visits each chunk with its number and what a query's view of it needs.
    #[inline]
    pub(crate) fn each_chunk_shared(
        &self,
        mut visit: impl FnMut(u32, &Chunk, &ChunkLayout, &GroupKey),
    ) {
        for (number, (chunk, group)) in self.chunks.iter().zip(&self.chunk_groups).enumerate() {
            let key = &self.groups[*group as usize].key;
            visit(number as u32, chunk, &self.layout, key);
        }
    }

    /// A chunk's place among its group's chunks.
    #[inline]
    pub(crate) fn chunk_place(&self, chunk: u32) -> u32 {
        self.chunk_places[chunk as usize]
    }

    /// Whether this archetype's chunks are grouped by const-shared values.
    #[inline]
    pub fn is_grouped(&self) -> bool {
        !self.const_shared.is_empty()
    }

    /// The signature's const-shared components, sorted.
    pub fn const_shared(&self) -> &[ComponentId] {
        &self.const_shared
    }

    /// The group with this key, sorted by component, made if new.
    pub fn group_for(&mut self, key: GroupKey) -> u32 {
        if let Some(group) = self.group_index.get(&key) {
            return *group;
        }
        let group = u32::try_from(self.groups.len()).expect("under 2^32 groups");
        self.groups.push(Group {
            key: key.clone(),
            open: Vec::new(),
            chunks: 0,
        });
        self.group_index.insert(key, group);
        group
    }

    /// The const-shared values a group's rows all have.
    pub fn group_key(&self, group: u32) -> &GroupKey {
        &self.groups[group as usize].key
    }

    /// The const-shared values a chunk's rows all have.
    pub fn chunk_key(&self, chunk: u32) -> &GroupKey {
        &self.groups[self.chunk_groups[chunk as usize] as usize].key
    }

    /// The chunk the group's next row goes in, made if none has room.
    #[inline]
    pub fn open_chunk(&mut self, group: u32) -> u32 {
        if let Some(index) = self.groups[group as usize].open.last() {
            return *index;
        }
        let index = u32::try_from(self.chunks.len()).expect("under 2^32 chunks");
        self.chunks.push(Chunk::new(&self.layout));
        self.chunk_groups.push(group);
        let this = &mut self.groups[group as usize];
        self.chunk_places.push(this.chunks);
        this.chunks += 1;
        this.open.push(index);
        index
    }

    /// Call after adding a row to [`Archetype::open_chunk`]'s chunk.
    #[inline]
    pub fn row_added(&mut self, chunk: u32) {
        if self.chunks[chunk as usize].len() == self.layout.capacity() {
            let group = self.chunk_groups[chunk as usize] as usize;
            debug_assert_eq!(self.groups[group].open.last(), Some(&chunk));
            self.groups[group].open.pop();
        }
    }

    /// Call after adding rows to [`Archetype::open_chunk`]'s chunk in bulk.
    pub fn chunk_filled(&mut self, chunk: u32) {
        self.row_added(chunk);
    }

    /// Call before removing a row from a chunk.
    #[inline]
    pub fn row_removing(&mut self, chunk: u32) {
        if self.chunks[chunk as usize].len() == self.layout.capacity() {
            let group = self.chunk_groups[chunk as usize] as usize;
            self.groups[group].open.push(chunk);
        }
    }

    /// Two different chunks to change at once, and the layout they share.
    pub fn two_chunks(&mut self, a: u32, b: u32) -> (&mut Chunk, &mut Chunk, &ChunkLayout) {
        let [a, b] = self
            .chunks
            .get_disjoint_mut([a as usize, b as usize])
            .expect("two different chunks");
        (a, b, &self.layout)
    }
}

impl Drop for Archetype {
    fn drop(&mut self) {
        for chunk in std::mem::take(&mut self.chunks) {
            chunk.destroy(&self.layout);
        }
    }
}
