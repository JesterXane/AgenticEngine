//! The world: every entity and component, in archetypes and chunks (`docs/design/ecs.md`,
//! "Entities and storage").

use crate::archetype::{Archetype, GroupKey};
use crate::bundle::{Bundle, BundleWriter, ConstShared, NO_COLUMN, PerChunk, Shared};
use crate::commands::{Change, Fold, ItemRef, Kind, Waiting};
use crate::component::{
    ChunkComponent, Churn, Component, ComponentId, Components, SharedComponent, Storage,
};
use crate::entity::{Entities, Entity, Location};
use crate::error::EcsError;
use crate::fast_hash::FastMap;
use crate::shared::{SharedRef, SharedStores};
use crate::sparse::SparseSets;
use crate::storage::{ChunkFetch, Doomed, EnableMask, RowWriter, tag_value, take_tag};
use std::any::TypeId;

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
    /// Whether a value in the bundle decides which chunks it can go in.
    grouped: bool,
}

/// All the entities of one simulation.
#[derive(Debug)]
pub struct World {
    config: WorldConfig,
    entities: Entities,
    components: Components,
    archetypes: Vec<Archetype>,
    /// Looked up, never iterated, so their order can't reach the simulation.
    by_signature: FastMap<Box<[ComponentId]>, u32>,
    bundles: FastMap<TypeId, BundlePlan>,
    shared: SharedStores,
    /// Const-shared values, kept apart so editing an equal shared value can't change them: a
    /// chunk's group is fixed by its value.
    const_values: SharedStores,
    sparse: SparseSets,
    transitions_computed: u64,
    row_moves: u64,
    /// Tables `apply_all` reuses from one sync point to the next.
    pub(crate) fold: Fold,
    /// Lists a visit reuses, so a visit costs no allocation.
    visit_scratch: VisitScratch,
    /// Lists `apply_changes` and `spawn_changes` reuse, so a command costs no allocation here.
    pub(crate) scratch: Scratch,
}

#[derive(Debug, Default)]
struct VisitScratch {
    type_ids: Vec<TypeId>,
    ids: Vec<ComponentId>,
    columns: Vec<u32>,
}

/// A commanded value about to be stored: its component, a const value's reference, its buffer and
/// its place there.
type SetItem = (ComponentId, Option<u32>, u32, ItemRef);

/// Where a commanded value goes once its entity's move is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placement {
    /// The entity already has this component, so the value replaces what's there.
    Direct,
    /// The entity gains it, in this column of the target, if it has one.
    New(Option<u32>),
}

/// The lists commanded changes reuse, and the last transition worked out, since a run of entities
/// usually changes the same way.
#[derive(Default)]
pub(crate) struct Scratch {
    set: Vec<SetItem>,
    direct: Vec<(u32, ItemRef)>,
    sparse_removals: Vec<fn(&mut World, Entity)>,
    gone: Vec<ComponentId>,
    signature: Vec<ComponentId>,
    values: GroupKey,
    new_items: Vec<(Option<u32>, u32, ItemRef)>,
    set_ids: Vec<ComponentId>,
    last_from: u32,
    last_set: Vec<ComponentId>,
    last_gone: Vec<ComponentId>,
    last_to: u32,
    last_placements: Vec<Placement>,
    last_valid: bool,
}

