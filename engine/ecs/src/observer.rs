//! Observers: systems an event runs (`docs/design/ecs.md`, "Hooks, observers and messages";
//! `DECISIONS.md`, "ECS observers, step 4").
//!
//! An observer is a system with a [`Trigger<E>`] parameter, added to the world with
//! [`World::observe`], or [`World::observe_entities`] to watch only some entities. `E` is one of the
//! four component changes, [`OnAdd<T>`], [`OnInsert<T>`], [`OnReplace<T>`] and [`OnRemove<T>`], which
//! fire where hooks fire and after them; an entity entering or leaving a query's match, [`Enters<F>`]
//! and [`Leaves<F>`] (a reactive query, `DECISIONS.md`, "ECS reactive queries, step 5"); or a game's own
//! [`Event`], fired with [`World::trigger`] or a command buffer's `trigger`.
//!
//! Observers of one event run in registration order, moved by `.after` and `.before` against other
//! observers of that event by name, and each honors its `run_if`. One runs at a time, with the world
//! held shared. What it records with `Commands` applies in the same flush as hooks' commands, after
//! what fired it, under the same depth limit, and messages it sends hand over as it finishes.

use crate::commands::CommandBuffer;
use crate::component::{Component, ComponentId, HookKind};
use crate::entity::Entity;
use crate::fast_hash::FastMap;
use crate::query::QueryPlan;
use crate::schedule::{Body, IntoSystem, System, SystemAccess, SystemParam, sealed};
use crate::storage::RunTicks;
use crate::storage::{QueryFilter, Terms};
use crate::world::World;
use std::any::{Any, TypeId};
use std::marker::PhantomData;
use std::sync::Mutex;

/// A type observers can watch. A game's event implements it with `impl Event for Door {}`.
pub trait Event: Send + Sync + 'static {
    /// Which observers it reaches.
    #[doc(hidden)]
    fn key(_world: &mut World) -> EventKey {
        EventKey(Key::Custom(TypeId::of::<Self>()))
    }

    /// The one value of a component change, which carries no data.
    #[doc(hidden)]
    fn marker() -> Option<&'static Self> {
        None
    }
}

/// Which observers an event reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventKey(Key);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Change(HookKind, ComponentId),
    Custom(TypeId),
}

impl EventKey {
    pub(crate) fn change(kind: HookKind, component: ComponentId) -> EventKey {
        EventKey(Key::Change(kind, component))
    }
}

fn register<T: Component>(world: &mut World) -> ComponentId {
    match world.components.register::<T>() {
        Ok(id) => id,
        Err(error) => panic!("{error}"),
    }
}

macro_rules! change_events {
    ($($name:ident $kind:ident: $doc:literal),+) => {$(
        #[doc = $doc]
        pub struct $name<T>(PhantomData<fn() -> T>);

        impl<T> std::fmt::Debug for $name<T> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }

        impl<T: Component> Event for $name<T> {
            fn key(world: &mut World) -> EventKey {
                EventKey::change(HookKind::$kind, register::<T>(world))
            }

            fn marker() -> Option<&'static Self> {
                Some(const { &$name(PhantomData) })
            }
        }
    )+};
}

change_events!(
    OnAdd Add: "An entity gained `T`, which is in place.",
    OnInsert Insert: "An entity's `T` was set, gained or replaced, and is in place.",
    OnReplace Replace: "An entity's `T` is about to be replaced or lost, and can still be read.",
    OnRemove Remove: "An entity is about to lose `T`, by removal or despawn, and can still be read."
);

/// A query's filters as a reactive query sees them: which events entering and leaving fire.
pub(crate) struct Reactive {
    /// The filter type, so each is registered once.
    filter: TypeId,
    pub(crate) plan: QueryPlan,
    enter: EventKey,
    leave: EventKey,
}

/// Registers a reactive query's filters, once, returning its place. Panics if they ask what changed or
/// was added, which entering has no "since" for.
fn reactive<F: QueryFilter + 'static>(world: &mut World) -> usize {
    let filter = TypeId::of::<F>();
    if let Some(at) = world
        .observers
        .reactive
        .iter()
        .position(|r| r.filter == filter)
    {
        return at;
    }
    let ids = F::ids(&mut world.components);
    let mut terms = Terms::default();
    F::declare(ids, &mut terms);
    let plan = QueryPlan::from_terms(terms);
    assert!(
        plan.changed.is_empty() && plan.added.is_empty(),
        "a reactive query's filters say what an entity has, so `Changed` and `Added` can't be among \
         them: `{}`",
        std::any::type_name::<F>()
    );
    world.observers.reactive.push(Reactive {
        filter,
        plan,
        enter: EventKey(Key::Custom(TypeId::of::<Enters<F>>())),
        leave: EventKey(Key::Custom(TypeId::of::<Leaves<F>>())),
    });
    world.observers.reactive.len() - 1
}

