//! The world hash (`DECISIONS.md`, "ECS deterministic mode" and "ECS determinism, step 6"): a fingerprint
//! of what a game opted in, written in storage order so it also catches rows arranged differently.

use crate::component::{ChunkComponent, Component, ComponentId, SharedComponent, Storage};
use crate::dsl::short_name;
use crate::entity::Entity;
use crate::storage::{Chunk, ChunkLayout};
use crate::world::World;
use engine_core::state_hash::{StateHash, StateHasher};
use std::any::TypeId;

/// Hashes one row's value of a component.
type RowHash = fn(&World, &Chunk, &ChunkLayout, ComponentId, u32, Entity, &mut StateHasher);
/// Hashes one chunk's value of a chunk component.
type ChunkHash = fn(&Chunk, &ChunkLayout, ComponentId, &mut StateHasher);
/// Hashes something the whole world holds one of: a sparse set, or a resource.
type WorldHash = fn(&World, &mut StateHasher);

/// What a world has been told to hash. Each list is in the order registered.
#[derive(Default)]
pub(crate) struct Hashed {
    rows: Vec<(ComponentId, RowHash)>,
    chunks: Vec<(ComponentId, ChunkHash)>,
    sparse: Vec<(ComponentId, WorldHash)>,
    resources: Vec<(TypeId, WorldHash)>,
}

impl std::fmt::Debug for Hashed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hashed")
            .field("rows", &self.rows.len())
            .field("chunks", &self.chunks.len())
            .field("sparse", &self.sparse.len())
            .field("resources", &self.resources.len())
            .finish()
    }
}

impl StateHash for Entity {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.index().hash_state(hasher);
        self.generation().hash_state(hasher);
    }
}

fn hash_row<T: Component + StateHash>(
    _: &World,
    chunk: &Chunk,
    layout: &ChunkLayout,
    id: ComponentId,
    row: u32,
    _: Entity,
    hasher: &mut StateHasher,
) {
    // A tag has no column: being in the archetype, which is hashed, says all there is.
    if let Some(column) = layout.column_of(id) {
        chunk.column::<T>(layout, column)[row as usize].hash_state(hasher);
    }
    if let Some(mask) = layout.enable_of(id) {
        chunk.is_enabled(layout, mask, row).hash_state(hasher);
    }
}

fn hash_shared<T: SharedComponent + StateHash>(
    world: &World,
    _: &Chunk,
    _: &ChunkLayout,
    _: ComponentId,
    _: u32,
    entity: Entity,
    hasher: &mut StateHasher,
) {
    world.shared::<T>(entity).hash_option(hasher);
}

fn hash_const_shared<T: SharedComponent + StateHash>(
    world: &World,
    _: &Chunk,
    _: &ChunkLayout,
    _: ComponentId,
    _: u32,
    entity: Entity,
    hasher: &mut StateHasher,
) {
    world.const_shared::<T>(entity).hash_option(hasher);
}

/// Writes whether a value is there, then the value.
trait HashOption {
    fn hash_option(&self, hasher: &mut StateHasher);
}

impl<T: StateHash> HashOption for Option<&T> {
    fn hash_option(&self, hasher: &mut StateHasher) {
        self.is_some().hash_state(hasher);
        if let Some(value) = self {
            value.hash_state(hasher);
        }
    }
}

fn hash_per_chunk<T: ChunkComponent + StateHash>(
    chunk: &Chunk,
    layout: &ChunkLayout,
    id: ComponentId,
    hasher: &mut StateHasher,
) {
    if let Some(slot) = layout.per_chunk_of(id) {
        chunk.per_chunk::<T>(layout, slot).hash_state(hasher);
    }
}

fn hash_sparse<T: Component + StateHash>(world: &World, hasher: &mut StateHasher) {
    u64::from(world.sparse.count::<T>()).hash_state(hasher);
    world.sparse.for_each_shared::<T>(|entity, value| {
        entity.hash_state(hasher);
        value.hash_state(hasher);
    });
}

fn hash_resource<T: StateHash + Send + Sync + 'static>(world: &World, hasher: &mut StateHasher) {
    world.resource::<T>().hash_option(hasher);
}

fn add_once<K: PartialEq + Copy, F: Copy>(list: &mut Vec<(K, F)>, key: K, function: F) {
    if !list.iter().any(|(existing, _)| *existing == key) {
        list.push((key, function));
    }
}

fn registered<T>(id: Result<ComponentId, crate::error::EcsError>) -> ComponentId {
    match id {
        Ok(id) => id,
        Err(error) => panic!("{} can't be hashed: {error}", std::any::type_name::<T>()),
    }
}

