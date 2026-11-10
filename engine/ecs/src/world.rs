//! The world: every entity and component, in archetypes and chunks (`docs/design/ecs.md`,
//! "Entities and storage").

use crate::archetype::{Archetype, GroupKey};
use crate::bundle::{Bundle, BundleWriter, ConstShared, NO_COLUMN, PerChunk, Shared};
use crate::commands::{Change, CommandBuffer, Fold, ItemRef, Kind, Waiting};
use crate::component::{
    ChunkComponent, Churn, Component, ComponentId, Components, HookKind, SharedComponent, Storage,
};
use crate::entity::{Entities, Entity, Location};
use crate::error::EcsError;
use crate::executor::Pool;
use crate::fast_hash::FastMap;
use crate::hash::Hashed;
use crate::hook::{HOOK_DEPTH, HookWorld};
use crate::message::{Messages, ReaderId};
use crate::observer::{Delta, EventKey, Firing, Observers};
use crate::profile::{ProfileBase, StorageThresholds};
use crate::resource::Resources;
use crate::shared::{SharedRef, SharedStores};
use crate::signal::Timers;
use crate::sparse::SparseSets;
use crate::storage::{Doomed, RowWriter, tag_value, take_tag};
use std::any::TypeId;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// The `Pcg32` stream stable entity ids are drawn on, apart from any other draw from the same seed.
const STABLE_ID_STREAM: u64 = 0x57ab_1e1d;

/// Settings passed in when a world is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldConfig {
    /// A chunk's size in bytes: a power of two from 4 KiB to 256 KiB (the range is my judgment;
    /// 256 KiB keeps every row number inside a [`Location`]).
    pub chunk_bytes: u32,
    /// How many threads this world's systems and chunk visits run on.
    pub threads: Threads,
    /// Applies each sync point's commands by system, then entity, for lockstep or rollback. Every
    /// world is repeatable on any thread count; this also stops results depending on how rows are
    /// arranged across chunks (`DECISIONS.md`, "ECS determinism, step 6").
    pub deterministic: bool,
    /// How many fixed steps the host runs each second, for turning tick rates into steps
    /// (`DECISIONS.md`, "ECS LOD bands").
    pub step_hz: u32,
    /// Collects per-system numbers for `Schedule::profile` (`DECISIONS.md`, "ECS profiler").
    pub profile: bool,
    /// Seeds the world's draws, such as stable entity ids (`DECISIONS.md`, "ECS stable ids, step 3").
    pub seed: u64,
}

/// How many threads a world runs on, counting the one that calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Threads {
    /// One per core.
    #[default]
    PerCore,
    /// This many. One starts no threads and runs everything in order.
    Exactly(u32),
}

impl Threads {
    /// The number to use. On Wasm, that's one unless a threaded build's host set how to start threads
    /// (`DECISIONS.md`, "ECS on the web, step 8").
    fn resolve(self) -> u32 {
        #[cfg(not(loom))]
        let web = crate::executor::thread_starter_count();
        #[cfg(loom)]
        let web: Option<u32> = None;
        if cfg!(target_arch = "wasm32") && web.is_none() {
            return 1;
        }
        match (self, web) {
            (Threads::PerCore, Some(count)) => count,
            (Threads::PerCore, None) => {
                std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
            }
            (Threads::Exactly(count), _) => count,
        }
    }
}

