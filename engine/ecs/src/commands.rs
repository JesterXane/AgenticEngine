//! Structural changes recorded now and applied together at a sync point (`docs/design/ecs.md`,
//! "Structural changes and commands"; `DECISIONS.md`, "ECS buffered spawn").
//!
//! Applying folds every command for one target into its final state, so an entity moves at most
//! once however many changes it had, and changes that cancel out move nothing. Targets apply in the
//! order they were first named, and entities are numbered in the order they were recorded.
//!
//! Values wait in one `Vec` per value type inside the buffer, which keeps its capacity between
//! frames, so recording allocates nothing per command once warm. A single boxed value cost 68 ns
//! here (measured on the development machine, Nov 4), against about 100 ns per command in total for
//! `bevy_ecs`.

use crate::bundle::{Bundle, BundleItem, ConstShared, PerChunk, Shared};
use crate::component::{
    ChunkComponent, Component, ComponentId, Components, SharedComponent, Storage,
};
use crate::entity::Entity;
use crate::executor::TaskCell;
use crate::fast_hash::FastMap;
use crate::shared::{SharedRef, SharedStores};
use crate::storage::RowWriter;
use crate::world::World;
use std::any::{Any, TypeId};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};

/// One kind of value that can wait in a buffer.
pub trait CommandItem: Send + Sync + 'static {
    /// Which component this is, as a key independent of any one world.
    fn key() -> TypeId;

    /// Whether it lives in a sparse set rather than the entity's chunk.
    fn is_sparse() -> bool {
        false
    }

    /// This component's id in a world. Panics if it can never be stored.
    fn register(components: &mut Components) -> ComponentId;

    /// Whether [`CommandItem::prepare`] does anything for this kind.
    fn needs_prepare() -> bool {
        false
    }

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
    fn write_new(self, writer: &mut RowWriter<'_>, column: Option<u32>);

    /// Stores this value on an entity that already has the component, or in its sparse set.
    fn apply_direct(self, world: &mut World, entity: Entity);
}

pub(crate) struct RowItem<T>(pub(crate) T);

impl<T: Component> CommandItem for RowItem<T> {
    fn key() -> TypeId {
        TypeId::of::<T>()
    }

    fn is_sparse() -> bool {
        T::STORAGE == Storage::Sparse
    }

    fn register(components: &mut Components) -> ComponentId {
        match components.register::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        }
    }

    fn write_new(self, writer: &mut RowWriter<'_>, column: Option<u32>) {
        if let Some(column) = column {
            writer.write(column, self.0);
        }
    }

    fn apply_direct(self, world: &mut World, entity: Entity) {
        world.insert(entity, self.0);
    }
}

pub(crate) struct PerChunkItem<T>(pub(crate) PhantomData<fn() -> T>);

impl<T: ChunkComponent> CommandItem for PerChunkItem<T> {
    fn key() -> TypeId {
        TypeId::of::<PerChunk<T>>()
    }

    fn register(components: &mut Components) -> ComponentId {
        match components.register_per_chunk::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        }
    }

    fn write_new(self, _: &mut RowWriter<'_>, _: Option<u32>) {}

    fn apply_direct(self, _: &mut World, _: Entity) {}
}

pub(crate) enum Pended<T> {
    Value(T),
    Filed(SharedRef),
}

pub(crate) struct SharedItem<T>(pub(crate) Pended<T>);

impl<T: SharedComponent> CommandItem for SharedItem<T> {
    fn key() -> TypeId {
        TypeId::of::<Shared<T>>()
    }

    fn register(components: &mut Components) -> ComponentId {
        components.register_shared::<T>()
    }

    fn needs_prepare() -> bool {
        true
    }

    fn prepare(&mut self, shared: &mut SharedStores, _: &mut SharedStores) -> Option<u32> {
        // A placeholder stands in while the value moves to the store.
        let placeholder = Pended::Filed(SharedRef(u32::MAX));
        if let Pended::Value(value) = std::mem::replace(&mut self.0, placeholder) {
            self.0 = Pended::Filed(shared.intern(value));
        }
        None
    }