impl std::fmt::Debug for Scratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scratch").finish_non_exhaustive()
    }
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
            by_signature: FastMap::default(),
            bundles: FastMap::default(),
            shared: SharedStores::default(),
            const_values: SharedStores::default(),
            sparse: SparseSets::default(),
            transitions_computed: 0,
            row_moves: 0,
            fold: Fold::default(),
            visit_scratch: VisitScratch::default(),
            scratch: Scratch::default(),
        })
    }

    /// How many times a row has moved to another chunk. Coalesced commands move a row at most once.
    pub fn row_moves(&self) -> u64 {
        self.row_moves
    }

    /// How often a component has been added to and removed from existing entities.
    pub fn churn<T: Component>(&self) -> Churn {
        self.components
            .id_of(TypeId::of::<T>())
            .map_or(Churn::default(), |id| self.components.info(id).churn)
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
        if T::STORAGE == Storage::Sparse {
            if self.sparse.insert(entity, value).is_none() {
                self.components.count_add(id);
            }
            return true;
        }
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
        self.components.count_add(id);
        let to = self.added(from, id);
        let group = self.target_group(at, to, &[]);
        let column = self.archetypes[to as usize].layout().column_of(id);
        self.relocate(
            entity,
            at,
            to,
            group,
            |writer| {
                if let Some(column) = column {
                    writer.write(column, value);
                }
            },
            discard,
        );
        true
    }

    /// Takes a component off an entity, moving its row, and returns it. Returns `None`, doing
    /// nothing, if the handle is stale or the entity has none.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        let at = self.entities.location(entity)?;
        if T::STORAGE == Storage::Sparse {
            let value = self.sparse.remove::<T>(entity)?;
            if let Some(id) = self.components.id_of(TypeId::of::<T>()) {
                self.components.count_remove(id);
            }
            return Some(value);
        }
        let id = self.components.id_of(TypeId::of::<T>())?;
        let from = at.archetype();
        if !self.archetypes[from as usize].has(id) {
            return None;
        }
        self.components.count_remove(id);
        let to = self.removed(from, id);
        let group = self.target_group(at, to, &[]);
        let column = self.archetypes[from as usize].layout().column_of(id);
        Some(self.relocate(
            entity,
            at,
            to,
            group,
            |_| {},
            |mut doomed| match column {
                Some(column) => doomed.take::<T>(column),
                None => take_tag::<T>(),
            },
        ))
    }

    /// The group an entity at `at` joins in archetype `to`: the values it keeps, plus `added`.
    fn target_group(&mut self, at: Location, to: u32, added: &[(ComponentId, u32)]) -> u32 {
        let from = &self.archetypes[at.archetype() as usize];
        let target = &self.archetypes[to as usize];
        if !target.is_grouped() {
            return 0;
        }
        let mut key: GroupKey = from
            .chunk_key(at.chunk())
            .iter()
            .filter(|(id, _)| {
                !added.iter().any(|(new, _)| new == id) && target.const_shared().contains(id)
            })
            .copied()
            .collect();
        key.extend_from_slice(added);
        key.sort_unstable();
        self.archetypes[to as usize].group_for(key)
    }

    /// Moves an entity's row to a chunk of archetype `to`'s group, writing what only the target
    /// has. Every location is settled before `finish` gets the values the row left behind, so a
    /// panicking drop there can't leave one wrong.
    fn relocate<R>(
        &mut self,
        entity: Entity,
        at: Location,
        to: u32,
        group: u32,
        write: impl FnOnce(&mut RowWriter<'_>),
        finish: impl FnOnce(Doomed<'_>) -> R,
    ) -> R {
        self.row_moves += 1;
        let from = at.archetype();
        if from == to {
            let archetype = &mut self.archetypes[from as usize];
            let target_chunk = archetype.open_chunk(group);
            archetype.row_removing(at.chunk());
            let (src, dst, layout) = archetype.two_chunks(at.chunk(), target_chunk);
            let (row, moved, doomed) = src.move_row(layout, at.row(), dst, layout, write);
            drop(doomed);
            archetype.row_added(target_chunk);
            self.entities
                .set_location(entity, Location::new(to, target_chunk, row));
            if let Some(moved) = moved {
                self.entities.set_location(moved, at);
            }
            let archetype = &mut self.archetypes[from as usize];
            let (src, layout) = archetype.chunk_and_layout(at.chunk());
            return finish(src.nothing_doomed(layout));
        }
        let [source, target] = self
            .archetypes
            .get_disjoint_mut([from as usize, to as usize])
            .expect("a move between archetypes has two");
        let target_chunk = target.open_chunk(group);
        let (dst, dst_layout) = target.chunk_and_layout(target_chunk);
        source.row_removing(at.chunk());
        let (src, src_layout) = source.chunk_and_layout(at.chunk());
        let (row, moved, doomed) = src.move_row(src_layout, at.row(), dst, dst_layout, write);
        target.row_added(target_chunk);
        self.entities
            .set_location(entity, Location::new(to, target_chunk, row));
        if let Some(moved) = moved {
            self.entities.set_location(moved, at);
        }
        finish(doomed)
    }

    /// The shared value an entity holds a reference to, if it has one.
    pub fn shared<T: SharedComponent>(&self, entity: Entity) -> Option<&T> {
        let reference = self.shared_ref::<T>(entity)?;
        self.shared.get::<T>(reference)
    }

    fn shared_ref<T: SharedComponent>(&self, entity: Entity) -> Option<SharedRef> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<Shared<T>>())?;
        let archetype = &self.archetypes[at.archetype() as usize];
        let column = archetype.layout().column_of(id)?;
        archetype
            .chunk(at.chunk())
            .column::<SharedRef>(archetype.layout(), column)
            .get(at.row() as usize)
            .copied()
    }

    /// Points this entity alone at a value, giving it one if it had none. An equal value already
    /// stored is shared. Returns false, dropping `value`, if the handle is stale.
    pub fn set_shared<T: SharedComponent>(&mut self, entity: Entity, value: T) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let reference = self.shared.intern(value);
        let id = self.components.register_shared::<T>();
        let from = at.archetype();
        if self.archetypes[from as usize].has(id) {
            self.repoint_shared::<T>(entity, reference);
            return true;
        }
        self.components.count_add(id);
        let to = self.added(from, id);
        let group = self.target_group(at, to, &[]);
        let column = self.archetypes[to as usize]
            .layout()
            .column_of(id)
            .expect("a shared component has a column");
        self.relocate(
            entity,
            at,
            to,
            group,
            |writer| writer.write(column, reference),
            discard,
        );
        true
    }

    /// Points an entity that has a shared component at another of its values.
    pub(crate) fn repoint_shared<T: SharedComponent>(
        &mut self,
        entity: Entity,
        reference: SharedRef,
    ) {
        let at = self.entities.location(entity).expect("the entity is live");
        let id = self
            .components
            .id_of(TypeId::of::<Shared<T>>())
            .expect("the entity has this component");
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let column = archetype
            .layout()
            .column_of(id)
            .expect("a shared component has a column");
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk.column_mut::<SharedRef>(layout, column)[at.row() as usize] = reference;
    }

    /// Edits a shared value for every entity sharing it. If the edit makes it equal another value,
    /// the two stay separate and can diverge again. Returns false, without calling `edit`, if the
    /// handle is stale or the entity has none.
    pub fn update_shared<T: SharedComponent>(
        &mut self,
        entity: Entity,
        edit: impl FnOnce(&mut T),
    ) -> bool {
        let Some(reference) = self.shared_ref::<T>(entity) else {
            return false;
        };
        self.shared.update::<T>(reference, edit);
        true
    }

    /// Takes the reference to a shared value off an entity. The value stays stored. Returns false
    /// if the handle is stale or the entity has none.
    pub fn remove_shared<T: SharedComponent>(&mut self, entity: Entity) -> bool {
        let Some(id) = self.components.id_of(TypeId::of::<Shared<T>>()) else {
            return false;
        };
        self.remove_mark(entity, id)
    }

    /// Takes a storage-free or reference component off an entity.
    fn remove_mark(&mut self, entity: Entity, id: ComponentId) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let from = at.archetype();
        if !self.archetypes[from as usize].has(id) {
            return false;
        }
        self.components.count_remove(id);
        let to = self.removed(from, id);
        let group = self.target_group(at, to, &[]);
        self.relocate(entity, at, to, group, |_| {}, discard);
        true
    }

    /// The final state of a commanded entity's changes: one move at most, then what stays in place.
    pub(crate) fn apply_changes(
        &mut self,
        entity: Entity,
        changes: &[Change],
        waiting: &mut Waiting<'_>,
        scratch: &mut Scratch,
    ) {
        let Some(at) = self.entities.location(entity) else {
            return;
        };
        let from = at.archetype();
        scratch.set_ids.clear();
        for change in changes {
            match *change {
                Change::Set { buffer, item } => {
                    let Kind {
                        component,
                        sparse,
                        needs_prepare,
                    } = waiting.kind(buffer, item, &mut self.components);
                    if sparse {
                        scratch.direct.push((buffer, item));
                    } else {
                        let value = if needs_prepare {
                            waiting.prepare(buffer, item, &mut self.shared, &mut self.const_values)
                        } else {
                            None
                        };
                        scratch.set.push((component, value, buffer, item));
                        scratch.set_ids.push(component);
                    }
                }
                Change::Remove(removal) => match removal.sparse {
                    Some(remove) => scratch.sparse_removals.push(remove),
                    None => {
                        if let Some(id) = self.components.id_of(removal.key)
                            && self.archetypes[from as usize].has(id)
                        {
                            scratch.gone.push(id);
                        }
                    }
                },
            }
        }

        let same_as_last = scratch.last_valid
            && scratch.last_from == from
            && scratch.last_set == scratch.set_ids
            && scratch.last_gone == scratch.gone;
        if !same_as_last {
            let source = &self.archetypes[from as usize];
            scratch.signature.clear();
            scratch.signature.extend_from_slice(source.signature());
            scratch.signature.retain(|id| !scratch.gone.contains(id));
            for id in &scratch.set_ids {
                if !source.has(*id) {
                    scratch.signature.push(*id);
                }
            }
            scratch.signature.sort_unstable();
            let to = if scratch.signature == source.signature() {
                from
            } else {
                self.archetype_for_slice(&scratch.signature)
            };
            let (source, target) = (
                &self.archetypes[from as usize],
                &self.archetypes[to as usize],
            );
            scratch.last_placements.clear();
            for id in &scratch.set_ids {
                scratch.last_placements.push(if source.has(*id) {
                    Placement::Direct
                } else {
                    Placement::New(target.layout().column_of(*id))
                });
            }
            scratch.last_from = from;
            scratch.last_to = to;
            scratch.last_set.clone_from(&scratch.set_ids);
            scratch.last_gone.clone_from(&scratch.gone);
            scratch.last_valid = true;
        }
        let to = scratch.last_to;

        let grouped = self.archetypes[from as usize].is_grouped()
            || self.archetypes[to as usize].is_grouped();
        let (group, stays) = if grouped {
            scratch.values.clear();
            scratch.values.extend(
                scratch
                    .set
                    .iter()
                    .filter_map(|(id, value, _, _)| value.map(|value| (*id, value))),
            );
            let group = self.target_group(at, to, &scratch.values);
            let stays = to == from
                && self.archetypes[to as usize].group_key(group)
                    == self.archetypes[from as usize].chunk_key(at.chunk());
            (group, stays)
        } else {
            (0, to == from)
        };

        for id in &scratch.gone {
            self.components.count_remove(*id);
        }
        scratch.gone.clear();
        let Scratch {
            set,
            direct,
            new_items,
            last_placements,
            ..
        } = &mut *scratch;
        for ((id, _, buffer, item), placement) in set.drain(..).zip(last_placements.iter()) {
            match *placement {
                Placement::Direct => direct.push((buffer, item)),
                Placement::New(column) => {
                    self.components.count_add(id);
                    new_items.push((column, buffer, item));
                }
            }
        }
        if !stays {
            self.relocate(
                entity,
                at,
                to,
                group,
                |writer| {
                    for (column, buffer, item) in new_items.drain(..) {
                        waiting.write_new(buffer, item, writer, column);
                    }
                },
                discard,
            );
        }
        for at in 0..scratch.direct.len() {
            let (buffer, item) = scratch.direct[at];
            waiting.apply_direct(buffer, item, self, entity);
        }
        scratch.direct.clear();
        for at in 0..scratch.sparse_removals.len() {
            (scratch.sparse_removals[at])(self, entity);
        }
        scratch.sparse_removals.clear();
    }

    /// Makes a commanded entity in its final archetype, so it is placed once. A removal among a new
    /// entity's changes names nothing it has, since a later change replaced any earlier one.
    pub(crate) fn spawn_changes(
        &mut self,
        changes: &[Change],
        waiting: &mut Waiting<'_>,
        scratch: &mut Scratch,
    ) -> Entity {
        for change in changes {
            if let Change::Set { buffer, item } = *change {
                let Kind {
                    component,
                    sparse,
                    needs_prepare,
                } = waiting.kind(buffer, item, &mut self.components);
                if sparse {
                    scratch.direct.push((buffer, item));
                } else {
                    let value = if needs_prepare {
                        waiting.prepare(buffer, item, &mut self.shared, &mut self.const_values)
                    } else {
                        None
                    };
                    scratch.set.push((component, value, buffer, item));
                }
            }
        }
        scratch.signature.clear();
        scratch
            .signature
            .extend(scratch.set.iter().map(|(id, _, _, _)| *id));
        scratch.signature.sort_unstable();
        let to = self.archetype_for_slice(&scratch.signature);
        let archetype = &mut self.archetypes[to as usize];
        let group = if archetype.is_grouped() {
            let mut key: GroupKey = scratch
                .set
                .iter()
                .filter_map(|(id, value, _, _)| value.map(|value| (*id, value)))
                .collect();
            key.sort_unstable();
            archetype.group_for(key)
        } else {
            0
        };
        let chunk_index = archetype.open_chunk(group);
        let Scratch { set, new_items, .. } = &mut *scratch;
        for (id, _, buffer, item) in set.drain(..) {
            new_items.push((archetype.layout().column_of(id), buffer, item));
        }
        let (chunk, layout) = archetype.chunk_and_layout(chunk_index);
        let mut row = chunk.begin_row(layout);
        for (column, buffer, item) in new_items.drain(..) {
            waiting.write_new(buffer, item, &mut row, column);
        }
        let entity = self.entities.alloc();
        let row = row.finish(entity);
        archetype.row_added(chunk_index);
        self.entities
            .set_location(entity, Location::new(to, chunk_index, row));
        for at in 0..scratch.direct.len() {
            let (buffer, item) = scratch.direct[at];
            waiting.apply_direct(buffer, item, self, entity);
        }
        scratch.direct.clear();
        entity
    }

    /// Makes many entities with one bundle type. Chunks fill in order, and the bundle's plan is
    /// looked up once. Panics as [`World::spawn`] does.
    pub fn spawn_batch<B: Bundle>(&mut self, bundles: impl IntoIterator<Item = B>) -> Vec<Entity> {
        let bundles = bundles.into_iter();
        let expected = bundles.size_hint().0;
        let mut made = Vec::with_capacity(expected);
        self.entities.reserve(expected);
        if !self.bundles.contains_key(&TypeId::of::<B>()) {
            self.plan_bundle::<B>();
        }
        let plan = self
            .bundles
            .remove(&TypeId::of::<B>())
            .expect("the bundle was just planned");
        if plan.grouped {
            // Each row's values may pick a different chunk.
            for bundle in bundles {
                made.push(self.spawn_with(&plan, bundle));
            }
        } else {
            self.fill_chunks(&plan, bundles, &mut made);
        }
        self.bundles.insert(TypeId::of::<B>(), plan);
        made
    }

    /// How many distinct values of a shared component are stored, including any no entity uses.
    pub fn shared_value_count<T: SharedComponent>(&self) -> u32 {
        self.shared.count::<T>()
    }

    /// How many distinct values of a const-shared component are stored, including any no entity
    /// uses.
    pub fn const_value_count<T: SharedComponent>(&self) -> u32 {
        self.const_values.count::<T>()
    }

    /// The const-shared value of an entity's chunk, if it has one.
    pub fn const_shared<T: SharedComponent>(&self, entity: Entity) -> Option<&T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<ConstShared<T>>())?;
        let key = self.archetypes[at.archetype() as usize].chunk_key(at.chunk());
        let (_, reference) = key.iter().find(|(component, _)| *component == id)?;
        self.const_values.get::<T>(SharedRef(*reference))
    }

    /// Gives an entity this const-shared value, moving its row to a chunk of rows with the same
    /// values. Setting the value it already has moves nothing. Returns false, dropping `value`, if
    /// the handle is stale.
    pub fn set_const_shared<T: SharedComponent>(&mut self, entity: Entity, value: T) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let reference = self.const_values.intern(value).0;
        let id = self.components.register_const_shared::<T>();
        let from = at.archetype();
        let archetype = &self.archetypes[from as usize];
        if archetype.has(id) && archetype.chunk_key(at.chunk()).contains(&(id, reference)) {
            return true;
        }
        let to = if archetype.has(id) {
            from
        } else {
            self.added(from, id)
        };
        let group = self.target_group(at, to, &[(id, reference)]);
        if to != from {
            self.components.count_add(id);
        }
        self.relocate(entity, at, to, group, |_| {}, discard);
        true
    }

    /// Takes a const-shared value off an entity, moving its row. The value stays stored. Returns
    /// false if the handle is stale or the entity has none.
    pub fn remove_const_shared<T: SharedComponent>(&mut self, entity: Entity) -> bool {
        let Some(id) = self.components.id_of(TypeId::of::<ConstShared<T>>()) else {
            return false;
        };
        self.remove_mark(entity, id)
    }

    /// As [`World::for_each_chunk`], over chunks with a const-shared `C`, giving its value once per
    /// chunk.
    pub fn for_each_chunk_const<F: ChunkFetch, C: SharedComponent>(
        &mut self,
        mut visit: impl for<'a> FnMut(&'a [Entity], F::Item<'a>, &'a C),
    ) {
        let Some(mut scratch) = self.begin_visit::<F>() else {
            return;
        };
        let Some(id) = self.components.id_of(TypeId::of::<ConstShared<C>>()) else {
            return;
        };
        let VisitScratch { ids, columns, .. } = &mut scratch;
        for archetype in &mut self.archetypes {
            if !archetype.has(id) {
                continue;
            }
            columns.clear();
            columns.extend(ids.iter().map_while(|id| archetype.layout().column_of(*id)));
            if columns.len() != ids.len() {
                continue;
            }
            let references: Vec<u32> = (0..archetype.chunks().len() as u32)
                .map(|chunk| {
                    archetype
                        .chunk_key(chunk)
                        .iter()
                        .find(|(component, _)| *component == id)
                        .expect("an archetype with the component keys its chunks by it")
                        .1
                })
                .collect();
            let (chunks, layout) = archetype.chunks_and_layout();
            for (chunk, reference) in chunks.iter_mut().zip(references) {
                if !chunk.is_empty() {
                    let value = self
                        .const_values
                        .get::<C>(SharedRef(reference))
                        .expect("a group's value is stored");
                    let (entities, item) = F::fetch(chunk, layout, columns);
                    visit(entities, item, value);
                }
            }
        }
        self.visit_scratch = scratch;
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

    /// Warnings about registered components and stored shared values, for agents and tools.
    pub fn lints(&self) -> Vec<String> {
        let mut lints = self.components.lints().to_vec();
        lints.extend_from_slice(self.shared.lints());
        lints.extend_from_slice(self.const_values.lints());
        lints
    }

    fn archetype_for(&mut self, mut signature: Vec<ComponentId>) -> u32 {
        signature.sort_unstable();
        self.archetype_for_slice(&signature)
    }

    /// The archetype with this sorted signature, made if new.
    fn archetype_for_slice(&mut self, signature: &[ComponentId]) -> u32 {
        if let Some(index) = self.by_signature.get(signature) {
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
        // Cleared first as well: a caught panic from an earlier plan can leave it full.
        self.components.clear_sparse_in_bundle();
        let registered = B::register(&mut self.components, &mut items);
        self.components.clear_sparse_in_bundle();
        if let Err(error) = registered {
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
        let grouped = self.archetypes[archetype as usize].is_grouped();
        self.bundles.insert(
            TypeId::of::<B>(),
            BundlePlan {
                archetype,
                columns,
                grouped,
            },
        );
    }

    /// Makes an entity with these components. Panics if a component can't be stored or the bundle
    /// names one twice.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Entity {
        if !self.bundles.contains_key(&TypeId::of::<B>()) {
            self.plan_bundle::<B>();
        }
        self.spawn_planned(bundle)
    }

    /// Fills one chunk at a time from an ungrouped bundle's values, so the chunk is looked up once
    /// per chunk rather than once per row.
    fn fill_chunks<B: Bundle>(
        &mut self,
        plan: &BundlePlan,
        bundles: impl Iterator<Item = B>,
        made: &mut Vec<Entity>,
    ) {
        let mut bundles = bundles.peekable();
        let archetype = &mut self.archetypes[plan.archetype as usize];
        while bundles.peek().is_some() {
            let chunk_index = archetype.open_chunk(0);
            let (chunk, layout) = archetype.chunk_and_layout(chunk_index);
            let room = layout.capacity() - chunk.len();
            for bundle in bundles.by_ref().take(room as usize) {
                let row = chunk.begin_row(layout);
                let entity =
                    self.entities
                        .alloc_at(Location::new(plan.archetype, chunk_index, row.row()));
                let mut writer = BundleWriter {
                    row,
                    columns: &plan.columns,
                    next: 0,
                    shared: &mut self.shared,
                    sparse: &mut self.sparse,
                    entity,
                };
                bundle.write(&mut writer);
                writer.row.finish(entity);
                made.push(entity);
            }
            archetype.chunk_filled(chunk_index);
        }
    }

    fn spawn_planned<B: Bundle>(&mut self, bundle: B) -> Entity {
        let plan = self
            .bundles
            .remove(&TypeId::of::<B>())
            .expect("the bundle was just planned");
        let entity = self.spawn_with(&plan, bundle);
        self.bundles.insert(TypeId::of::<B>(), plan);
        entity
    }

    fn spawn_with<B: Bundle>(&mut self, plan: &BundlePlan, mut bundle: B) -> Entity {
        let archetype = &mut self.archetypes[plan.archetype as usize];
        let group = if plan.grouped {
            let mut key = GroupKey::new();
            bundle.prepare(&self.components, &mut self.const_values, &mut key);
            key.sort_unstable();
            archetype.group_for(key)
        } else {
            0
        };
        let chunk_index = archetype.open_chunk(group);
        let (chunk, layout) = archetype.chunk_and_layout(chunk_index);
        let row = chunk.begin_row(layout);
        let entity = self
            .entities
            .alloc_at(Location::new(plan.archetype, chunk_index, row.row()));
        let mut writer = BundleWriter {
            row,
            columns: &plan.columns,
            next: 0,
            shared: &mut self.shared,
            sparse: &mut self.sparse,
            entity,
        };
        bundle.write(&mut writer);
        writer.row.finish(entity);
        archetype.row_added(chunk_index);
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
        self.sparse.discard(entity);
        self.entities.free(entity);
        true
    }

    /// An entity's component, if the handle is live and the entity has one.
    ///
    /// A tag has no column, so it reads back as its one possible value.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        let at = self.entities.location(entity)?;
        if T::STORAGE == Storage::Sparse {
            return self.sparse.get::<T>(entity);
        }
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
        if T::STORAGE == Storage::Sparse {
            return self.sparse.get_mut::<T>(entity);
        }
        let id = self.components.id_of(TypeId::of::<T>())?;
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let column = archetype.layout().column_of(id)?;
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk
            .column_mut::<T>(layout, column)
            .get_mut(at.row() as usize)
    }

    /// Turns an entity's component on or off without moving its row or changing its value. New
    /// components start on. Returns false, doing nothing, if the handle is stale or the entity has
    /// none. Panics if `T` isn't marked `ENABLEABLE`.
    pub fn set_enabled<T: Component>(&mut self, entity: Entity, on: bool) -> bool {
        assert!(
            T::ENABLEABLE,
            "`{}` isn't marked ENABLEABLE, so it can't be turned off",
            std::any::type_name::<T>()
        );
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let Some(id) = self.components.id_of(TypeId::of::<T>()) else {
            return false;
        };
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let Some(mask) = archetype.layout().enable_of(id) else {
            return false;
        };
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk.set_enabled(layout, mask, at.row(), on);
        true
    }

    /// Whether an entity's component is on: `None` if the handle is stale or the entity has none.
    /// A component not marked `ENABLEABLE` is always on. [`World::get`] reads a value whether it is
    /// on or off (my judgment: the bit is for queries to skip rows, and the data stays there).
    pub fn is_enabled<T: Component>(&self, entity: Entity) -> Option<bool> {
        let at = self.entities.location(entity)?;
        if T::STORAGE == Storage::Sparse {
            return self.sparse.get::<T>(entity).map(|_| true);
        }
        let id = self.components.id_of(TypeId::of::<T>())?;
        let archetype = &self.archetypes[at.archetype() as usize];
        if !archetype.has(id) {
            return None;
        }
        Some(match archetype.layout().enable_of(id) {
            Some(mask) => {
                archetype
                    .chunk(at.chunk())
                    .is_enabled(archetype.layout(), mask, at.row())
            }
            None => true,
        })
    }

    /// The value of a chunk component on an entity's chunk, if its archetype has one.
    pub fn chunk_component<T: ChunkComponent>(&self, entity: Entity) -> Option<&T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        let archetype = &self.archetypes[at.archetype() as usize];
        let slot = archetype.layout().per_chunk_of(id)?;
        Some(
            archetype
                .chunk(at.chunk())
                .per_chunk::<T>(archetype.layout(), slot),
        )
    }

    /// The value of a chunk component on an entity's chunk to change, if its archetype has one.
    pub fn chunk_component_mut<T: ChunkComponent>(&mut self, entity: Entity) -> Option<&mut T> {
        let at = self.entities.location(entity)?;
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let slot = archetype.layout().per_chunk_of(id)?;
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        Some(chunk.per_chunk_mut::<T>(layout, slot))
    }

    /// Visits every non-empty chunk with this chunk component, giving its value and the chunk's
    /// entities, so a system can test the value before touching any row.
    pub fn for_each_chunk_component<T: ChunkComponent>(
        &mut self,
        mut visit: impl FnMut(&mut T, &[Entity]),
    ) {
        let Some(id) = self.components.id_of(TypeId::of::<PerChunk<T>>()) else {
            return;
        };
        for archetype in &mut self.archetypes {
            let Some(slot) = archetype.layout().per_chunk_of(id) else {
                continue;
            };
            let (chunks, layout) = archetype.chunks_and_layout();
            for chunk in chunks {
                if !chunk.is_empty() {
                    let (value, entities) = chunk.per_chunk_and_entities::<T>(layout, slot);
                    visit(value, entities);
                }
            }
        }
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
        let Some(mut scratch) = self.begin_visit::<F>() else {
            return;
        };
        let VisitScratch { ids, columns, .. } = &mut scratch;
        for archetype in &mut self.archetypes {
            columns.clear();
            columns.extend(ids.iter().map_while(|id| archetype.layout().column_of(*id)));
            if columns.len() != ids.len() {
                continue;
            }
            let (chunks, layout) = archetype.chunks_and_layout();
            for chunk in chunks {
                if !chunk.is_empty() {
                    let (entities, item) = F::fetch(chunk, layout, columns);
                    visit(entities, item);
                }
            }
        }
        self.visit_scratch = scratch;
    }

    /// As [`World::for_each_chunk`], over chunks with a chunk component `C`, giving its value to
    /// change, so a system can decide from it whether to touch the rows at all.
    pub fn for_each_chunk_with<F: ChunkFetch, C: ChunkComponent>(
        &mut self,
        mut visit: impl for<'a> FnMut(&'a [Entity], F::Item<'a>, &'a mut C),
    ) {
        let Some(mut scratch) = self.begin_visit::<F>() else {
            return;
        };
        let Some(id) = self.components.id_of(TypeId::of::<PerChunk<C>>()) else {
            return;
        };
        let VisitScratch { ids, columns, .. } = &mut scratch;
        for archetype in &mut self.archetypes {
            let Some(slot) = archetype.layout().per_chunk_of(id) else {
                continue;
            };
            columns.clear();
            columns.extend(ids.iter().map_while(|id| archetype.layout().column_of(*id)));
            if columns.len() != ids.len() {
                continue;
            }
            let (chunks, layout) = archetype.chunks_and_layout();
            for chunk in chunks {
                if !chunk.is_empty() {
                    let (entities, item, value) =
                        chunk.fetch_with_value::<F, C>(layout, columns, slot);
                    visit(entities, item, value);
                }
            }
        }
        self.visit_scratch = scratch;
    }

    /// The const-shared value of a chunk's group, even while the chunk is empty, for tools drawing
    /// [`World::chunk_stats`]. `None` if that chunk's archetype has no such component.
    pub fn chunk_const_shared<T: SharedComponent>(&self, archetype: u32, chunk: u32) -> Option<&T> {
        let id = self.components.id_of(TypeId::of::<ConstShared<T>>())?;
        let archetype = self.archetypes.get(archetype as usize)?;
        let (_, reference) = archetype
            .chunk_key(chunk)
            .iter()
            .find(|(component, _)| *component == id)?;
        self.const_values.get::<T>(SharedRef(*reference))
    }

    /// As [`World::for_each_chunk`], over archetypes with component `M` as well, giving `M`'s enable
    /// bits for the chunk's rows. `M` may be a tag. Phase 1's queries will skip off rows for you.
    pub fn for_each_chunk_masked<F: ChunkFetch, M: Component>(
        &mut self,
        mut visit: impl for<'a> FnMut(&'a [Entity], F::Item<'a>, EnableMask<'a>),
    ) {
        assert!(
            M::ENABLEABLE,
            "`{}` isn't marked ENABLEABLE, so it has no enable bits",
            std::any::type_name::<M>()
        );
        let Some(mut scratch) = self.begin_visit::<F>() else {
            return;
        };
        let Some(masked) = self.components.id_of(TypeId::of::<M>()) else {
            return;
        };
        let VisitScratch { ids, columns, .. } = &mut scratch;
        for archetype in &mut self.archetypes {
            let Some(mask) = archetype.layout().enable_of(masked) else {
                continue;
            };
            columns.clear();
            columns.extend(ids.iter().map_while(|id| archetype.layout().column_of(*id)));
            if columns.len() != ids.len() {
                continue;
            }
            let (chunks, layout) = archetype.chunks_and_layout();
            for chunk in chunks {
                if !chunk.is_empty() {
                    let (entities, item, bits) = chunk.fetch_masked::<F>(layout, columns, mask);
                    visit(entities, item, bits);
                }
            }
        }
        self.visit_scratch = scratch;
    }

    /// Takes the reused lists with the components a visit names filled in, or `None` if one was
    /// never registered, in which case no entity has it. Panics if one is sparse.
    fn begin_visit<F: ChunkFetch>(&mut self) -> Option<VisitScratch> {
        let mut scratch = std::mem::take(&mut self.visit_scratch);
        scratch.type_ids.clear();
        scratch.ids.clear();
        F::type_ids(&mut scratch.type_ids);
        for type_id in &scratch.type_ids {
            match self.components.id_of(*type_id) {
                Some(id) => {
                    let info = self.components.info(id);
                    assert!(
                        !info.sparse,
                        "`{}` is stored sparse, so it has no column; use for_each_sparse",
                        info.name
                    );
                    scratch.ids.push(id);
                }
                None => {
                    self.visit_scratch = scratch;
                    return None;
                }
            }
        }
        Some(scratch)
    }

    /// Visits every value of a sparse component with its entity, in the dense array's order, which
    /// is deterministic but not insertion order, since removal is by swap-remove. Phase 1's queries
    /// will join these with chunks.
    pub fn for_each_sparse<T: Component>(&mut self, visit: impl FnMut(Entity, &mut T)) {
        self.sparse.for_each::<T>(visit);
    }

    /// How many entities have a value of a sparse component.
    pub fn sparse_len<T: Component>(&self) -> u32 {
        self.sparse.count::<T>()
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

/// Drops what a move left behind, for callers that want nothing from it.
fn discard(_: Doomed<'_>) {}