/// An entity started matching a query's filters `F`, after the change that made it.
pub struct Enters<F>(PhantomData<fn() -> F>);

/// An entity is about to stop matching a query's filters `F`, before the change, so it can still be
/// read.
pub struct Leaves<F>(PhantomData<fn() -> F>);

impl<F> std::fmt::Debug for Enters<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Enters")
    }
}

impl<F> std::fmt::Debug for Leaves<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Leaves")
    }
}

impl<F: QueryFilter + 'static> Event for Enters<F> {
    fn key(world: &mut World) -> EventKey {
        let at = reactive::<F>(world);
        world.observers.reactive[at].enter
    }

    fn marker() -> Option<&'static Self> {
        Some(const { &Enters(PhantomData) })
    }
}

impl<F: QueryFilter + 'static> Event for Leaves<F> {
    fn key(world: &mut World) -> EventKey {
        let at = reactive::<F>(world);
        world.observers.reactive[at].leave
    }

    fn marker() -> Option<&'static Self> {
        Some(const { &Leaves(PhantomData) })
    }
}

/// A change to an entity's components, for working out what it enters and leaves: what it gains and
/// loses, and which enableable components it turns off and on.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Delta<'a> {
    pub(crate) added: &'a [ComponentId],
    pub(crate) removed: &'a [ComponentId],
    pub(crate) off: &'a [ComponentId],
    pub(crate) on: &'a [ComponentId],
}

/// The event an observer is running for, and the entity it was fired at, if any.
pub struct Trigger<'w, E> {
    event: &'w E,
    entity: Option<Entity>,
}

impl<E> Trigger<'_, E> {
    pub fn event(&self) -> &E {
        self.event
    }

    /// The entity the event was fired at: a component change's entity, or `trigger_at`'s.
    pub fn entity(&self) -> Option<Entity> {
        self.entity
    }
}

impl<E: std::fmt::Debug> std::fmt::Debug for Trigger<'_, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Trigger")
            .field("event", self.event)
            .field("entity", &self.entity)
            .finish()
    }
}

/// The event being delivered, while its observers run.
pub(crate) struct Firing {
    event: Option<Box<dyn Any + Send + Sync>>,
    entity: Option<Entity>,
}

impl std::fmt::Debug for Firing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Firing")
            .field("entity", &self.entity)
            .finish_non_exhaustive()
    }
}

impl<E> sealed::Sealed for Trigger<'_, E> {}

impl<E: Event> SystemParam for Trigger<'_, E> {
    type State = ();
    type Item<'w, 's> = Trigger<'w, E>;

    fn init(world: &mut World, access: &mut SystemAccess) {
        access.trigger = Some(E::key(world));
    }

    #[inline]
    fn fetch<'w>(world: &'w World, (): &mut (), _: RunTicks) -> Trigger<'w, E> {
        let firing = world
            .firing
            .as_ref()
            .expect("an observer runs only while its event fires");
        let event = match &firing.event {
            Some(event) => event
                .downcast_ref::<E>()
                .expect("an observer runs only for the event it names"),
            None => E::marker().expect("an event with no value is a component change"),
        };
        Trigger {
            event,
            entity: firing.entity,
        }
    }
}

/// An observer through its lock. A panic in an observer leaves nothing half-changed in it, so a
/// poisoned lock is still fine to use.
fn lock(observer: &Mutex<Observer>) -> std::sync::MutexGuard<'_, Observer> {
    observer.lock().unwrap_or_else(|e| e.into_inner())
}

/// An observer's handle, to remove it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverId(u32);

struct Observer {
    name: String,
    key: EventKey,
    /// The entities it watches, or `None` for every entity.
    entities: Option<Vec<Entity>>,
    after: Vec<String>,
    before: Vec<String>,
    body: Box<dyn System<()>>,
    conditions: Vec<Box<dyn System<bool>>>,
}