impl Default for WorldConfig {
    fn default() -> WorldConfig {
        WorldConfig {
            chunk_bytes: 16_384,
            threads: Threads::PerCore,
            deterministic: false,
            step_hz: 60,
            profile: false,
            seed: 0,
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

static NEXT_WORLD: AtomicU64 = AtomicU64::new(0);

/// All the entities of one simulation.
#[derive(Debug)]
pub struct World {
    /// Tells worlds apart, since component ids are per world.
    pub(crate) id: u64,
    config: WorldConfig,
    entities: Entities,
    pub(crate) components: Components,
    pub(crate) archetypes: Vec<Archetype>,
    /// Looked up, never iterated, so their order can't reach the simulation.
    by_signature: FastMap<Box<[ComponentId]>, u32>,
    bundles: FastMap<TypeId, BundlePlan>,
    /// Each template's plan, by name, dropped whenever traits or templates load. Looked up, never
    /// iterated.
    template_plans: FastMap<String, BundlePlan>,
    shared: SharedStores,
    /// Const-shared values, kept apart so editing an equal shared value can't change them: a
    /// chunk's group is fixed by its value.
    pub(crate) const_values: SharedStores,
    pub(crate) sparse: SparseSets,
    pub(crate) resources: Resources,
    /// Message queues and removal tracking.
    pub(crate) messages: Messages,
    /// What hooks have recorded and not yet applied.
    hook_commands: CommandBuffer,
    /// Observers, by event.
    pub(crate) observers: Observers,
    /// Delayed signals, by the step they're due in.
    pub(crate) timers: Timers,
    /// Loaded traits and templates (`DECISIONS.md`, "ECS templates, step 10").
    pub(crate) templates: crate::template::Templates,
    /// The event being delivered, while its observers run.
    pub(crate) firing: Option<Firing>,
    /// What observers have recorded and not yet applied, in the order they ran.
    pub(crate) observer_commands: Vec<CommandBuffer>,
    /// How many rounds of hook commands are applying, one inside another.
    hook_depth: u32,
    /// The hooks and observers that recorded commands in the rounds so far, for a message if they
    /// never stop.
    pub(crate) hook_chain: Vec<String>,
    /// The system whose deferred command is acting, for a refusal's message.
    pub(crate) recorder: Option<String>,
    /// The names of the systems whose buffers a schedule's sync point is applying, by group.
    pub(crate) recorder_names: Vec<Option<String>>,
    pub(crate) hashed: Hashed,
    /// How many fixed steps have run, which says which chunks are due.
    pub(crate) step: u64,
    /// The last change tick handed out (`DECISIONS.md`, "ECS change ticks, step 1").
    change_tick: u64,
    /// Stable entity ids to their entities. Looked up, never iterated (`DECISIONS.md`, "ECS stable ids,
    /// step 3").
    pub(crate) stable_ids: crate::fast_hash::FastMap<u128, Entity>,
    /// Draws stable entity ids, from the config's seed on a stream of its own.
    pub(crate) stable_rng: engine_core::rng::Pcg32,
    /// While a save loads: hooks, observers and reactive queries don't fire (`DECISIONS.md`, "ECS
    /// saves, step 6").
    pub(crate) silent: bool,
    /// Resources declared reflected, in registration order, which saves hold.
    pub(crate) reflected_resources: Vec<crate::save::ResourceReflection>,
    /// Signal payload types declared reflected, whose pending signals saves hold.
    pub(crate) reflected_signals: Vec<crate::save::SignalReflection>,
    /// The tick every change in a batch of commands is recorded at, while one applies.
    pub(crate) write_tick: Option<u64>,
    pub(crate) profiling: bool,
    pub(crate) profile_base: ProfileBase,
    pub(crate) storage_thresholds: StorageThresholds,
    threads: u32,
    /// Started the first time something runs in parallel, so a world that never does costs no threads.
    pool: OnceLock<Pool>,
    transitions_computed: u64,
    row_moves: u64,
    /// Tables `apply_all` reuses from one sync point to the next.
    pub(crate) fold: Fold,
    /// Lists `apply_changes` and `spawn_changes` reuse, so a command costs no allocation here.
    pub(crate) scratch: Scratch,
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
    /// What an entity gains in the change being applied, for its hooks.
    gained: Vec<ComponentId>,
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
        if config.threads == Threads::Exactly(0) {
            return Err(EcsError::NoThreads);
        }
        if config.step_hz == 0 {
            return Err(EcsError::NoStepRate);
        }
        Ok(World {
            id: NEXT_WORLD.fetch_add(1, Ordering::Relaxed),
            config,
            entities: Entities::new(),
            components: Components::new(bytes),
            archetypes: Vec::new(),
            by_signature: FastMap::default(),
            bundles: FastMap::default(),
            template_plans: FastMap::default(),
            shared: SharedStores::default(),
            const_values: SharedStores::default(),
            sparse: SparseSets::default(),
            resources: Resources::default(),
            messages: Messages::default(),
            hook_commands: CommandBuffer::default(),
            observers: Observers::default(),
            timers: Timers::default(),
            templates: crate::template::Templates::default(),
            firing: None,
            observer_commands: Vec::new(),
            hook_depth: 0,
            hook_chain: Vec::new(),
            recorder: None,
            recorder_names: Vec::new(),
            hashed: Hashed::default(),
            step: 0,
            change_tick: 0,
            stable_ids: crate::fast_hash::FastMap::default(),
            stable_rng: engine_core::rng::Pcg32::new(config.seed, STABLE_ID_STREAM),
            silent: false,
            reflected_resources: Vec::new(),
            reflected_signals: Vec::new(),
            write_tick: None,
            profiling: config.profile,
            profile_base: ProfileBase::default(),
            storage_thresholds: StorageThresholds::default(),
            threads: config.threads.resolve(),
            pool: OnceLock::new(),
            transitions_computed: 0,
            row_moves: 0,
            fold: Fold::default(),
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
        let tick = self.tick_for_write();
        let hooks = self.watches_changes();
        if T::STORAGE == Storage::Sparse {
            let had = self.sparse.get::<T>(entity).is_some();
            let entering = if had {
                Vec::new()
            } else {
                self.reactive_leave(
                    entity,
                    &Delta {
                        added: &[id],
                        ..Delta::default()
                    },
                )
            };
            if hooks && had {
                self.fire(HookKind::Replace, &[id], entity);
            }
            if self.sparse.insert(entity, value, tick).is_none() {
                self.components.count_add(id);
            }
            if hooks {
                if !had {
                    self.fire(HookKind::Add, &[id], entity);
                }
                self.fire(HookKind::Insert, &[id], entity);
            }
            self.reactive_enter(entity, entering);
            self.settle_hooks();
            return true;
        }
        let from = at.archetype();
        if self.archetypes[from as usize].has(id) {
            if hooks {
                self.fire(HookKind::Replace, &[id], entity);
            }
            let archetype = &mut self.archetypes[from as usize];
            let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
            // A tag has no column and its one value has nothing to replace, but it's set again.
            if let Some(column) = layout.column_of(id) {
                chunk.column_mut::<T>(layout, column)[at.row() as usize] = value;
            }
            chunk.mark_row(layout, id, at.row(), tick);
            if hooks {
                self.fire(HookKind::Insert, &[id], entity);
                self.settle_hooks();
            }
            return true;
        }
        let entering = self.reactive_leave(
            entity,
            &Delta {
                added: &[id],
                ..Delta::default()
            },
        );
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
        if hooks {
            self.fire_gained(&[id], entity);
        }
        self.reactive_enter(entity, entering);
        self.settle_hooks();
        true
    }

    /// Takes a component off an entity, moving its row, and returns it. Returns `None`, doing
    /// nothing, if the handle is stale or the entity has none.
    pub fn remove<T: Component>(&mut self, entity: Entity) -> Option<T> {
        let id = self.components.id_of(TypeId::of::<T>())?;
        let at = self.entities.location(entity)?;
        let owns = if T::STORAGE == Storage::Sparse {
            self.sparse.get::<T>(entity).is_some()
        } else {
            self.archetypes[at.archetype() as usize].has(id)
        };
        if !owns {
            return None;
        }
        // With no hooks or reactive queries there's nothing to fire, so it's just the move (`DECISIONS.md`,
        // "ECS Gate 2, layout-sensitive loops").
        if self.observers.reactive.is_empty() && !self.watches_changes() {
            return self.remove_now::<T>(entity, at, id);
        }
        let entering = self.reactive_leave(
            entity,
            &Delta {
                removed: &[id],
                ..Delta::default()
            },
        );
        if self.watches_changes() {
            self.fire_losing(&[id], entity);
        }
        // Hooks ran in between, so the entity's place is looked up again.
        let removed = self
            .entities
            .location(entity)
            .and_then(|at| self.remove_now::<T>(entity, at, id));
        self.reactive_enter(entity, entering);
        self.settle_hooks();
        removed
    }

    /// Takes a component off an entity, its hooks already fired.
    fn remove_now<T: Component>(
        &mut self,
        entity: Entity,
        at: Location,
        id: ComponentId,
    ) -> Option<T> {
        if T::STORAGE == Storage::Sparse {
            let value = self.sparse.remove::<T>(entity)?;
            self.components.count_remove(id);
            self.messages.record_removal(id, entity);
            return Some(value);
        }
        let from = at.archetype();
        if !self.archetypes[from as usize].has(id) {
            return None;
        }
        self.components.count_remove(id);
        self.messages.record_removal(id, entity);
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
        let tick = self.tick_for_write();
        let from = at.archetype();
        if from == to {
            let archetype = &mut self.archetypes[from as usize];
            let target_chunk = archetype.open_chunk(group);
            archetype.row_removing(at.chunk());
            let (src, dst, layout) = archetype.two_chunks(at.chunk(), target_chunk);
            let (row, moved, doomed) = src.move_row(layout, at.row(), dst, layout, tick, write);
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
        let (row, moved, doomed) = src.move_row(src_layout, at.row(), dst, dst_layout, tick, write);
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
        let tick = self.tick_for_write();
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
        chunk.mark_row(layout, id, at.row(), tick);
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

    /// Gives an entity a zero-size mark, such as a fragmenting pair's, moving its row once. Returns false
    /// if the handle is stale.
    pub(crate) fn add_mark(&mut self, entity: Entity, id: ComponentId) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        let from = at.archetype();
        if self.archetypes[from as usize].has(id) {
            return true;
        }
        let to = self.added(from, id);
        let group = self.target_group(at, to, &[]);
        self.relocate(entity, at, to, group, |_| {}, discard);
        true
    }

    /// Takes a storage-free or reference component off an entity.
    pub(crate) fn remove_mark(&mut self, entity: Entity, id: ComponentId) -> bool {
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

        let entering = if self.observers.reactive.is_empty() {
            Vec::new()
        } else {
            let added: Vec<ComponentId> = scratch
                .set_ids
                .iter()
                .zip(&scratch.last_placements)
                .filter(|(_, placement)| matches!(placement, Placement::New(_)))
                .map(|(id, _)| *id)
                .collect();
            let gone = scratch.gone.clone();
            self.reactive_leave(
                entity,
                &Delta {
                    added: &added,
                    removed: &gone,
                    ..Delta::default()
                },
            )
        };
        if self.watches_changes() && !scratch.gone.is_empty() {
            let gone = scratch.gone.clone();
            self.fire_losing(&gone, entity);
        }
        for id in &scratch.gone {
            self.components.count_remove(*id);
            self.messages.record_removal(*id, entity);
        }
        scratch.gone.clear();
        let Scratch {
            set,
            direct,
            new_items,
            gained,
            last_placements,
            ..
        } = &mut *scratch;
        gained.clear();
        for ((id, _, buffer, item), placement) in set.drain(..).zip(last_placements.iter()) {
            match *placement {
                Placement::Direct => direct.push((buffer, item)),
                Placement::New(column) => {
                    self.components.count_add(id);
                    new_items.push((column, buffer, item));
                    gained.push(id);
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
        if self.watches_changes() && !scratch.gained.is_empty() {
            let mut gained = std::mem::take(&mut scratch.gained);
            gained.sort_unstable();
            self.fire_gained(&gained, entity);
            scratch.gained = gained;
        }
        self.reactive_enter(entity, entering);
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
        let tick = self.tick_for_write();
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
        let row = row.finish(entity, tick);
        archetype.row_added(chunk_index);
        self.entities
            .set_location(entity, Location::new(to, chunk_index, row));
        self.reactive_spawned(entity);
        for at in 0..scratch.direct.len() {
            let (buffer, item) = scratch.direct[at];
            waiting.apply_direct(buffer, item, self, entity);
        }
        scratch.direct.clear();
        if self.watches_changes() {
            self.fire_spawned(entity, false);
        }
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
            if self.watches_changes() {
                for entity in made.clone() {
                    self.fire_spawned(entity, true);
                }
            }
            if !self.observers.reactive.is_empty() {
                for entity in made.clone() {
                    self.reactive_spawned(entity);
                }
            }
        }
        self.bundles.insert(TypeId::of::<B>(), plan);
        self.settle_hooks();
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

    /// Whether an entity owns a component, type-erased: `None` if not, else whether it's on.
    pub(crate) fn owns_erased(&self, id: ComponentId, entity: Entity) -> Option<bool> {
        let info = self.components.info(id);
        if info.sparse {
            return self
                .sparse
                .contains_erased(info.type_id, entity)
                .then_some(true);
        }
        let at = self.entities.location(entity)?;
        let archetype = &self.archetypes[at.archetype() as usize];
        if !archetype.has(id) {
            return None;
        }
        let layout = archetype.layout();
        Some(match layout.enable_of(id) {
            Some(mask) => archetype
                .chunk(at.chunk())
                .is_enabled(layout, mask, at.row()),
            None => true,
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

    /// How many fixed steps have run.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// The last change tick handed out. Anything changed after this reads as changed since it, so a
    /// caller can keep it to ask later, as [`crate::dsl::DslQuery::entities_since`] does.
    pub fn change_tick(&self) -> u64 {
        self.change_tick
    }

    /// Moves the change tick up to `tick` if it's behind, as a loaded save's is.
    pub(crate) fn raise_change_tick(&mut self, tick: u64) {
        self.change_tick = self.change_tick.max(tick);
    }

    /// A fresh tick, for a system's run, a query's visit or a change.
    #[inline]
    pub(crate) fn next_tick(&mut self) -> u64 {
        self.change_tick += 1;
        self.change_tick
    }

    /// The tick a change made through the world is recorded at: the batch's while commands apply,
    /// and otherwise a fresh one.
    #[inline]
    pub(crate) fn tick_for_write(&mut self) -> u64 {
        match self.write_tick {
            Some(tick) => tick,
            None => self.next_tick(),
        }
    }

    /// How many fixed steps the host runs each second.
    pub fn step_hz(&self) -> u32 {
        self.config.step_hz
    }

    /// Whether commands apply by system, then entity.
    pub fn is_deterministic(&self) -> bool {
        self.config.deterministic
    }

    /// How many threads this world runs on, counting the one that calls it.
    pub fn threads(&self) -> u32 {
        self.threads
    }

    /// Starts this world's threads now, rather than at the first parallel visit, and returns how many
    /// there are. A game can call this early: in a browser they need the event loop to run first.
    pub fn start_threads(&self) -> u32 {
        let _ = self.pool();
        self.threads
    }

    /// How many of this world's threads have begun, counting the one that calls it.
    pub fn threads_started(&self) -> u32 {
        self.pool.get().map_or(1, |pool| pool.started() as u32)
    }

    /// The thread pool, started if this is its first use, or `None` on one thread.
    pub(crate) fn pool(&self) -> Option<&Pool> {
        (self.threads > 1).then(|| self.pool.get_or_init(|| Pool::new(self.threads as usize)))
    }

    /// Sets a resource, one value per type, returning the old value.
    pub fn insert_resource<T: Send + Sync + 'static>(&mut self, value: T) -> Option<T> {
        let tick = self.tick_for_write();
        self.resources.insert(value, tick)
    }

    /// A resource's value, if it's set.
    pub fn resource<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.resources.cell::<T>().map(|cell| cell.shared())
    }

    /// A resource's value to change, if it's set. Asking for it is a change.
    pub fn resource_mut<T: Send + Sync + 'static>(&mut self) -> Option<&mut T> {
        let tick = self.tick_for_write();
        self.resources.get_mut::<T>(tick)
    }

    /// Takes a resource out. A schedule needing it will panic when it next runs, naming it.
    pub fn remove_resource<T: Send + Sync + 'static>(&mut self) -> Option<T> {
        self.resources.remove()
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
        lints.extend(self.hash_lints());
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
        let entity = self.spawn_planned(bundle);
        self.settle_hooks();
        entity
    }

    /// A world with no entities that registers what this one does: its components, relations,
    /// reflected resources and signals, and its traits and templates, with no observers. A snapshot of
    /// this world restores into it, for a dry run (`DECISIONS.md`, "ECS agent snapshots and
    /// transactions, Phase 4 steps 5 and 6").
    pub(crate) fn empty_copy(&self) -> World {
        let mut world = World::with_config(self.config).expect("this world's config is valid");
        world.components = self.components.empty_copy();
        world.reflected_resources = self.reflected_resources.clone();
        world.reflected_signals = self.reflected_signals.clone();
        world.templates = self.templates.clone();
        world
    }

    /// Drops every template's plan, since a load may change what a template gives.
    pub(crate) fn clear_template_plans(&mut self) {
        self.template_plans.clear();
    }

    /// Makes `count` entities with the components `ids`, a template's, one chunk at a time: the
    /// archetype is found once, when the template is first spawned after a load. For each row, `source`
    /// prepares before the row is begun, then writes each component in `ids`' order, sparse ones
    /// included (`DECISIONS.md`, "ECS templates, step 10").
    pub(crate) fn spawn_rows(
        &mut self,
        template: &str,
        ids: &[ComponentId],
        count: usize,
        source: &mut dyn crate::template::RowSource,
    ) -> Vec<Entity> {
        if !self.template_plans.contains_key(template) {
            let rows: Vec<ComponentId> = ids
                .iter()
                .copied()
                .filter(|id| !self.components.info(*id).sparse)
                .collect();
            let archetype = self.archetype_for(rows.clone());
            let layout = self.archetypes[archetype as usize].layout();
            let columns = rows
                .iter()
                .map(|id| layout.column_of(*id).unwrap_or(NO_COLUMN))
                .collect();
            let grouped = self.archetypes[archetype as usize].is_grouped();
            assert!(!grouped, "a template gives no const-shared component");
            self.template_plans.insert(
                template.to_owned(),
                BundlePlan {
                    archetype,
                    columns,
                    grouped,
                },
            );
        }
        let plan = self
            .template_plans
            .remove(template)
            .expect("the template was just planned");
        let mut made = Vec::with_capacity(count);
        self.entities.reserve(count);
        let tick = self.tick_for_write();
        let archetype = &mut self.archetypes[plan.archetype as usize];
        let mut i = 0;
        while i < count {
            let chunk_index = archetype.open_chunk(0);
            let (chunk, layout) = archetype.chunk_and_layout(chunk_index);
            let room = (layout.capacity() - chunk.len()) as usize;
            for _ in 0..room.min(count - i) {
                source.prepare(i);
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
                    tick,
                };
                source.write(&mut writer);
                writer.row.finish_in_batch(entity, tick);
                made.push(entity);
                i += 1;
            }
            // The chunk's ticks, once for every row the spawn put in it.
            chunk.mark_all_added(layout, tick);
            archetype.chunk_filled(chunk_index);
        }
        self.template_plans.insert(template.to_owned(), plan);
        if self.watches_changes() {
            for entity in made.clone() {
                self.fire_spawned(entity, true);
            }
        }
        if !self.observers.reactive.is_empty() {
            for entity in made.clone() {
                self.reactive_spawned(entity);
            }
        }
        self.settle_hooks();
        made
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
        let tick = self.tick_for_write();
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
                    tick,
                };
                bundle.write(&mut writer);
                writer.row.finish_in_batch(entity, tick);
                made.push(entity);
            }
            // The chunk's ticks, once for every row the batch put in it.
            chunk.mark_all_added(layout, tick);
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
        let tick = self.tick_for_write();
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
            tick,
        };
        bundle.write(&mut writer);
        writer.row.finish(entity, tick);
        archetype.row_added(chunk_index);
        if self.watches_changes() {
            self.fire_spawned(entity, true);
        }
        self.reactive_spawned(entity);
        entity
    }

    /// Removes one entity, dropping its components and its pairs, with no relation's cleanup beyond
    /// removing its pairs.
    pub(crate) fn despawn_one(&mut self, entity: Entity) -> bool {
        if !self.entities.contains(entity) {
            return false;
        }
        self.reactive_despawning(entity);
        if self.watches_changes() {
            let ids = self.hooked_components(entity, true);
            self.fire_losing(&ids, entity);
        }
        self.despawn_now(entity);
        self.settle_hooks();
        true
    }

    /// What a visit reads beside chunks.
    #[inline]
    pub(crate) fn stores(&self) -> crate::storage::Stores<'_> {
        crate::storage::Stores {
            sparse: &self.sparse,
            relations: &self.components.relations,
            world: self,
        }
    }

    /// Removes an entity, its hooks already fired.
    fn despawn_now(&mut self, entity: Entity) -> bool {
        let Some(at) = self.entities.location(entity) else {
            return false;
        };
        if !self.components.relations.is_empty() {
            self.components.relations.forget(entity);
        }
        if self.messages.tracks_removals() {
            self.record_despawn(entity, at);
        }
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

    /// Every component an entity has, in component-id order, for its hooks: its archetype's, and with
    /// `sparse` the sparse ones with hooks it has.
    fn hooked_components(&self, entity: Entity, sparse: bool) -> Vec<ComponentId> {
        let Some(at) = self.entities.location(entity) else {
            return Vec::new();
        };
        let mut ids = self.archetypes[at.archetype() as usize]
            .signature()
            .to_vec();
        if sparse {
            let watched = self.components.hooked_sparse().iter();
            let observed = self.observers.watched_sparse.iter();
            for id in watched.chain(observed) {
                let has = self
                    .sparse
                    .contains_erased(self.components.info(*id).type_id, entity);
                if has && !ids.contains(id) {
                    ids.push(*id);
                }
            }
            ids.sort_unstable();
        }
        ids
    }

    /// Whether a component change has anything to fire: a hook or an observer.
    #[inline]
    fn watches_changes(&self) -> bool {
        !self.silent && (self.components.any_hooks() || self.observers.watch_changes())
    }

    /// Fires one kind of hook for each of these components that has it, in order, each followed by
    /// that change's observers.
    pub(crate) fn fire(&mut self, kind: HookKind, ids: &[ComponentId], entity: Entity) {
        for id in ids {
            if let Some(hook) = self.components.info(*id).hooks.get(kind) {
                let mut commands = std::mem::take(&mut self.hook_commands);
                let before = commands.len();
                hook(
                    &mut HookWorld {
                        world: self,
                        commands: &mut commands,
                    },
                    entity,
                );
                if commands.len() > before {
                    let name = self.components.info(*id).short_name();
                    self.hook_chain.push(format!("{name}::{}", kind.name()));
                }
                self.hook_commands = commands;
            }
            if self.observers.watch_changes() {
                self.deliver(EventKey::change(kind, *id), Some(entity), None);
            }
        }
    }

    /// Fires what gaining these components fires: every `on_add`, then every `on_insert`.
    fn fire_gained(&mut self, ids: &[ComponentId], entity: Entity) {
        self.fire(HookKind::Add, ids, entity);
        self.fire(HookKind::Insert, ids, entity);
    }

    /// Fires what losing these components fires: every `on_replace`, then every `on_remove`.
    fn fire_losing(&mut self, ids: &[ComponentId], entity: Entity) {
        self.fire(HookKind::Replace, ids, entity);
        self.fire(HookKind::Remove, ids, entity);
    }

    /// Fires a new entity's gaining hooks, with or without its sparse components.
    fn fire_spawned(&mut self, entity: Entity, sparse: bool) {
        let ids = self.hooked_components(entity, sparse);
        self.fire_gained(&ids, entity);
    }

    /// Applies what hooks recorded, unless a batch of commands is applying, which does it at its end.
    #[inline]
    pub(crate) fn settle_hooks(&mut self) {
        // Nothing to apply and no chain to clear: the usual case, decided without a call.
        if self.hook_commands.is_empty()
            && self.observer_commands.is_empty()
            && self.hook_chain.is_empty()
        {
            return;
        }
        if self.write_tick.is_none() {
            self.run_hook_commands();
        }
    }

    /// Applies what hooks recorded as one batch, whose end applies what its hooks record in turn. Past
    /// [`HOOK_DEPTH`] rounds, it panics naming the chain.
    pub(crate) fn run_hook_commands(&mut self) {
        if self.hook_commands.is_empty() && self.observer_commands.is_empty() {
            if self.hook_depth == 0 {
                self.hook_chain.clear();
            }
            return;
        }
        if self.hook_depth >= HOOK_DEPTH {
            let mut chain = std::mem::take(&mut self.hook_chain);
            chain.dedup();
            self.hook_depth = 0;
            self.hook_commands = CommandBuffer::default();
            self.observer_commands.clear();
            panic!(
                "hooks and observers kept recording commands for {HOOK_DEPTH} rounds, so they would \
                 never stop: {}",
                chain.join(", ")
            );
        }
        self.hook_depth += 1;
        // Hooks' commands, then each observer's, in the order they ran.
        let mut buffers = vec![std::mem::take(&mut self.hook_commands)];
        buffers.append(&mut self.observer_commands);
        let mut refs: Vec<&mut CommandBuffer> = buffers.iter_mut().collect();
        self.apply_all(&mut refs);
        self.hook_depth -= 1;
        if self.hook_depth == 0 {
            self.hook_chain.clear();
        }
    }

    /// Records what a despawn loses, for whatever reads removals and despawns.
    fn record_despawn(&mut self, entity: Entity, at: Location) {
        let signature = self.archetypes[at.archetype() as usize]
            .signature()
            .to_vec();
        for id in signature {
            self.messages.record_removal(id, entity);
        }
        let sparse: Vec<ComponentId> = self
            .messages
            .removal_components()
            .filter(|id| {
                let info = self.components.info(*id);
                info.sparse && self.sparse.contains_erased(info.type_id, entity)
            })
            .collect();
        for id in sparse {
            self.messages.record_removal(id, entity);
        }
        self.messages.record_despawn(entity);
    }

    /// Sends a message now, readable by any reader that hasn't read past it. With no readers it's
    /// dropped.
    pub fn send_message<T: Send + Sync + 'static>(&mut self, message: T) {
        self.messages.send(message);
    }

    /// Registers a reader of a message type, starting at the end. It holds messages back until it
    /// reads them, so a caller removes it when done.
    pub fn add_message_reader<T: Send + Sync + 'static>(&mut self) -> ReaderId {
        self.messages.add_reader::<T>()
    }

    /// Reads what a reader hasn't, oldest first, once.
    pub fn read_messages<T: Send + Sync + 'static>(
        &mut self,
        reader: ReaderId,
        visit: impl FnMut(&T),
    ) {
        if let Some(queue) = self.messages.queue::<T>() {
            queue.read(reader.slot()).for_each(visit);
        }
        self.messages.trim();
    }

