//! Typed queries (`docs/design/ecs.md`, "Queries and iteration"; `DECISIONS.md`, "ECS Phase 1 plan").
//!
//! A [`QueryState`] keeps the list of archetypes it matches, testing each new archetype once. It is
//! checked for aliasing when it's built (`DECISIONS.md`, "ECS aliasing checks"). Its terms are in
//! [`crate::storage`]: `&T`, `&mut T`, `Option<term>`, `Entity`, [`Has`], and the filters [`With`],
//! [`Without`] and [`Disabled`]. A row whose enableable component is off counts as not having it.

use crate::archetype::GroupKey;
use crate::bundle::PerChunk;
use crate::component::{ChunkComponent, Component, ComponentId, Components, SharedComponent};
use crate::entity::Entity;
use crate::shared::{SharedRef, SharedStores};
use crate::sparse::SparseSets;
use crate::storage::{Chunk, ChunkLayout, ChunkRows, Terms, rows_for_query};
use crate::world::World;
use std::any::TypeId;

pub use crate::bundle::{ConstShared, Shared};
pub use crate::storage::{Disabled, Has, QueryData, QueryFilter, With, Without};

/// Which components a query reads and writes, for a scheduler to compare.
#[derive(Clone, Debug, Default)]
pub struct Access {
    reads: Vec<ComponentId>,
    writes: Vec<ComponentId>,
}

impl Access {
    pub fn reads(&self) -> &[ComponentId] {
        &self.reads
    }

    pub fn writes(&self) -> &[ComponentId] {
        &self.writes
    }
}

/// One archetype a query matches, with its terms' places in it.
struct Matched<D: QueryData, F: QueryFilter> {
    archetype: u32,
    data: D::Cached,
    filter: F::Cached,
}

/// A query's plan: the terms, and the archetypes that match so far.
pub struct QueryState<D: QueryData, F: QueryFilter = ()> {
    world: u64,
    data_ids: D::Ids,
    filter_ids: F::Ids,
    required: Vec<ComponentId>,
    excluded: Vec<ComponentId>,
    access: Access,
    matched: Vec<Matched<D, F>>,
    /// Archetypes below this number have been tested.
    next_archetype: u32,
    tested: u64,
}

impl<D: QueryData, F: QueryFilter> std::fmt::Debug for QueryState<D, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QueryState")
            .field("matched", &self.matched.len())
            .field("tested", &self.tested)
            .finish_non_exhaustive()
    }
}

/// Panics if the terms write a component they also read or write again, naming it.
fn assert_no_alias(terms: &Terms, components: &Components) {
    for (i, id) in terms.writes.iter().enumerate() {
        let twice = terms.writes[..i].contains(id) || terms.reads.contains(id);
        assert!(
            !twice,
            "a query names `{}` for writing along with another use of it, which would alias it",
            components.info(*id).name
        );
    }
}

impl<D: QueryData, F: QueryFilter> QueryState<D, F> {
    /// Builds a query, registering its components. Panics if its terms alias, naming the component.
    pub fn new(world: &mut World) -> Self {
        let data_ids = D::ids(&mut world.components);
        let filter_ids = F::ids(&mut world.components);
        let mut terms = Terms::default();
        D::declare(data_ids, &mut terms);
        F::declare(filter_ids, &mut terms);
        assert_no_alias(&terms, &world.components);
        QueryState {
            world: world.id,
            data_ids,
            filter_ids,
            required: terms.required,
            excluded: terms.excluded,
            access: Access {
                reads: terms.reads,
                writes: terms.writes,
            },
            matched: Vec::new(),
            next_archetype: 0,
            tested: 0,
        }
    }

    /// What this query reads and writes.
    pub fn access(&self) -> &Access {
        &self.access
    }

    /// How many archetypes have been tested against this query. Each is tested once.
    pub fn archetypes_tested(&self) -> u64 {
        self.tested
    }

    /// How many archetypes match so far.
    pub fn matched_archetypes(&self) -> usize {
        self.matched.len()
    }