/// Every observer of one world, by event, in the order they run.
#[derive(Default)]
pub(crate) struct Observers {
    /// By id; a removed observer leaves `None`. A system is `Send` but not always `Sync`, and a world
    /// is shared across threads, so each sits in a lock, taken only while the world is held mutably.
    list: Vec<Option<Mutex<Observer>>>,
    /// Each event's observers, in the order they run. Looked up, never iterated.
    by_event: FastMap<EventKey, Vec<u32>>,
    /// How many observers watch a component change, so a change can skip looking when none does.
    change_observers: u32,
    /// Sparse components with change observers, which no signature lists.
    pub(crate) watched_sparse: Vec<ComponentId>,
    /// Reactive queries' filters, in the order registered.
    pub(crate) reactive: Vec<Reactive>,
}

impl std::fmt::Debug for Observers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Observers")
            .field("count", &self.list.iter().flatten().count())
            .finish()
    }
}

impl Observers {
    #[inline]
    pub(crate) fn watch_changes(&self) -> bool {
        self.change_observers > 0
    }

    /// Orders an event's observers: registration order, moved by their `after` and `before`. Panics on
    /// a name no observer of the event has, or a cycle.
    fn reorder(&mut self, key: EventKey) {
        let Some(ids) = self.by_event.get(&key) else {
            return;
        };
        let mut ids = ids.clone();
        ids.sort_unstable();
        let names: Vec<Option<String>> = ids
            .iter()
            .map(|id| {
                self.list[*id as usize]
                    .as_ref()
                    .map(|o| lock(o).name.clone())
            })
            .collect();
        let name_of = |id: u32| {
            ids.iter()
                .position(|i| *i == id)
                .and_then(|place| names[place].as_deref())
        };
        let find = |label: &str| -> u32 {
            *ids.iter()
                .find(|id| name_of(**id) == Some(label))
                .unwrap_or_else(|| {
                    let names: Vec<_> = ids.iter().filter_map(|id| name_of(*id)).collect();
                    panic!("no observer of this event is named `{label}`; there are {names:?}")
                })
        };
        // Edges as places in `ids`: `from` runs before `to`.
        let mut edges: Vec<(usize, usize)> = Vec::new();
        for (place, id) in ids.iter().enumerate() {
            let observer = lock(
                self.list[*id as usize]
                    .as_ref()
                    .expect("listed observers exist"),
            );
            for label in &observer.after {
                let other = find(label);
                edges.push((ids.iter().position(|i| *i == other).unwrap(), place));
            }
            for label in &observer.before {
                let other = find(label);
                edges.push((place, ids.iter().position(|i| *i == other).unwrap()));
            }
        }
        // Registration order, with each observer placed after what it must follow: only what an order
        // names moves.
        fn place(
            at: usize,
            edges: &[(usize, usize)],
            state: &mut [u8],
            order: &mut Vec<usize>,
            cycle: &mut Vec<usize>,
        ) {
            match state[at] {
                2 => return,
                1 => {
                    cycle.push(at);
                    return;
                }
                _ => {}
            }
            state[at] = 1;
            let mut before: Vec<usize> = edges
                .iter()
                .filter(|(_, to)| *to == at)
                .map(|(from, _)| *from)
                .collect();
            before.sort_unstable();
            for from in before {
                place(from, edges, state, order, cycle);
            }
            state[at] = 2;
            order.push(at);
        }
        let mut state = vec![0u8; ids.len()];
        let mut places = Vec::with_capacity(ids.len());
        let mut cycle = Vec::new();
        for at in 0..ids.len() {
            place(at, &edges, &mut state, &mut places, &mut cycle);
        }
        if !cycle.is_empty() {
            let names: Vec<_> = cycle.iter().filter_map(|at| name_of(ids[*at])).collect();
            panic!("these observers' orders form a cycle: {names:?}");
        }
        let order: Vec<u32> = places.iter().map(|at| ids[*at]).collect();
        self.by_event.insert(key, order);
    }

    /// The observers an event fired at `entity` reaches, in order.
    fn reached(&self, key: EventKey, entity: Option<Entity>) -> Vec<u32> {
        let Some(ids) = self.by_event.get(&key) else {
            return Vec::new();
        };
        ids.iter()
            .copied()
            .filter(|id| {
                let observer = lock(
                    self.list[*id as usize]
                        .as_ref()
                        .expect("listed observers exist"),
                );
                match &observer.entities {
                    None => true,
                    Some(watched) => entity.is_some_and(|e| watched.contains(&e)),
                }
            })
            .collect()
    }
}