    fn write_new(self, writer: &mut RowWriter<'_>, column: Option<u32>) {
        let (Pended::Filed(reference), Some(column)) = (self.0, column) else {
            panic!("a shared value is filed before it is written, and has a column");
        };
        writer.write(column, reference);
    }

    fn apply_direct(self, world: &mut World, entity: Entity) {
        let Pended::Filed(reference) = self.0 else {
            panic!("a shared value is filed before it is applied");
        };
        world.repoint_shared::<T>(entity, reference);
    }
}

pub(crate) struct ConstItem<T>(pub(crate) Option<T>);

impl<T: SharedComponent> CommandItem for ConstItem<T> {
    fn key() -> TypeId {
        TypeId::of::<ConstShared<T>>()
    }

    fn register(components: &mut Components) -> ComponentId {
        components.register_const_shared::<T>()
    }

    fn needs_prepare() -> bool {
        true
    }

    fn prepare(&mut self, _: &mut SharedStores, const_values: &mut SharedStores) -> Option<u32> {
        let value = self.0.take().expect("a command is prepared once");
        Some(const_values.intern(value).0)
    }

    fn write_new(self, _: &mut RowWriter<'_>, _: Option<u32>) {}

    fn apply_direct(self, _: &mut World, _: Entity) {}
}

/// Where a waiting value is: its kind, and its place among that kind's values.
#[derive(Clone, Copy, Debug)]
pub struct ItemRef {
    key: TypeId,
    store: u32,
    slot: u32,
}

/// What applying needs to know about one kind of waiting value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kind {
    pub(crate) component: ComponentId,
    pub(crate) sparse: bool,
    pub(crate) needs_prepare: bool,
}

