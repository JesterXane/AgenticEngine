//! Messages and removal tracking (`docs/design/ecs.md`, "Change detection, events and observers";
//! `DECISIONS.md`, "ECS messages and removals, step 2").
//!
//! A message is any `Send + Sync + 'static` value. A system sends with [`MessageWriter`], into a buffer
//! of its own, and buffers merge in the schedule's built order at the next sync point, so senders never
//! clash and the order is the same on any thread count. A system reads with [`MessageReader`], which
//! sees each message once. [`Removed`] lists entities that lost a component, by removal or despawn, and
//! [`Despawned`] lists despawned entities.
//!
//! Every reader is registered, and a message or removal stays until each has seen it. A new reader
//! starts at the end, and with no readers nothing is kept. A system's readers register when its schedule
//! builds, and [`crate::schedule::Schedule::release`] unregisters them.

use crate::component::{Component, ComponentId};
use crate::entity::Entity;
use crate::fast_hash::FastMap;
use std::any::{Any, TypeId};
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

/// What a queue holds: one message type, one component's removals, or despawns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum QueueKey {
    Message(TypeId),
    Removed(ComponentId),
    Despawned,
}

/// A registered reader of one queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderId {
    key: QueueKey,
    slot: u32,
}

impl ReaderId {
    pub(crate) fn slot(self) -> u32 {
        self.slot
    }
}

/// Items in the order they arrived, kept until every reader has read past them.
pub(crate) struct Queue<T> {
    /// The sequence number of the first item kept.
    first: u64,
    items: VecDeque<T>,
    /// Each reader's next sequence number, or `None` for a free slot. A reader moves its own place
    /// while the queue is held shared during a run, and nothing else writes it then; the queue itself
    /// changes only while the world is held mutably.
    readers: Vec<Option<AtomicU64>>,
}

impl<T> Queue<T> {
    fn new() -> Queue<T> {
        Queue {
            first: 0,
            items: VecDeque::new(),
            readers: Vec::new(),
        }
    }

    fn end(&self) -> u64 {
        self.first + self.items.len() as u64
    }

    fn has_readers(&self) -> bool {
        self.readers.iter().any(Option::is_some)
    }

    /// Adds an item, kept only if someone will read it.
    fn push(&mut self, item: T) {
        if self.has_readers() {
            self.items.push_back(item);
        }
    }

    fn add_reader(&mut self) -> u32 {
        let at = Some(AtomicU64::new(self.end()));
        match self.readers.iter().position(Option::is_none) {
            Some(free) => {
                self.readers[free] = at;
                free as u32
            }
            None => {
                self.readers.push(at);
                (self.readers.len() - 1) as u32
            }
        }
    }

    fn remove_reader(&mut self, slot: u32) {
        if let Some(reader) = self.readers.get_mut(slot as usize) {
            *reader = None;
        }
        self.trim();
    }

    /// Drops what every reader has read.
    fn trim(&mut self) {
        let lowest = self
            .readers
            .iter()
            .flatten()
            .map(|place| place.load(Relaxed))
            .min()
            .unwrap_or_else(|| self.end());
        while self.first < lowest && self.items.pop_front().is_some() {
            self.first += 1;
        }
        if self.items.is_empty() {
            self.first = lowest.max(self.first);
        }
    }

    /// What a reader hasn't read yet, moving its place to the end.
    pub(crate) fn read(&self, slot: u32) -> impl Iterator<Item = &T> {
        let place = self.readers[slot as usize]
            .as_ref()
            .expect("a reader reads only while registered");
        let from = place.swap(self.end(), Relaxed).max(self.first);
        self.items.range((from - self.first) as usize..)
    }

    fn len(&self) -> usize {
        self.items.len()
    }
}

/// A queue with its item type erased, so a reader can be removed by its id.
trait AnyQueue: Send + Sync {
    fn remove_reader(&mut self, slot: u32);
    fn trim(&mut self);
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<T: Send + Sync + 'static> AnyQueue for Queue<T> {
    fn remove_reader(&mut self, slot: u32) {
        Queue::remove_reader(self, slot);
    }

    fn trim(&mut self) {
        Queue::trim(self);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Every queue of one world. Looked up, never iterated in a way that reaches the simulation: each
/// queue's order is the order its items arrived.
#[derive(Default)]
pub(crate) struct Messages {
    messages: FastMap<TypeId, Box<dyn AnyQueue>>,
    removed: FastMap<ComponentId, Queue<Entity>>,
    despawned: Option<Queue<Entity>>,
}

impl std::fmt::Debug for Messages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Messages")
            .field("types", &self.messages.len())
            .field("removals", &self.removed.len())
            .finish()
    }
}