impl World {
    /// Adds an observer of every entity: a system with a `Trigger<E>` parameter. Panics if it has none,
    /// is exclusive, or names an observer to order against that its event has none of.
    pub fn observe<Marker>(&mut self, system: impl IntoSystem<Marker>) -> ObserverId {
        self.add_observer(system.config(), None)
    }

    /// Adds an observer of these entities only. An event fired at one of them reaches it, and so do
    /// changes to their components.
    pub fn observe_entities<Marker>(
        &mut self,
        system: impl IntoSystem<Marker>,
        entities: &[Entity],
    ) -> ObserverId {
        self.add_observer(system.config(), Some(entities.to_vec()))
    }

    fn add_observer(
        &mut self,
        config: crate::schedule::SystemConfig,
        entities: Option<Vec<Entity>>,
    ) -> ObserverId {
        let name = config.name;
        let mut body = match config.body {
            Body::System(system) => system,
            Body::Exclusive(_) => panic!("observer `{name}` is exclusive; an observer is a system"),
        };
        let access = body.init(self, None);
        let key = access.trigger.unwrap_or_else(|| {
            panic!("observer `{name}` has no `Trigger<E>` parameter naming the event it watches")
        });
        let mut conditions = config.place.conditions;
        for condition in &mut conditions {
            condition.init(self, None);
        }
        let id = self.observers.list.len() as u32;
        if let Key::Change(_, component) = key.0 {
            self.observers.change_observers += 1;
            let info = self.components.info(component);
            if info.sparse && !self.observers.watched_sparse.contains(&component) {
                self.observers.watched_sparse.push(component);
            }
        }
        self.observers.list.push(Some(Mutex::new(Observer {
            name,
            key,
            entities,
            after: config.place.after,
            before: config.place.before,
            body,
            conditions,
        })));
        self.observers.by_event.entry(key).or_default().push(id);
        self.observers.reorder(key);
        ObserverId(id)
    }

    /// Removes an observer, unregistering any readers it holds.
    pub fn remove_observer(&mut self, id: ObserverId) {
        let Some(observer) = self
            .observers
            .list
            .get_mut(id.0 as usize)
            .and_then(Option::take)
        else {
            return;
        };
        let mut observer = observer.into_inner().unwrap_or_else(|e| e.into_inner());
        if let Some(ids) = self.observers.by_event.get_mut(&observer.key) {
            ids.retain(|other| *other != id.0);
        }
        if matches!(observer.key.0, Key::Change(..)) {
            self.observers.change_observers -= 1;
        }
        observer.body.release(self);
        for condition in &mut observer.conditions {
            condition.release(self);
        }
    }

    /// Fires a game's event, reaching observers that watch every entity, and applies what they record.
    pub fn trigger<E: Event>(&mut self, event: E) {
        let key = E::key(self);
        self.deliver(key, None, Some(Box::new(event)));
        self.settle_hooks();
    }

    /// Fires a game's event at an entity, reaching observers that watch it and those that watch every
    /// entity, and applies what they record.
    pub fn trigger_at<E: Event>(&mut self, event: E, entity: Entity) {
        let key = E::key(self);
        self.deliver(key, Some(entity), Some(Box::new(event)));
        self.settle_hooks();
    }

    /// Whether a live entity matches a reactive query's filters, as it is or as it would be after a
    /// change.
    fn matches_after(&self, plan: &QueryPlan, entity: Entity, delta: Option<&Delta<'_>>) -> bool {
        let Some(at) = self.location(entity) else {
            return false;
        };
        let archetype = &self.archetypes[at.archetype() as usize];
        let has_now = |id: ComponentId| {
            let info = self.components.info(id);
            if info.sparse {
                self.sparse.contains_erased(info.type_id, entity)
            } else {
                archetype.has(id)
            }
        };
        let on_now = |id: ComponentId| {
            let layout = archetype.layout();
            match layout.enable_of(id) {
                Some(mask) => archetype
                    .chunk(at.chunk())
                    .is_enabled(layout, mask, at.row()),
                None => true,
            }
        };
        let has = |id: &ComponentId| match delta {
            Some(delta) if delta.added.contains(id) => true,
            Some(delta) if delta.removed.contains(id) => false,
            _ => has_now(*id),
        };
        // New components start on.
        let on = |id: &ComponentId| match delta {
            Some(delta) if delta.added.contains(id) || delta.on.contains(id) => true,
            Some(delta) if delta.off.contains(id) => false,
            _ => on_now(*id),
        };
        plan.required.iter().all(has)
            && !plan.excluded.iter().any(has)
            && plan.row_on.iter().all(|id| has(id) && on(id))
            && !plan.row_off.iter().any(|id| has(id) && on(id))
            && plan.row_disabled.iter().all(|id| has(id) && !on(id))
    }