/// One kind's waiting values, with the kind erased. Each slot is used once.
trait ItemStore: Send + Sync {
    /// What's fixed for the kind: its component in a world, and how it's handled.
    fn kind(&self, components: &mut Components) -> Kind;
    fn prepare(
        &mut self,
        slot: u32,
        shared: &mut SharedStores,
        const_values: &mut SharedStores,
    ) -> Option<u32>;
    fn write_new(&mut self, slot: u32, writer: &mut RowWriter<'_>, column: Option<u32>);
    fn apply_direct(&mut self, slot: u32, world: &mut World, entity: Entity);
    /// Drops every value still waiting, keeping the capacity.
    fn clear(&mut self);
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

struct Store<I> {
    slots: Vec<Option<I>>,
}

impl<I> Store<I> {
    fn value(&mut self, slot: u32) -> &mut Option<I> {
        &mut self.slots[slot as usize]
    }
}

impl<I: CommandItem> ItemStore for Store<I> {
    fn kind(&self, components: &mut Components) -> Kind {
        Kind {
            component: I::register(components),
            sparse: I::is_sparse(),
            needs_prepare: I::needs_prepare(),
        }
    }

    fn prepare(
        &mut self,
        slot: u32,
        shared: &mut SharedStores,
        const_values: &mut SharedStores,
    ) -> Option<u32> {
        self.value(slot)
            .as_mut()
            .expect("a slot is used once")
            .prepare(shared, const_values)
    }

    fn write_new(&mut self, slot: u32, writer: &mut RowWriter<'_>, column: Option<u32>) {
        self.value(slot)
            .take()
            .expect("a slot is used once")
            .write_new(writer, column);
    }

    fn apply_direct(&mut self, slot: u32, world: &mut World, entity: Entity) {
        self.value(slot)
            .take()
            .expect("a slot is used once")
            .apply_direct(world, entity);
    }

    fn clear(&mut self) {
        self.slots.clear();
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// A buffer's waiting values.
#[derive(Default)]
pub struct ItemStores {
    /// Looked up, never iterated: the stores are in first-use order.
    by_kind: FastMap<TypeId, u32>,
    stores: Vec<Box<dyn ItemStore>>,
}

impl ItemStores {
    /// Files a value to wait for the sync point.
    pub(crate) fn push<I: CommandItem>(&mut self, item: I) -> ItemRef {
        let stores = &mut self.stores;
        let store = *self.by_kind.entry(TypeId::of::<I>()).or_insert_with(|| {
            stores.push(Box::new(Store::<I> { slots: Vec::new() }));
            stores.len() as u32 - 1
        });
        let typed: &mut Store<I> = stores[store as usize]
            .as_any_mut()
            .downcast_mut()
            .expect("stores are keyed by their kind");
        let slot = typed.slots.len() as u32;
        typed.slots.push(Some(item));
        ItemRef {
            key: I::key(),
            store,
            slot,
        }
    }

    fn at(&mut self, item: ItemRef) -> &mut dyn ItemStore {
        &mut *self.stores[item.store as usize]
    }

    fn clear(&mut self) {
        for store in &mut self.stores {
            store.clear();
        }
    }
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

#[derive(Clone, Copy)]
enum Command {
    /// Names a new entity; its values follow as `Insert`s.
    Spawn(Pending),
    Insert(Target, ItemRef),
    Remove(Target, Removal),
    Despawn(Target),
}

static NEXT_BUFFER: AtomicU64 = AtomicU64::new(0);

/// An event waiting to fire when its buffer applies.
type Trigger = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// Records structural changes for later. Each worker can hold its own, with no locks.
pub struct CommandBuffer {
    id: u64,
    next_pending: u32,
    /// How many calls are waiting, which a spawn's several values count as one of.
    calls: usize,
    commands: Vec<Command>,
    items: ItemStores,
    /// Events to fire, in the order recorded, after the batch's entity changes.
    triggers: Vec<Trigger>,
}

impl std::fmt::Debug for CommandBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandBuffer")
            .field("calls", &self.calls)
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
            calls: 0,
            commands: Vec::new(),
            items: ItemStores::default(),
            triggers: Vec::new(),
        }
    }

    /// How many calls are waiting. A spawn counts as one, however many values it has.
    pub fn len(&self) -> usize {
        self.calls
    }

    /// Fires an event when this buffer applies, after its entity changes, reaching observers that
    /// watch every entity (`DECISIONS.md`, "ECS observers, step 4").
    pub fn trigger<E: crate::observer::Event>(&mut self, event: E) {
        self.calls += 1;
        self.triggers
            .push(Box::new(move |world: &mut World| world.trigger(event)));
    }

    /// Makes the pair (R, target) on `source` when this buffer applies, after its entity changes.
    pub fn relate<R: crate::relation::Relation>(
        &mut self,
        source: Entity,
        target: Entity,
        data: R::Data,
    ) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.relate::<R>(source, target, data);
        }));
    }

    /// Removes the pair (R, target) from `source` when this buffer applies.
    pub fn unrelate<R: crate::relation::Relation>(&mut self, source: Entity, target: Entity) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.unrelate::<R>(source, target);
        }));
    }

    /// Puts an entity to sleep when this buffer applies, after its entity changes.
    pub fn sleep(&mut self, entity: Entity) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.sleep(entity);
        }));
    }

    /// Wakes an entity and fires `Signal<P>` at it when this buffer applies.
    pub fn signal<P: Send + Sync + 'static>(&mut self, entity: Entity, payload: P) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.signal(entity, payload)
        }));
    }

    /// Sends a signal when this buffer applies, to arrive after a delay in seconds, as
    /// [`World::signal_after`] does.
    pub fn signal_after<P: Send + Sync + 'static>(
        &mut self,
        entity: Entity,
        payload: P,
        seconds: f64,
    ) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.signal_after(entity, payload, seconds)
        }));
    }

    /// Fires an event at an entity when this buffer applies, reaching observers that watch it and
    /// those that watch every entity.
    pub fn trigger_at<E: crate::observer::Event>(&mut self, event: E, entity: Entity) {
        self.calls += 1;
        self.triggers.push(Box::new(move |world: &mut World| {
            world.trigger_at(event, entity)
        }));
    }

    pub fn is_empty(&self) -> bool {
        self.calls == 0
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
        self.calls += 1;
        self.commands.push(Command::Spawn(pending));
        let commands = &mut self.commands;
        bundle.record(&mut self.items, &mut |item| {
            commands.push(Command::Insert(Target::Pending(pending), item));
        });
        pending
    }

    /// Records giving a target a component: a value, a `Shared`, a `ConstShared` or a `PerChunk`.
    pub fn insert<I: BundleItem>(&mut self, target: impl Into<Target>, item: I) {
        let target = self.check(target);
        self.calls += 1;
        let item = item.record(&mut self.items);
        self.commands.push(Command::Insert(target, item));
    }

    /// Records taking a component off a target.
    pub fn remove<T: Component>(&mut self, target: impl Into<Target>) {
        let target = self.check(target);
        let sparse: Option<fn(&mut World, Entity)> = (T::STORAGE == Storage::Sparse).then_some(
            (|world: &mut World, entity: Entity| {
                world.remove::<T>(entity);
            }) as fn(&mut World, Entity),
        );
        self.calls += 1;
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
        self.calls += 1;
        self.commands
            .push(Command::Remove(target, Removal { key, sparse: None }));
    }

    /// Records taking a shared value's reference off a target.
    pub fn remove_shared<T: SharedComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<Shared<T>>());
    }

    /// Records taking a const-shared value off a target.
    pub fn remove_const_shared<T: SharedComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<ConstShared<T>>());
    }

    /// Records taking a chunk component off a target.
    pub fn remove_per_chunk<T: ChunkComponent>(&mut self, target: impl Into<Target>) {
        self.remove_key(target, TypeId::of::<PerChunk<T>>());
    }

    /// Records removing a target. It wins over every other command for that target, before or after.
    pub fn despawn(&mut self, target: impl Into<Target>) {
        let target = self.check(target);
        self.calls += 1;
        self.commands.push(Command::Despawn(target));
    }
}

