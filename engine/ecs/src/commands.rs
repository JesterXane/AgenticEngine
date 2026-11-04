//! Structural changes recorded now and applied together at a sync point (`docs/design/ecs.md`,
//! "Structural changes and commands"; `DECISIONS.md`, "ECS buffered spawn").
//!
//! Applying folds every command for one target into its final state, so an entity moves at most
//! once however many changes it had, and changes that cancel out move nothing. Targets apply in the
//! order they were first named, and entities are numbered in the order they were recorded.

use crate::bundle::{Bundle, BundleItem};
use crate::component::{
    ChunkComponent, Component, ComponentId, Components, SharedComponent, Storage,
};
use crate::entity::Entity;
use crate::shared::{SharedRef, SharedStores};
use crate::storage::RowWriter;
use crate::world::World;
use std::any::TypeId;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};

/// One value waiting to be stored, with its type erased.
pub trait CommandItem: Send {
    /// Which component this is, as a key independent of any one world.
    fn key(&self) -> TypeId;

    /// Whether it lives in a sparse set rather than the entity's chunk.
    fn is_sparse(&self) -> bool {
        false
    }

    /// This component's id in a world. Panics if it can never be stored.
    fn register(&self, components: &mut Components) -> ComponentId;

    /// Files a shared or const-shared value. Returns a const value's reference, which picks the
    /// chunks the row can go in.
    fn prepare(
        &mut self,
        _shared: &mut SharedStores,
        _const_values: &mut SharedStores,
    ) -> Option<u32> {
        None
    }

    /// Writes this value into a new row.
    fn write_new(self: Box<Self>, writer: &mut RowWriter<'_>, column: Option<u32>);

    /// Stores this value on an entity that already has the component, or in its sparse set.
    fn apply_direct(self: Box<Self>, world: &mut World, entity: Entity);
}

pub(crate) struct RowItem<T>(pub(crate) T);

impl<T: Component> CommandItem for RowItem<T> {
    fn key(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn is_sparse(&self) -> bool {
        T::STORAGE == Storage::Sparse
    }

    fn register(&self, components: &mut Components) -> ComponentId {
        match components.register::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        }
    }

    fn write_new(self: Box<Self>, writer: &mut RowWriter<'_>, column: Option<u32>) {
        if let Some(column) = column {
            writer.write(column, self.0);
        }
    }

    fn apply_direct(self: Box<Self>, world: &mut World, entity: Entity) {
        world.insert(entity, self.0);
    }
}

pub(crate) struct PerChunkItem<T>(pub(crate) PhantomData<fn() -> T>);

impl<T: ChunkComponent> CommandItem for PerChunkItem<T> {
    fn key(&self) -> TypeId {
        TypeId::of::<crate::bundle::PerChunk<T>>()
    }

    fn register(&self, components: &mut Components) -> ComponentId {
        match components.register_per_chunk::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        }
    }

    fn write_new(self: Box<Self>, _: &mut RowWriter<'_>, _: Option<u32>) {}

    fn apply_direct(self: Box<Self>, _: &mut World, _: Entity) {}
}

pub(crate) enum Pended<T> {
    Value(T),
    Filed(SharedRef),
}

pub(crate) struct SharedItem<T>(pub(crate) Pended<T>);

impl<T: SharedComponent> CommandItem for SharedItem<T> {
    fn key(&self) -> TypeId {
        TypeId::of::<crate::bundle::Shared<T>>()
    }

    fn register(&self, components: &mut Components) -> ComponentId {
        components.register_shared::<T>()
    }

    fn prepare(&mut self, shared: &mut SharedStores, _: &mut SharedStores) -> Option<u32> {
        // A placeholder stands in while the value moves to the store.
        let reference = SharedRef(u32::MAX);
        if let Pended::Value(value) = std::mem::replace(&mut self.0, Pended::Filed(reference)) {
            self.0 = Pended::Filed(shared.intern(value));
        }
        None
    }

    fn write_new(self: Box<Self>, writer: &mut RowWriter<'_>, column: Option<u32>) {
        let (Pended::Filed(reference), Some(column)) = (self.0, column) else {
            panic!("a shared value is filed before it is written, and has a column");
        };
        writer.write(column, reference);
    }