    /// Unregisters a reader, of messages, removals or despawns.
    pub fn remove_message_reader(&mut self, reader: ReaderId) {
        self.messages.remove_reader(reader);
    }

    /// How many messages of a type are kept for readers.
    pub fn pending_messages<T: Send + Sync + 'static>(&self) -> usize {
        self.messages.pending::<T>()
    }

    /// How many removals of a component are kept for readers.
    pub fn pending_removals<T: Component>(&self) -> usize {
        self.components
            .id_of(TypeId::of::<T>())
            .map_or(0, |id| self.messages.pending_removals(id))
    }

    /// An entity's component, if the handle is live and the entity has one.
    ///
    /// A tag has no column, so it reads back as its one possible value.
    pub fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        let owned = self.get_owned::<T>(entity);
        if owned.is_some() || T::INSTANCE != crate::component::Instance::Inherit {
            return owned;
        }
        self.inherited_value::<T>(entity)
    }

    /// An entity's own component, not one inherited from a prefab.
    pub(crate) fn get_owned<T: Component>(&self, entity: Entity) -> Option<&T> {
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
    /// Asking for it is a change, as taking write access is for a query.
    pub fn get_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        let at = self.entities.location(entity)?;
        if T::STORAGE == Storage::Sparse {
            let tick = self.tick_for_write();
            return self.sparse.get_mut::<T>(entity, tick);
        }
        let id = self.components.id_of(TypeId::of::<T>())?;
        let column = self.archetypes[at.archetype() as usize]
            .layout()
            .column_of(id)?;
        let tick = self.tick_for_write();
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk.mark_row(layout, id, at.row(), tick);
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
        let archetype = &self.archetypes[at.archetype() as usize];
        let Some(mask) = archetype.layout().enable_of(id) else {
            return false;
        };
        // Turning a component on or off fires no hooks; only reactive queries care, so without them
        // it's just the bit (`DECISIONS.md`, "ECS Gate 2, layout-sensitive loops").
        if self.observers.reactive.is_empty() {
            let archetype = &mut self.archetypes[at.archetype() as usize];
            let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
            chunk.set_enabled(layout, mask, at.row(), on);
            return true;
        }
        self.set_enabled_reacting(entity, at, id, mask, on);
        true
    }

    /// `set_enabled` once there are reactive queries, which may need telling. Kept out of line so the
    /// usual flip stays small where it's inlined.
    #[inline(never)]
    fn set_enabled_reacting(
        &mut self,
        entity: Entity,
        at: Location,
        id: ComponentId,
        mask: u32,
        on: bool,
    ) {
        let archetype = &self.archetypes[at.archetype() as usize];
        let was = archetype
            .chunk(at.chunk())
            .is_enabled(archetype.layout(), mask, at.row());
        let entering = if was == on {
            Vec::new()
        } else {
            let flip = [id];
            let delta = if on {
                Delta {
                    on: &flip,
                    ..Delta::default()
                }
            } else {
                Delta {
                    off: &flip,
                    ..Delta::default()
                }
            };
            self.reactive_leave(entity, &delta)
        };
        let archetype = &mut self.archetypes[at.archetype() as usize];
        let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
        chunk.set_enabled(layout, mask, at.row(), on);
        self.reactive_enter(entity, entering);
        self.settle_hooks();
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

    /// How many columns a live entity's archetype has, tags not counted.
    pub fn column_count(&self, entity: Entity) -> Option<u32> {
        let at = self.entities.location(entity)?;
        Some(
            self.archetypes[at.archetype() as usize]
                .layout()
                .column_count(),
        )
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

    /// Visits every value of a sparse component with its entity, in the dense array's order, which
    /// is deterministic but not insertion order, since removal is by swap-remove. It's quicker than a
    /// query when few entities have the component.
    pub fn for_each_sparse<T: Component>(&mut self, visit: impl FnMut(Entity, &mut T)) {
        let tick = self.tick_for_write();
        self.sparse.for_each::<T>(tick, visit);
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