/// A system's command buffers: its own, and one per chunk for what its parallel visits record.
#[derive(Debug, Default)]
pub struct CommandsState {
    own: CommandBuffer,
    chunks: Vec<TaskCell<CommandBuffer>>,
    /// How many of `chunks` have been handed out since the last sync point.
    used: usize,
}

impl CommandsState {
    /// Every buffer that may hold commands, in the order they apply: the system's own, then its chunks'.
    /// It leaves them marked as handed out, so call it once per sync point.
    pub(crate) fn buffers<'a>(&'a mut self, out: &mut Vec<&'a mut CommandBuffer>) {
        out.push(&mut self.own);
        let used = std::mem::take(&mut self.used);
        out.extend(self.chunks[..used].iter_mut().map(TaskCell::get_mut));
    }
}

/// Records structural changes from a system, applied at the next sync point or when the run ends.
/// It has every method of [`CommandBuffer`].
#[derive(Debug)]
pub struct Commands<'s> {
    state: &'s mut CommandsState,
}

impl<'s> Commands<'s> {
    pub(crate) fn new(state: &'s mut CommandsState) -> Commands<'s> {
        Commands { state }
    }

    /// The next `count` chunk buffers, in chunk order, each for one chunk's visit.
    pub(crate) fn chunk_buffers(&mut self, count: usize) -> &[TaskCell<CommandBuffer>] {
        let state = &mut *self.state;
        let start = state.used;
        state.used += count;
        if state.chunks.len() < state.used {
            state
                .chunks
                .resize_with(state.used, || TaskCell::new(CommandBuffer::new()));
        }
        &state.chunks[start..state.used]
    }
}

impl std::ops::Deref for Commands<'_> {
    type Target = CommandBuffer;