    fn apply_direct(self: Box<Self>, world: &mut World, entity: Entity) {
        let Pended::Filed(reference) = self.0 else {
            panic!("a shared value is filed before it is applied");
        };
        world.repoint_shared::<T>(entity, reference);
    }
}

pub(crate) struct ConstItem<T>(pub(crate) Option<T>);

impl<T: SharedComponent> CommandItem for ConstItem<T> {
    fn key(&self) -> TypeId {
        TypeId::of::<crate::bundle::ConstShared<T>>()
    }

    fn register(&self, components: &mut Components) -> ComponentId {
        components.register_const_shared::<T>()
    }

    fn prepare(&mut self, _: &mut SharedStores, const_values: &mut SharedStores) -> Option<u32> {
        let value = self.0.take().expect("a command is prepared once");
        Some(const_values.intern(value).0)
    }

    fn write_new(self: Box<Self>, _: &mut RowWriter<'_>, _: Option<u32>) {}

    fn apply_direct(self: Box<Self>, _: &mut World, _: Entity) {}
}

/// A component to take off, with its type erased.
#[derive(Clone, Copy, Debug)]
pub struct Removal {
    pub(crate) key: TypeId,
    /// How to take it out of a sparse set, if that's where it lives.
    pub(crate) sparse: Option<fn(&mut World, Entity)>,
}

/// An entity to come from a [`CommandBuffer::spawn`], usable as a target in that buffer. The real
/// [`Entity`] comes from [`Applied::entity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pending {
    buffer: u64,
    index: u32,
}

/// What a command acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Existing(Entity),
    Pending(Pending),
}

impl From<Entity> for Target {
    fn from(entity: Entity) -> Target {
        Target::Existing(entity)
    }
}

impl From<Pending> for Target {
    fn from(pending: Pending) -> Target {
        Target::Pending(pending)
    }
}

enum Command {
    Spawn(Pending, Vec<Box<dyn CommandItem>>),
    Insert(Target, Box<dyn CommandItem>),
    Remove(Target, Removal),
    Despawn(Target),
}

static NEXT_BUFFER: AtomicU64 = AtomicU64::new(0);

/// Records structural changes for later. Each worker can hold its own, with no locks.
pub struct CommandBuffer {
    id: u64,
    next_pending: u32,
    commands: Vec<Command>,
}

impl std::fmt::Debug for CommandBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandBuffer")
            .field("commands", &self.commands.len())
            .finish()
    }
}

impl Default for CommandBuffer {
    fn default() -> CommandBuffer {
        CommandBuffer::new()
    }
}

impl CommandBuffer {
    pub fn new() -> CommandBuffer {
        CommandBuffer {
            id: NEXT_BUFFER.fetch_add(1, Ordering::Relaxed),
            next_pending: 0,
            commands: Vec::new(),
        }
    }

    /// How many commands are waiting.
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    fn check<T: Into<Target>>(&self, target: T) -> Target {
        let target = target.into();
        if let Target::Pending(pending) = target {
            assert!(
                pending.buffer == self.id,
                "a Pending is valid only in its own buffer, and this one is from another buffer"
            );
        }
        target
    }

    /// Records a new entity with these components.
    pub fn spawn<B: Bundle>(&mut self, bundle: B) -> Pending {
        let pending = Pending {
            buffer: self.id,
            index: self.next_pending,
        };
        self.next_pending += 1;
        let mut items = Vec::new();
        bundle.into_items(&mut items);
        self.commands.push(Command::Spawn(pending, items));
        pending
    }

    /// Records giving a target a component: a value, a `Shared`, a `ConstShared` or a `PerChunk`.
    pub fn insert<I: BundleItem>(&mut self, target: impl Into<Target>, item: I) {
        let target = self.check(target);
        self.commands
            .push(Command::Insert(target, item.into_item()));
    }

    /// Records taking a component off a target.
    pub fn remove<T: Component>(&mut self, target: impl Into<Target>) {
        let target = self.check(target);
        let sparse: Option<fn(&mut World, Entity)> = (T::STORAGE == Storage::Sparse).then_some(
            (|world: &mut World, entity: Entity| {
                world.remove::<T>(entity);
            }) as fn(&mut World, Entity),
        );
        self.commands.push(Command::Remove(
            target,
            Removal {
                key: TypeId::of::<T>(),
                sparse,
            },
        ));
    }