    /// Before a change: fires what the entity leaves, and returns what it will enter, for
    /// [`World::reactive_enter`] after.
    #[inline]
    pub(crate) fn reactive_leave(&mut self, entity: Entity, delta: &Delta<'_>) -> Vec<usize> {
        if self.silent || self.observers.reactive.is_empty() {
            return Vec::new();
        }
        self.reactive_leave_slow(entity, delta)
    }

    /// `reactive_leave` once there are reactive queries.
    fn reactive_leave_slow(&mut self, entity: Entity, delta: &Delta<'_>) -> Vec<usize> {
        let mut leaving = Vec::new();
        let mut entering = Vec::new();
        for (at, reactive) in self.observers.reactive.iter().enumerate() {
            let before = self.matches_after(&reactive.plan, entity, None);
            let after = self.matches_after(&reactive.plan, entity, Some(delta));
            if before && !after {
                leaving.push(reactive.leave);
            } else if !before && after {
                entering.push(at);
            }
        }
        for key in leaving {
            self.deliver(key, Some(entity), None);
        }
        entering
    }

    /// After a change: fires what the entity entered.
    #[inline]
    pub(crate) fn reactive_enter(&mut self, entity: Entity, entering: Vec<usize>) {
        if entering.is_empty() {
            return;
        }
        for at in entering {
            let key = self.observers.reactive[at].enter;
            self.deliver(key, Some(entity), None);
        }
    }

    /// After a spawn: fires what the new entity entered.
    #[inline]
    pub(crate) fn reactive_spawned(&mut self, entity: Entity) {
        if self.silent || self.observers.reactive.is_empty() {
            return;
        }
        self.reactive_spawned_slow(entity);
    }

    /// `reactive_spawned` once there are reactive queries.
    fn reactive_spawned_slow(&mut self, entity: Entity) {
        let entering: Vec<usize> = (0..self.observers.reactive.len())
            .filter(|at| self.matches_after(&self.observers.reactive[*at].plan, entity, None))
            .collect();
        self.reactive_enter(entity, entering);
    }

    /// Before a despawn: fires what the entity leaves.
    pub(crate) fn reactive_despawning(&mut self, entity: Entity) {
        if self.silent || self.observers.reactive.is_empty() {
            return;
        }
        let leaving: Vec<EventKey> = self
            .observers
            .reactive
            .iter()
            .filter(|reactive| self.matches_after(&reactive.plan, entity, None))
            .map(|reactive| reactive.leave)
            .collect();
        for key in leaving {
            self.deliver(key, Some(entity), None);
        }
    }

    /// Runs the observers an event reaches, one at a time, gathering what they record.
    pub(crate) fn deliver(
        &mut self,
        key: EventKey,
        entity: Option<Entity>,
        event: Option<Box<dyn Any + Send + Sync>>,
    ) {
        let reached = self.observers.reached(key, entity);
        if reached.is_empty() {
            return;
        }
        let outer = self.firing.replace(Firing { event, entity });
        for id in reached {
            let Some(observer) = self.observers.list[id as usize].take() else {
                continue;
            };
            let mut observer = observer.into_inner().unwrap_or_else(|e| e.into_inner());
            let this_run = self.next_tick();
            let mut proceed = true;
            for condition in &mut observer.conditions {
                proceed &= condition.run(self, this_run);
            }
            if proceed {
                observer.body.run(self, this_run);
                observer.body.flush(self);
                let mut buffers: Vec<&mut CommandBuffer> = Vec::new();
                observer.body.buffers(&mut buffers);
                for buffer in buffers {
                    if !buffer.is_empty() {
                        self.hook_chain.push(observer.name.clone());
                        self.observer_commands.push(std::mem::take(buffer));
                    }
                }
            }
            self.observers.list[id as usize] = Some(Mutex::new(observer));
        }
        self.firing = outer;
    }
}