    #[inline]
    fn deref(&self) -> &CommandBuffer {
        &self.state.own
    }
}

impl std::ops::DerefMut for Commands<'_> {
    #[inline]
    fn deref_mut(&mut self) -> &mut CommandBuffer {
        &mut self.state.own
    }
}

/// One change left after folding a target's commands.
#[derive(Clone, Copy)]
pub(crate) enum Change {
    Set { buffer: u32, item: ItemRef },
    Remove(Removal),
}

impl Change {
    fn key(&self) -> TypeId {
        match self {
            Change::Set { item, .. } => item.key,
            Change::Remove(removal) => removal.key,
        }
    }
}

/// The waiting values of the buffers being applied.
pub(crate) struct Waiting<'a> {
    pub(crate) buffers: Vec<&'a mut ItemStores>,
    /// Each buffer's kinds, worked out once per sync point, by store. A world's component ids are
    /// its own, so they aren't kept in the buffer, which could next go to another world.
    pub(crate) kinds: Vec<Vec<Option<Kind>>>,
}

impl Waiting<'_> {
    fn at(&mut self, buffer: u32, item: ItemRef) -> &mut dyn ItemStore {
        self.buffers[buffer as usize].at(item)
    }

    /// What's fixed for a waiting value's kind.
    pub(crate) fn kind(&mut self, buffer: u32, item: ItemRef, components: &mut Components) -> Kind {
        let kinds = &mut self.kinds[buffer as usize];
        if kinds.len() <= item.store as usize {
            kinds.resize(item.store as usize + 1, None);
        }
        if let Some(kind) = kinds[item.store as usize] {
            return kind;
        }
        let kind = self.buffers[buffer as usize].at(item).kind(components);
        self.kinds[buffer as usize][item.store as usize] = Some(kind);
        kind
    }

    pub(crate) fn prepare(
        &mut self,
        buffer: u32,
        item: ItemRef,
        shared: &mut SharedStores,
        const_values: &mut SharedStores,
    ) -> Option<u32> {
        self.at(buffer, item)
            .prepare(item.slot, shared, const_values)
    }

    pub(crate) fn write_new(
        &mut self,
        buffer: u32,
        item: ItemRef,
        writer: &mut RowWriter<'_>,
        column: Option<u32>,
    ) {
        self.at(buffer, item).write_new(item.slot, writer, column);
    }

    pub(crate) fn apply_direct(
        &mut self,
        buffer: u32,
        item: ItemRef,
        world: &mut World,
        entity: Entity,
    ) {
        self.at(buffer, item).apply_direct(item.slot, world, entity);
    }
}

/// Marks the end of a target's list of changes.
const END: u32 = u32::MAX;

/// One change in the flat store, linked to its target's next one, so folding allocates nothing per
/// target. A change replaced by a later one is left as `None`.
struct Node {
    next: u32,
    change: Option<Change>,
}

/// A target's commands folded into its final state.
struct Plan {
    target: Target,
    /// The buffer that first named this target.
    first_buffer: u32,
    despawned: bool,
    first: u32,
    last: u32,
}

/// Commands folded by target, in the order targets were first named. A world keeps one between
/// sync points, so its tables keep their capacity.
#[derive(Default)]
pub(crate) struct Fold {
    /// By entity slot: which sync point last named this slot, and the plan it got. Entity slots are
    /// small numbers, so a flat table beats hashing, which here missed the cache for each target.
    by_slot: Vec<(u32, u32)>,
    /// Which sync point this is, so `by_slot` needn't be cleared.
    epoch: u32,
    /// Pending spawns, and a stale handle sharing a slot with a live one. Looked up, never iterated:
    /// `plans` holds the order.
    index: FastMap<Target, u32>,
    plans: Vec<Plan>,
    nodes: Vec<Node>,
    /// The last target named, since commands for one entity usually come together.
    last: Option<(Target, usize)>,
    /// The buffer being read, which a new plan records as its first.
    buffer: u32,
    /// The plans in the order a deterministic world applies them.
    sorted: Vec<u32>,
}

