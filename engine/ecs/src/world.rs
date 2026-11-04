//! The world: every entity and component, in archetypes and chunks (`docs/design/ecs.md`,
//! "Entities and storage").

use crate::archetype::Archetype;
use crate::bundle::{Bundle, BundleWriter, NO_COLUMN};
use crate::component::{Component, ComponentId, Components};
use crate::entity::{Entities, Entity, Location};
use crate::error::EcsError;
use crate::storage::{ChunkFetch, tag_value, take_tag};
use std::any::TypeId;
use std::collections::HashMap;

/// Settings passed in when a world is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldConfig {
    /// A chunk's size in bytes: a power of two from 4 KiB to 256 KiB (the range is my judgment;
    /// 256 KiB keeps every row number inside a [`Location`]).
    pub chunk_bytes: u32,
}

impl Default for WorldConfig {
    fn default() -> WorldConfig {
        WorldConfig {
            chunk_bytes: 16_384,
        }
    }
}

/// One chunk's fill, for overlays and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkStat {
    pub archetype: u32,
    pub chunk: u32,
    pub len: u32,
    pub capacity: u32,
}

/// A bundle type's archetype and where each of its items goes, computed once.
#[derive(Debug)]
struct BundlePlan {
    archetype: u32,
    columns: Box<[u32]>,
}

/// All the entities of one simulation.
#[derive(Debug)]
pub struct World {
    config: WorldConfig,
    entities: Entities,
    components: Components,
    archetypes: Vec<Archetype>,
    /// Looked up, never iterated, so their order can't reach the simulation.
    by_signature: HashMap<Box<[ComponentId]>, u32>,
    bundles: HashMap<TypeId, BundlePlan>,
    transitions_computed: u64,
}

impl Default for World {
    fn default() -> World {
        World::new()
    }
}

impl World {
    pub fn new() -> World {
        World::with_config(WorldConfig::default()).expect("the default config is valid")
    }

    pub fn with_config(config: WorldConfig) -> Result<World, EcsError> {
        let bytes = config.chunk_bytes;
        if !bytes.is_power_of_two() || !(4096..=262_144).contains(&bytes) {
            return Err(EcsError::BadChunkSize { chunk_bytes: bytes });
        }
        Ok(World {
            config,
            entities: Entities::new(),
            components: Components::new(bytes),
            archetypes: Vec::new(),
            by_signature: HashMap::new(),
            bundles: HashMap::new(),
            transitions_computed: 0,
        })
    }

    /// How many archetypes exist.
    pub fn archetype_count(&self) -> u32 {
        self.archetypes.len() as u32
    }

    /// How many add or remove transitions have been worked out. Each is worked out once, and its
    /// reverse comes with it.
    pub fn transitions_computed(&self) -> u64 {
        self.transitions_computed
    }

    /// The archetype that `from` becomes when `component` is added, computed on first use.
    fn added(&mut self, from: u32, component: ComponentId) -> u32 {
        if let Some(to) = self.archetypes[from as usize].add_edge(component) {
            return to;
        }
        let mut signature = self.archetypes[from as usize].signature().to_vec();
        signature.push(component);
        let to = self.archetype_for(signature);
        self.link(from, component, to);
        to
    }

    /// The archetype that `from` becomes when `component` is removed, computed on first use.
    fn removed(&mut self, from: u32, component: ComponentId) -> u32 {
        if let Some(to) = self.archetypes[from as usize].remove_edge(component) {
            return to;
        }
        let mut signature = self.archetypes[from as usize].signature().to_vec();
        signature.retain(|id| *id != component);
        let to = self.archetype_for(signature);
        self.link(to, component, from);
        to
    }

    /// Records the transition both ways: `smaller` plus `component` is `larger`.
    fn link(&mut self, smaller: u32, component: ComponentId, larger: u32) {
        self.archetypes[smaller as usize].set_add_edge(component, larger);
        self.archetypes[larger as usize].set_remove_edge(component, smaller);
        self.transitions_computed += 1;
    }