    /// Tests archetypes made since the last visit.
    fn update(&mut self, world: &World) {
        assert!(
            self.world == world.id,
            "a query was built for another world, whose component ids differ"
        );
        let count = world.archetypes.len() as u32;
        for index in self.next_archetype..count {
            self.tested += 1;
            let archetype = &world.archetypes[index as usize];
            let has = |id: ComponentId| archetype.has(id);
            if self.required.iter().all(|id| has(*id)) && !self.excluded.iter().any(|id| has(*id)) {
                let layout = archetype.layout();
                self.matched.push(Matched {
                    archetype: index,
                    data: D::cache(self.data_ids, layout, &has),
                    filter: F::cache(self.filter_ids, layout, &has),
                });
            }
        }
        self.next_archetype = count;
    }

    /// Visits every qualifying row, in archetype, chunk and row order.
    pub fn for_each(&mut self, world: &mut World, mut visit: impl for<'a> FnMut(D::Row<'a>)) {
        self.for_each_chunk(world, |mut chunk| {
            for row in chunk.iter_mut() {
                visit(row);
            }
        });
    }

    /// Visits each non-empty chunk of the matching archetypes, in creation order.
    pub fn for_each_chunk(
        &mut self,
        world: &mut World,
        mut visit: impl for<'a> FnMut(ChunkView<'a, D, F>),
    ) {
        self.update(world);
        let World {
            archetypes,
            components,
            const_values,
            sparse,
            ..
        } = world;
        let sparse: *mut SparseSets = sparse;
        for matched in &self.matched {
            archetypes[matched.archetype as usize].each_chunk(|chunk, layout, key| {
                if !chunk.is_empty() {
                    visit(ChunkView {
                        chunk,
                        layout,
                        key,
                        components,
                        const_values,
                        sparse,
                        data: &matched.data,
                        filter: &matched.filter,
                    });
                }
            });
        }
    }
}

/// One chunk in a query's visit.
pub struct ChunkView<'a, D: QueryData, F: QueryFilter> {
    chunk: &'a mut Chunk,
    layout: &'a ChunkLayout,
    key: &'a GroupKey,
    components: &'a Components,
    const_values: &'a SharedStores,
    sparse: *mut SparseSets,
    data: &'a D::Cached,
    filter: &'a F::Cached,
}

impl<D: QueryData, F: QueryFilter> ChunkView<'_, D, F> {
    /// How many live rows this chunk has, qualifying or not.
    pub fn len(&self) -> usize {
        self.chunk.len() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.chunk.is_empty()
    }

    /// This chunk's entities, one per live row, qualifying or not.
    pub fn entities(&self) -> &[Entity] {
        self.chunk.entities(self.layout)
    }

    /// The qualifying rows. The borrow of the view keeps them from overlapping any other use of it.
    pub fn iter_mut(&mut self) -> ChunkRows<'_, D, F> {
        rows_for_query::<D, F>(self.chunk, self.layout, self.sparse, self.data, self.filter)
    }

    fn column_index<T: Component>(&self) -> Option<u32> {
        let id = self.components.id_of(TypeId::of::<T>())?;
        self.layout.column_of(id)
    }

    /// A column's live values, or `None` if this chunk has no such column. Every row is here,
    /// including any a filter would skip.
    pub fn column<T: Component>(&self) -> Option<&[T]> {
        let index = self.column_index::<T>()?;
        Some(self.chunk.column::<T>(self.layout, index))
    }

    /// A column's live values to change, or `None` if this chunk has no such column.
    pub fn column_mut<T: Component>(&mut self) -> Option<&mut [T]> {
        let index = self.column_index::<T>()?;
        Some(self.chunk.column_mut::<T>(self.layout, index))
    }

    /// This chunk's const-shared value, if its archetype has that component.
    pub fn const_shared<T: SharedComponent>(&self) -> Option<&T> {
        let id = self.components.id_of(TypeId::of::<ConstShared<T>>())?;
        let (_, reference) = self.key.iter().find(|(component, _)| *component == id)?;
        self.const_values.get::<T>(SharedRef(*reference))
    }

    /// This chunk's value of a chunk component, if its archetype has one.
    pub fn per_chunk<T: ChunkComponent>(&self) -> Option<&T> {
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        let slot = self.layout.per_chunk_of(id)?;
        Some(self.chunk.per_chunk::<T>(self.layout, slot))
    }

    /// This chunk's value of a chunk component to change, if its archetype has one. A system can test
    /// it before touching any row.
    pub fn per_chunk_mut<T: ChunkComponent>(&mut self) -> Option<&mut T> {
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        let slot = self.layout.per_chunk_of(id)?;
        Some(self.chunk.per_chunk_mut::<T>(self.layout, slot))
    }
}