impl std::fmt::Debug for Fold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fold").finish_non_exhaustive()
    }
}

impl Fold {
    fn clear(&mut self) {
        // After 2^32 sync points the old stamps could read as current, so start the table over.
        self.epoch = self.epoch.checked_add(1).unwrap_or_else(|| {
            self.by_slot.clear();
            1
        });
        self.index.clear();
        self.plans.clear();
        self.nodes.clear();
        self.last = None;
    }

    fn plan(&mut self, target: Target) -> usize {
        if let Some((last, plan)) = self.last
            && last == target
        {
            return plan;
        }
        let plan = self.find_plan(target);
        self.last = Some((target, plan));
        plan
    }

    /// Orders the plans by system, then entity, with a system's spawns after its entities in the order
    /// recorded, since they have no entity yet. A target two systems touch goes with the first.
    fn sort_plans(&mut self, groups: Option<&[u32]>) {
        let plans = &self.plans;
        self.sorted.clear();
        self.sorted.extend(0..plans.len() as u32);
        self.sorted.sort_by_key(|at| {
            let plan = &plans[*at as usize];
            let group = groups.map_or(plan.first_buffer, |g| g[plan.first_buffer as usize]);
            match plan.target {
                Target::Existing(entity) => (group, 0u8, entity.index(), entity.generation()),
                Target::Pending(_) => (group, 1u8, *at, 0),
            }
        });
    }

    fn new_plan(&mut self, target: Target) -> u32 {
        self.plans.push(Plan {
            target,
            first_buffer: self.buffer,
            despawned: false,
            first: END,
            last: END,
        });
        self.plans.len() as u32 - 1
    }

    fn find_plan(&mut self, target: Target) -> usize {
        if let Target::Existing(entity) = target {
            let slot = entity.index() as usize;
            if self.by_slot.len() <= slot {
                self.by_slot.resize(slot + 1, (0, 0));
            }
            let (epoch, plan) = self.by_slot[slot];
            if epoch != self.epoch {
                let plan = self.new_plan(target);
                self.by_slot[slot] = (self.epoch, plan);
                return plan as usize;
            }
            if self.plans[plan as usize].target == target {
                return plan as usize;
            }
            // A stale handle and a live one share this slot, so the slot can't tell them apart.
        }
        if let Some(plan) = self.index.get(&target) {
            return *plan as usize;
        }
        let plan = self.new_plan(target);
        self.index.insert(target, plan);
        plan as usize
    }

    /// A later change to a component replaces an earlier one. The earlier value stays in its slot
    /// until the buffers are cleared.
    fn change(&mut self, plan: usize, change: Change) {
        if self.plans[plan].despawned {
            return;
        }
        let key = change.key();
        let mut at = self.plans[plan].first;
        while at != END {
            let node = &mut self.nodes[at as usize];
            if node.change.as_ref().is_some_and(|c| c.key() == key) {
                node.change = None;
                break;
            }
            at = node.next;
        }
        let new = self.nodes.len() as u32;
        self.nodes.push(Node {
            next: END,
            change: Some(change),
        });
        match self.plans[plan].last {
            END => self.plans[plan].first = new,
            last => self.nodes[last as usize].next = new,
        }
        self.plans[plan].last = new;
    }

    fn despawn(&mut self, plan: usize) {
        let mut at = self.plans[plan].first;
        while at != END {
            let node = &mut self.nodes[at as usize];
            node.change = None;
            at = node.next;
        }
        self.plans[plan].despawned = true;
        self.plans[plan].first = END;
        self.plans[plan].last = END;
    }