    fn remove_key(&mut self, target: impl Into<Target>, key: TypeId) {
        let target = self.check(target);
        self.commands
            .push(Command::Remove(target, Removal { key, sparse: None }));
    }

    /// Records taking a shared value's reference off a target.
    pub fn remove_shared<T: SharedComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<crate::bundle::Shared<T>>());
    }

    /// Records taking a const-shared value off a target.
    pub fn remove_const_shared<T: SharedComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<crate::bundle::ConstShared<T>>());
    }

    /// Records taking a chunk component off a target.
    pub fn remove_per_chunk<T: ChunkComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<crate::bundle::PerChunk<T>>());
    }

    /// Records removing a target. It wins over every other command for that target, before or after.
    pub fn despawn(&mut self, target: impl Into<Target>) {
        let target = self.check(target);
        self.commands.push(Command::Despawn(target));
    }
}

/// One change left after folding a target's commands.
pub(crate) enum Change {
    Set(Box<dyn CommandItem>),
    Remove(Removal),
}

impl Change {
    fn key(&self) -> TypeId {
        match self {
            Change::Set(item) => item.key(),
            Change::Remove(removal) => removal.key,
        }
    }
}

/// A target's commands folded into its final state.
#[derive(Default)]
struct Plan {
    /// Whether this target is a new entity.
    spawned: bool,
    despawned: bool,
    changes: Vec<Change>,
}

impl Plan {
    /// A later change to a component replaces an earlier one, dropping its value.
    fn change(&mut self, change: Change) {
        let key = change.key();
        self.changes.retain(|existing| existing.key() != key);
        self.changes.push(change);
    }
}

/// The entities a buffer's spawns became.
#[derive(Debug, Default)]
pub struct Applied {
    /// Looked up, never iterated, so its order can't reach the simulation.
    entities: HashMap<Pending, Entity>,
}

impl Applied {
    /// The entity a pending spawn became, or `None` if the same buffers also despawned it.
    pub fn entity(&self, pending: Pending) -> Option<Entity> {
        self.entities.get(&pending).copied()
    }
}

impl World {
    /// Applies a buffer's commands and empties it.
    pub fn apply(&mut self, buffer: &mut CommandBuffer) -> Applied {
        self.apply_all(&mut [buffer])
    }

    /// Applies several buffers as one, in the order given, and empties them. All of one target's
    /// commands fold together across them, so it moves at most once.
    pub fn apply_all(&mut self, buffers: &mut [&mut CommandBuffer]) -> Applied {
        let mut order = Vec::new();
        // Looked up, never iterated: `order` holds the order targets were first named in.
        let mut plans: HashMap<Target, Plan> = HashMap::new();
        for buffer in buffers.iter_mut() {
            for command in buffer.commands.drain(..) {
                let target = match &command {
                    Command::Spawn(pending, _) => Target::Pending(*pending),
                    Command::Insert(target, _)
                    | Command::Remove(target, _)
                    | Command::Despawn(target) => *target,
                };
                let plan = plans.entry(target).or_insert_with(|| {
                    order.push(target);
                    Plan::default()
                });
                match command {
                    Command::Spawn(_, items) => {
                        plan.spawned = true;
                        for item in items {
                            plan.change(Change::Set(item));
                        }
                    }
                    Command::Insert(_, item) => {
                        if !plan.despawned {
                            plan.change(Change::Set(item));
                        }
                    }
                    Command::Remove(_, removal) => {
                        if !plan.despawned {
                            plan.change(Change::Remove(removal));
                        }
                    }
                    Command::Despawn(_) => {
                        plan.despawned = true;
                        plan.changes.clear();
                    }
                }
            }
        }

        let mut applied = Applied::default();
        for target in order {
            let plan = plans.remove(&target).expect("each target has a plan");
            match target {
                Target::Existing(entity) => {
                    if plan.despawned {
                        self.despawn(entity);
                    } else {
                        self.apply_changes(entity, plan.changes);
                    }
                }
                Target::Pending(pending) => {
                    if !plan.despawned {
                        debug_assert!(plan.spawned, "a Pending exists only by a spawn");
                        let entity = self.spawn_changes(plan.changes);
                        applied.entities.insert(pending, entity);
                    }
                }
            }
        }
        applied
    }
}