    /// Gives an entity a component, moving its row if it didn't have one and replacing the value
    /// if it did. Returns false, dropping `value`, if the handle is stale. Panics if the component
    /// can't be stored.
    pub fn insert<T: Component>(&mut self, entity: Entity, value: T) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let id = match self.components.register::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        };
        let from = at.archetype();
        if self.archetypes[from as usize].has(id) {
            let archetype = &mut self.archetypes[from as usize];
            // A tag has no column and its one value has nothing to replace.
            if let Some(column) = archetype.layout().column_of(id) {
                let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
                chunk.column_mut::<T>(layout, column)[at.row() as usize] = value;
            }
            return true;
        }
        let to = self.added(from, id);
        let [source, target] = self
            .archetypes
            .get_disjoint_mut([from as usize, to as usize])
            .expect("adding a component leads to another archetype");
        let target_chunk = target.open_chunk();
        let target_column = target.layout().column_of(id);
        let (dst, dst_layout) = target.chunk_and_layout(target_chunk);
        source.row_removing(at.chunk());
        let (src, src_layout) = source.chunk_and_layout(at.chunk());
        let (row, moved, doomed) = src.move_row(src_layout, at.row(), dst, dst_layout, |writer| {
            if let Some(column) = target_column {
                writer.write(column, value);
            }
        });
        target.row_added(target_chunk);
        self.entities
            .set_location(entity, Location::new(to, target_chunk, row));
        if let Some(moved) = moved {
            self.entities.set_location(moved, at);
        }
        drop(doomed);
        true
    }

    /// Takes a component off an entity, moving its row, and returns it. Returns `None`, doing
    /// nothing, if the handle is stale or the entity has none.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<T>())?;
        let from = at.archetype();
        if !self.archetypes[from as usize].has(id) {
            return None;
        }
        let to = self.removed(from, id);
        let [source, target] = self
            .archetypes
            .get_disjoint_mut([from as usize, to as usize])
            .expect("removing a component leads to another archetype");
        let source_column = source.layout().column_of(id);
        let target_chunk = target.open_chunk();
        let (dst, dst_layout) = target.chunk_and_layout(target_chunk);
        source.row_removing(at.chunk());
        let (src, src_layout) = source.chunk_and_layout(at.chunk());
        let (row, moved, mut doomed) = src.move_row(src_layout, at.row(), dst, dst_layout, |_| {});
        target.row_added(target_chunk);
        self.entities
            .set_location(entity, Location::new(to, target_chunk, row));
        if let Some(moved) = moved {
            self.entities.set_location(moved, at);
        }
        Some(match source_column {
            Some(column) => doomed.take::<T>(column),
            None => take_tag::<T>(),
        })
    }

    /// How many entities are live.
    pub fn len(&self) -> u32 {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Whether the handle is still live.
    pub fn contains(&self, entity: Entity) -> bool {
        self.entities.contains(entity)
    }

    /// Where a live entity is.
    pub fn location(&self, entity: Entity) -> Option<Location> {
        self.entities.location(entity)
    }

    /// Adds a component type ahead of its first use. [`World::spawn`] does this itself, but
    /// panics where this returns an error.
    pub fn register<T: Component>(&mut self) -> Result<ComponentId, EcsError> {
        self.components.register::<T>()
    }

    /// Warnings about registered components, for agents and tools.
    pub fn lints(&self) -> &[String] {
        self.components.lints()
    }

    fn archetype_for(&mut self, mut signature: Vec<ComponentId>) -> u32 {
        signature.sort_unstable();
        if let Some(index) = self.by_signature.get(signature.as_slice()) {
            return *index;
        }
        let index = u32::try_from(self.archetypes.len()).expect("under 2^32 archetypes");
        assert!(index <= Location::MAX_ARCHETYPE, "too many archetypes");
        let signature: Box<[ComponentId]> = signature.into();
        let archetype =
            Archetype::new(signature.clone(), &self.components, self.config.chunk_bytes)
                .unwrap_or_else(|error| {
                    let names: Vec<_> = signature
                        .iter()
                        .map(|id| self.components.info(*id).name)
                        .collect();
                    panic!("components {names:?} does not fit in one chunk: {error:?}")
                });
        self.archetypes.push(archetype);
        self.by_signature.insert(signature, index);
        index
    }

    fn plan_bundle<B: Bundle>(&mut self) {
        let mut items = Vec::new();
        if let Err(error) = B::register(&mut self.components, &mut items) {
            panic!("{error}");
        }
        for (i, id) in items.iter().enumerate() {
            assert!(
                !items[..i].contains(id),
                "a bundle names `{}` twice",
                self.components.info(*id).name
            );
        }
        let archetype = self.archetype_for(items.clone());
        let layout = self.archetypes[archetype as usize].layout();
        let columns = items
            .iter()
            .map(|id| layout.column_of(*id).unwrap_or(NO_COLUMN))
            .collect();
        self.bundles
            .insert(TypeId::of::<B>(), BundlePlan { archetype, columns });
    }

    /// Makes an entity with these components. Panics if a component can't be stored or the bundle
    /// names one twice.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        if !self.bundles.contains_key(&TypeId::of::<B>()) {
            self.plan_bundle::<B>();
        }
        let plan = &self.bundles[&TypeId::of::<B>()];
        let archetype = &mut self.archetypes[plan.archetype as usize];
        let chunk_index = archetype.open_chunk();
        let (chunk, layout) = archetype.chunk_and_layout(chunk_index);
        let mut writer = BundleWriter {
            row: chunk.begin_row(layout),
            columns: &plan.columns,
            next: 0,
        };
        bundle.write(&mut writer);
        let entity = self.entities.alloc();
        let row = writer.row.finish(entity);
        archetype.row_added(chunk_index);
        self.entities
            .set_location(entity, Location::new(plan.archetype, chunk_index, row));
        entity
    }

    /// Removes an entity, dropping its components. Returns false, doing nothing, if the handle is
    /// stale.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let archetype = &mut self.archetypes[at.archetype() as usize];
        archetype.row_removing(at.chunk());
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        let moved = chunk.swap_remove(layout, at.row());
        if let Some(moved) = moved {
            self.entities.set_location(moved, at);
        }
        self.entities.free(entity);
        true
    }

    /// An entity's component, if the handle is live and the entity has one.
    ///
    /// A tag has no column, so it reads back as its one possible value.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<T>())?;
        let archetype = &self.archetypes[at.archetype() as usize];
        if !archetype.has(id) {
            return None;
        }
        if size_of::<T>() == 0 {
            return Some(tag_value::<T>());
        }
        let column = archetype.layout().column_of(id)?;
        let chunk = archetype.chunk(at.chunk());
        chunk
            .column::<T>(archetype.layout(), column)
            .get(at.row() as usize)
    }

    /// An entity's component to change, if the handle is live and the entity has one with a column.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<T>())?;
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let column = archetype.layout().column_of(id)?;
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk
            .column_mut::<T>(layout, column)
            .get_mut(at.row() as usize)
    }

    /// How many columns a live entity's archetype has, tags not counted.
    pub fn column_count(&self, entity: Entity) -> Option<u32> {
        let at = self.entities.location(entity)?;
        Some(
            self.archetypes[at.archetype() as usize]
                .layout()
                .column_count(),
        )
    }

    /// Visits every non-empty chunk holding all the named components, archetypes and chunks in
    /// creation order, giving the chunk's entities and one slice per component. Name `&T` to read
    /// and `&mut T` to write. Phase 1's queries will replace this. Panics if a component is named
    /// twice.
    pub fn for_each_chunk<F: ChunkFetch>(
        &mut self,
        mut visit: impl for<'a> FnMut(&'a [Entity], F::Item<'a>),
    ) {
        let mut type_ids = Vec::new();
        F::type_ids(&mut type_ids);
        let mut ids = Vec::with_capacity(type_ids.len());
        for type_id in type_ids {
            match self.components.id_of(type_id) {
                Some(id) => ids.push(id),
                // Never registered, so no entity has it.
                None => return,
            }
        }
        let mut columns = Vec::with_capacity(ids.len());
        for archetype in &mut self.archetypes {
            columns.clear();
            columns.extend(ids.iter().map_while(|id| archetype.layout().column_of(*id)));
            if columns.len() != ids.len() {
                continue;
            }
            let (chunks, layout) = archetype.chunks_and_layout();
            for chunk in chunks {
                if !chunk.is_empty() {
                    let (entities, item) = F::fetch(chunk, layout, &columns);
                    visit(entities, item);
                }
            }
        }
    }

    /// Every chunk's fill, in archetype and creation order. An archetype with no chunks yet gets
    /// no entry.
    pub fn chunk_stats(&self) -> Vec<ChunkStat> {
        let mut stats = Vec::new();
        for (a, archetype) in self.archetypes.iter().enumerate() {
            for (c, chunk) in archetype.chunks().iter().enumerate() {
                stats.push(ChunkStat {
                    archetype: a as u32,
                    chunk: c as u32,
                    len: chunk.len(),
                    capacity: archetype.layout().capacity(),
                });
            }
        }
        stats
    }
}