    /// Moves a plan's surviving changes into `out`, in the order they were recorded.
    fn drain(&mut self, first: u32, out: &mut Vec<Change>) {
        let mut at = first;
        while at != END {
            let node = &mut self.nodes[at as usize];
            out.extend(node.change.take());
            at = node.next;
        }
    }
}

/// The entities a buffer's spawns became.
#[derive(Debug, Default)]
pub struct Applied {
    /// Looked up, never iterated, so its order can't reach the simulation.
    entities: FastMap<Pending, Entity>,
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
        self.apply_groups(buffers, None)
    }

    /// As [`World::apply_all`], with each buffer's system, so a deterministic world can apply by system,
    /// then entity. With no groups, each buffer counts as its own system.
    pub(crate) fn apply_groups(
        &mut self,
        buffers: &mut [&mut CommandBuffer],
        groups: Option<&[u32]>,
    ) -> Applied {
        let mut fold = std::mem::take(&mut self.fold);
        fold.clear();
        let total: usize = buffers.iter().map(|b| b.commands.len()).sum();
        fold.nodes.reserve(total);
        let mut triggers = Vec::new();
        for (index, buffer) in buffers.iter_mut().enumerate() {
            let index = index as u32;
            fold.buffer = index;
            buffer.calls = 0;
            triggers.extend(buffer.triggers.drain(..).map(|trigger| (index, trigger)));
            for command in buffer.commands.drain(..) {
                match command {
                    Command::Spawn(pending) => {
                        fold.plan(Target::Pending(pending));
                    }
                    Command::Insert(target, item) => {
                        let plan = fold.plan(target);
                        fold.change(
                            plan,
                            Change::Set {
                                buffer: index,
                                item,
                            },
                        );
                    }
                    Command::Remove(target, removal) => {
                        let plan = fold.plan(target);
                        fold.change(plan, Change::Remove(removal));
                    }
                    Command::Despawn(target) => {
                        let plan = fold.plan(target);
                        fold.despawn(plan);
                    }
                }
            }
        }

        let mut waiting = Waiting {
            kinds: vec![Vec::new(); buffers.len()],
            buffers: buffers.iter_mut().map(|b| &mut b.items).collect(),
        };
        let mut scratch = std::mem::take(&mut self.scratch);
        let mut applied = Applied::default();
        let mut changes = Vec::new();
        // One tick for the whole batch, so a system after this sync point sees all of it at once.
        let tick = self.next_tick();
        let outer = self.write_tick.replace(tick);
        if self.is_deterministic() {
            fold.sort_plans(groups);
        }
        for place in 0..fold.plans.len() {
            let at = if self.is_deterministic() {
                fold.sorted[place] as usize
            } else {
                place
            };
            let (target, despawned, first) = {
                let plan = &fold.plans[at];
                (plan.target, plan.despawned, plan.first)
            };
            fold.drain(first, &mut changes);
            match target {
                Target::Existing(entity) if despawned => {
                    self.despawn(entity);
                }
                Target::Existing(entity) => {
                    self.apply_changes(entity, &changes, &mut waiting, &mut scratch);
                }
                Target::Pending(pending) => {
                    if !despawned {
                        let entity = self.spawn_changes(&changes, &mut waiting, &mut scratch);
                        applied.entities.insert(pending, entity);
                    }
                }
            }
            changes.clear();
        }
        for items in &mut waiting.buffers {
            items.clear();
        }
        self.fold = fold;
        self.scratch = scratch;
        for (buffer, trigger) in triggers {
            // Which system recorded it, if a schedule said, for a refusal's message.
            self.recorder = groups
                .and_then(|groups| groups.get(buffer as usize))
                .and_then(|entry| self.recorder_names.get(*entry as usize))
                .cloned()
                .flatten();
            trigger(self);
        }
        self.recorder = None;
        self.write_tick = outer;
        // What hooks and observers recorded applies now, in the same flush, and fires them in turn.
        self.run_hook_commands();
        applied
    }
}