impl Messages {
    pub(crate) fn queue<T: Send + Sync + 'static>(&self) -> Option<&Queue<T>> {
        self.messages
            .get(&TypeId::of::<T>())?
            .as_any()
            .downcast_ref()
    }

    fn queue_mut<T: Send + Sync + 'static>(&mut self) -> &mut Queue<T> {
        self.messages
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(Queue::<T>::new()))
            .as_any_mut()
            .downcast_mut()
            .expect("queues are keyed by their type")
    }

    pub(crate) fn send<T: Send + Sync + 'static>(&mut self, message: T) {
        if let Some(queue) = self
            .messages
            .get_mut(&TypeId::of::<T>())
            .and_then(|queue| queue.as_any_mut().downcast_mut::<Queue<T>>())
        {
            queue.push(message);
        }
    }

    pub(crate) fn add_reader<T: Send + Sync + 'static>(&mut self) -> ReaderId {
        ReaderId {
            key: QueueKey::Message(TypeId::of::<T>()),
            slot: self.queue_mut::<T>().add_reader(),
        }
    }

    pub(crate) fn add_removal_reader(&mut self, component: ComponentId) -> ReaderId {
        ReaderId {
            key: QueueKey::Removed(component),
            slot: self
                .removed
                .entry(component)
                .or_insert_with(Queue::new)
                .add_reader(),
        }
    }

    pub(crate) fn add_despawn_reader(&mut self) -> ReaderId {
        ReaderId {
            key: QueueKey::Despawned,
            slot: self.despawned.get_or_insert_with(Queue::new).add_reader(),
        }
    }

    pub(crate) fn remove_reader(&mut self, reader: ReaderId) {
        match reader.key {
            QueueKey::Message(type_id) => {
                if let Some(queue) = self.messages.get_mut(&type_id) {
                    queue.remove_reader(reader.slot);
                }
            }
            QueueKey::Removed(component) => {
                if let Some(queue) = self.removed.get_mut(&component) {
                    queue.remove_reader(reader.slot);
                }
            }
            QueueKey::Despawned => {
                if let Some(queue) = &mut self.despawned {
                    queue.remove_reader(reader.slot);
                }
            }
        }
    }

    /// Drops what every reader has read, at a sync point.
    pub(crate) fn trim(&mut self) {
        for queue in self.messages.values_mut() {
            queue.trim();
        }
        for queue in self.removed.values_mut() {
            queue.trim();
        }
        if let Some(queue) = &mut self.despawned {
            queue.trim();
        }
    }

    /// Whether anything reads removals or despawns, so a despawn can skip recording when nothing does.
    pub(crate) fn tracks_removals(&self) -> bool {
        !self.removed.is_empty() || self.despawned.is_some()
    }

    /// Records that an entity lost a component, if anything reads that.
    #[inline]
    pub(crate) fn record_removal(&mut self, component: ComponentId, entity: Entity) {
        // No reader of any removal, the usual case, needs no hashing.
        if self.removed.is_empty() {
            return;
        }
        if let Some(queue) = self.removed.get_mut(&component) {
            queue.push(entity);
        }
    }

    /// Records a despawn, if anything reads despawns.
    pub(crate) fn record_despawn(&mut self, entity: Entity) {
        if let Some(queue) = &mut self.despawned {
            queue.push(entity);
        }
    }

    /// The components whose removals are read, for a despawn to check sparse ones.
    pub(crate) fn removal_components(&self) -> impl Iterator<Item = ComponentId> + '_ {
        self.removed.keys().copied()
    }

    pub(crate) fn removed_queue(&self, component: ComponentId) -> Option<&Queue<Entity>> {
        self.removed.get(&component)
    }

    pub(crate) fn despawned_queue(&self) -> Option<&Queue<Entity>> {
        self.despawned.as_ref()
    }

    pub(crate) fn pending<T: Send + Sync + 'static>(&self) -> usize {
        self.queue::<T>().map_or(0, Queue::len)
    }

    pub(crate) fn pending_removals(&self, component: ComponentId) -> usize {
        self.removed.get(&component).map_or(0, Queue::len)
    }
}

/// Sends messages of one type. They're readable after the next sync point.
pub struct MessageWriter<'s, T> {
    pub(crate) buffer: &'s mut Vec<T>,
}

impl<T> MessageWriter<'_, T> {
    pub fn send(&mut self, message: T) {
        self.buffer.push(message);
    }
}

impl<T> std::fmt::Debug for MessageWriter<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageWriter")
            .field("waiting", &self.buffer.len())
            .finish()
    }
}

/// Reads messages of one type, each once.
pub struct MessageReader<'w, T> {
    pub(crate) queue: Option<&'w Queue<T>>,
    pub(crate) slot: u32,
}

impl<T> MessageReader<'_, T> {
    /// The messages this reader hasn't read, oldest first. They count as read once this is called.
    pub fn read(&mut self) -> impl Iterator<Item = &T> {
        self.queue
            .into_iter()
            .flat_map(move |queue| queue.read(self.slot))
    }
}

impl<T> std::fmt::Debug for MessageReader<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageReader").finish_non_exhaustive()
    }
}

/// The entities that lost a component since this reader last read, by removal or despawn.
pub struct Removed<'w, T> {
    pub(crate) queue: Option<&'w Queue<Entity>>,
    pub(crate) slot: u32,
    pub(crate) marker: std::marker::PhantomData<fn() -> T>,
}

impl<T: Component> Removed<'_, T> {
    /// The entities, oldest first. They count as read once this is called.
    pub fn read(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.queue
            .into_iter()
            .flat_map(move |queue| queue.read(self.slot))
            .copied()
    }
}

impl<T> std::fmt::Debug for Removed<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Removed").finish_non_exhaustive()
    }
}

/// The entities despawned since this reader last read.
pub struct Despawned<'w> {
    pub(crate) queue: Option<&'w Queue<Entity>>,
    pub(crate) slot: u32,
}

impl Despawned<'_> {
    /// The entities, oldest first. They count as read once this is called.
    pub fn read(&mut self) -> impl Iterator<Item = Entity> + '_ {
        self.queue
            .into_iter()
            .flat_map(move |queue| queue.read(self.slot))
            .copied()
    }
}

impl std::fmt::Debug for Despawned<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Despawned").finish_non_exhaustive()
    }
}