impl World {
    /// Adds a component to [`World::state_hash`]: each row's value and enable bit, or a sparse set's
    /// values. Panics where [`World::spawn`] would, if it could never be stored.
    pub fn register_hashed<T: Component + StateHash>(&mut self) {
        let id = registered::<T>(self.components.register::<T>());
        if T::STORAGE == Storage::Sparse {
            add_once(&mut self.hashed.sparse, id, hash_sparse::<T> as WorldHash);
        } else {
            add_once(&mut self.hashed.rows, id, hash_row::<T> as RowHash);
        }
    }

    /// Adds a `Shared` component's values to [`World::state_hash`].
    pub fn register_hashed_shared<T: SharedComponent + StateHash>(&mut self) {
        let id = self.components.register_shared::<T>();
        add_once(&mut self.hashed.rows, id, hash_shared::<T> as RowHash);
    }

    /// Adds a `ConstShared` component's values to [`World::state_hash`].
    pub fn register_hashed_const_shared<T: SharedComponent + StateHash>(&mut self) {
        let id = self.components.register_const_shared::<T>();
        add_once(&mut self.hashed.rows, id, hash_const_shared::<T> as RowHash);
    }

    /// Adds a `PerChunk` component's values to [`World::state_hash`].
    pub fn register_hashed_per_chunk<T: ChunkComponent + StateHash>(&mut self) {
        let id = registered::<T>(self.components.register_per_chunk::<T>());
        add_once(
            &mut self.hashed.chunks,
            id,
            hash_per_chunk::<T> as ChunkHash,
        );
    }

    /// Adds a resource to [`World::state_hash`], including whether it's set.
    pub fn register_hashed_resource<T: StateHash + Send + Sync + 'static>(&mut self) {
        add_once(
            &mut self.hashed.resources,
            TypeId::of::<T>(),
            hash_resource::<T> as WorldHash,
        );
    }

    /// A fingerprint of the step count, every entity and what was opted in, for repeat-run tests and
    /// desync checks. It
    /// goes in storage order: archetypes, chunks and rows, then sparse sets and resources in the order
    /// registered. The same values in a different row order hash differently, since that would change
    /// later iteration order. The guarantee is for one binary on one platform.
    pub fn state_hash(&self) -> u64 {
        let mut hasher = StateHasher::new();
        self.step.hash_state(&mut hasher);
        u64::from(self.len()).hash_state(&mut hasher);
        let hashed = &self.hashed;
        for archetype in &self.archetypes {
            if archetype.chunks().iter().all(Chunk::is_empty) {
                continue;
            }
            let layout = archetype.layout();
            // Which opted-in components this archetype has, which is how a tag is counted.
            for (id, _) in hashed.rows.iter().filter(|(id, _)| archetype.has(*id)) {
                id.index().hash_state(&mut hasher);
            }
            for chunk in archetype.chunks() {
                u64::from(chunk.len()).hash_state(&mut hasher);
                for (id, hash) in &hashed.chunks {
                    hash(chunk, layout, *id, &mut hasher);
                }
                for (row, entity) in chunk.entities(layout).iter().enumerate() {
                    entity.hash_state(&mut hasher);
                    for (id, hash) in hashed.rows.iter().filter(|(id, _)| archetype.has(*id)) {
                        hash(self, chunk, layout, *id, row as u32, *entity, &mut hasher);
                    }
                }
            }
        }
        for (_, hash) in &hashed.sparse {
            hash(self, &mut hasher);
        }
        for (_, hash) in &hashed.resources {
            hash(self, &mut hasher);
        }
        hasher.finish()
    }

    /// Warnings for what isn't in the hash, once something has been opted in.
    pub(crate) fn hash_lints(&self) -> Vec<String> {
        let hashed = &self.hashed;
        let nothing = hashed.rows.is_empty()
            && hashed.chunks.is_empty()
            && hashed.sparse.is_empty()
            && hashed.resources.is_empty();
        if nothing {
            return Vec::new();
        }
        let mut lints = Vec::new();
        for id in self.components.ids() {
            let opted = hashed.rows.iter().any(|(other, _)| *other == id)
                || hashed.chunks.iter().any(|(other, _)| *other == id)
                || hashed.sparse.iter().any(|(other, _)| *other == id);
            if !opted {
                lints.push(format!(
                    "component `{}` isn't in the state hash; a run could drift in it unnoticed, so add \
                     it with the matching `register_hashed` call",
                    self.components.info(id).short_name()
                ));
            }
        }
        for (id, name) in self.resources.names() {
            if !hashed.resources.iter().any(|(other, _)| other == id) {
                lints.push(format!(
                    "resource `{}` isn't in the state hash; a run could drift in it unnoticed, so add \
                     it with `register_hashed_resource`",
                    short_name(name)
                ));
            }
        }
        lints
    }
}
