//! Systems and their schedule (`docs/design/ecs.md`, "Scheduling and parallelism"; `DECISIONS.md`, "ECS
//! aliasing checks" and "ECS systems").
//!
//! A system is a plain function whose parameters say what it touches: [`Query`], [`Res`], [`ResMut`]
//! and [`Commands`]. Those parameters are read when the schedule builds, before anything runs, and a
//! build reports every problem it finds at once.
//!
//! A system gets the world through a shared reference, as parallel systems will in step 5. Values are
//! reached through the raw memory behind it, which the build's access checks keep from overlapping.

use crate::commands::{CommandBuffer, Commands, CommandsState};
use crate::component::{Component, ComponentId, Components};
use crate::dsl::short_name;
use crate::executor::TaskCell;
use crate::lod::Rates;
use crate::message::{Despawned, MessageReader, MessageWriter, ReaderId, Removed};
use crate::profile::{
    ComponentVisit, Profile, STAGE_WORTH_SHARING_NS, SystemProfile, WORTH_SHARING_NS,
    clock_available, now_ns,
};
use crate::query::{Query, QueryData, QueryFilter, QueryPlan, QueryState};
use crate::storage::RunTicks;
use crate::world::World;
use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};

/// Why a schedule wouldn't build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    /// A system's parameters would alias this data.
    Conflict { system: String, data: String },
    /// A system or its condition needs a resource the world doesn't have.
    MissingResource { system: String, resource: String },
    /// An order or set names something that doesn't exist.
    UnknownLabel {
        system: String,
        label: String,
        known: Vec<String>,
    },
    /// Two systems, or a system and a set, share a name.
    DuplicateName { name: String },
    /// Orders that can't all hold.
    Cycle { systems: Vec<String> },
    /// A run condition writes something or records commands.
    ConditionWrites { system: String, data: String },
    /// A tick rate that doesn't turn into a whole number of steps.
    BadRate {
        system: String,
        hz: u32,
        step_hz: u32,
    },
    /// Tick rates in a phase that runs per frame, whose length isn't fixed.
    RatesInFramePhase { system: String },
    /// A loaded trait lists a system no `Phases::name_system` named: reported with the first phase,
    /// since an unknown system has none (`DECISIONS.md`, "ECS templates, step 10").
    UnknownTraitSystem {
        trait_name: String,
        system: String,
        known: Vec<String>,
    },
    /// Two systems fight over this data with no order between them, so the result would depend on
    /// which ran first.
    Ambiguity {
        first: String,
        second: String,
        data: Vec<String>,
    },
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScheduleError::Conflict { system, data } => write!(
                f,
                "system `{system}` writes `{data}` along with another use of it, which would alias \
                 it; change one parameter, or keep two queries apart with `With` and `Without`"
            ),
            ScheduleError::MissingResource { system, resource } => write!(
                f,
                "system `{system}` needs the resource `{resource}`; add it with `insert_resource` \
                 before building"
            ),
            ScheduleError::UnknownLabel {
                system,
                label,
                known,
            } => write!(
                f,
                "system `{system}` is ordered against `{label}`, which is no system or set here; \
                 these exist: {}",
                known.join(", ")
            ),
            ScheduleError::DuplicateName { name } => write!(
                f,
                "`{name}` names two things in this schedule; give one another name with `.named`"
            ),
            ScheduleError::Cycle { systems } => write!(
                f,
                "these systems are ordered in a circle: {}",
                systems.join(", ")
            ),
            ScheduleError::ConditionWrites { system, data } => write!(
                f,
                "a run condition on system `{system}` uses `{data}` to change something, and a \
                 condition may only read"
            ),
            ScheduleError::BadRate {
                system,
                hz,
                step_hz,
            } => write!(
                f,
                "system `{system}` asks for {hz} Hz, which isn't a whole number of steps at {step_hz} \
                 steps a second; use a rate that divides it evenly, no higher than it"
            ),
            ScheduleError::UnknownTraitSystem {
                trait_name,
                system,
                known,
            } => write!(
                f,
                "trait `{trait_name}` lists system `{system}`, which no `name_system` named; named: {}",
                known.join(", ")
            ),
            ScheduleError::RatesInFramePhase { system } => write!(
                f,
                "system `{system}` has tick rates in a phase that runs per frame, whose length isn't \
                 fixed; move it to a step phase, or remove its rates"
            ),
            ScheduleError::Ambiguity {
                first,
                second,
                data,
            } => write!(
                f,
                "systems `{first}` and `{second}` both use {}, at least one to change it, with no \
                 order between them; order them with `.after` or `.before`, or accept either order \
                 with `.ambiguous_with`",
                data.iter()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl std::error::Error for ScheduleError {}

/// A resource a system uses.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ResourceUse {
    id: TypeId,
    name: String,
}

impl ResourceUse {
    fn of<T: 'static>() -> ResourceUse {
        ResourceUse {
            id: TypeId::of::<T>(),
            name: short_name(std::any::type_name::<T>()),
        }
    }
}

/// What a system touches, read from its parameters.
#[derive(Clone, Debug, Default)]
pub struct SystemAccess {
    queries: Vec<QueryPlan>,
    /// Components a query's terms alias within that one query.
    aliased: Vec<ComponentId>,
    resource_reads: Vec<ResourceUse>,
    resource_writes: Vec<ResourceUse>,
    commands: bool,
    /// It sends messages, which a sync point hands to the world.
    messages: bool,
    /// The event an observer's `Trigger` names, if it has one.
    pub(crate) trigger: Option<crate::observer::EventKey>,
    /// Steps between ticks for High, Medium and Low, for a system with rates.
    periods: Option<[u32; 3]>,
}

impl SystemAccess {
    /// Whether two queries can never reach the same chunk. Enable bits and sparse sets tell rows
    /// apart, but a chunk view reaches a whole column, so only an archetype's signature counts.
    fn apart(a: &QueryPlan, b: &QueryPlan) -> bool {
        a.required.iter().any(|id| b.excluded.contains(id))
            || b.required.iter().any(|id| a.excluded.contains(id))
    }

    /// The components two queries could reach at once with at least one writing.
    fn query_clashes(a: &QueryPlan, b: &QueryPlan) -> Vec<ComponentId> {
        if Self::apart(a, b) {
            // Apart by signature, but a read that reaches beyond its archetypes still meets a writer.
            let beyond = |writer: &QueryPlan, other: &QueryPlan| {
                writer
                    .writes
                    .iter()
                    .filter(|id| other.reads_beyond.contains(id))
                    .copied()
                    .collect::<Vec<_>>()
            };
            let mut found = beyond(a, b);
            found.extend(beyond(b, a));
            return found;
        }
        let clash = |writer: &QueryPlan, other: &QueryPlan| {
            // Reading what changed reads the ticks a writer records.
            let touched = |id: &&ComponentId| {
                other.reads.contains(id)
                    || other.writes.contains(id)
                    || other.changed.contains(id)
                    || other.added.contains(id)
            };
            writer
                .writes
                .iter()
                .filter(touched)
                .copied()
                .collect::<Vec<_>>()
        };
        let mut found = clash(a, b);
        found.extend(clash(b, a));
        found
    }

    /// The names of the data this system's own parameters would alias.
    fn conflicts(&self, components: &Components) -> Vec<String> {
        let mut found = Vec::new();
        let mut note = |name: String| {
            if !found.contains(&name) {
                found.push(name);
            }
        };
        for id in &self.aliased {
            note(components.info(*id).short_name());
        }
        for (i, a) in self.queries.iter().enumerate() {
            for b in &self.queries[i + 1..] {
                for id in Self::query_clashes(a, b) {
                    note(components.info(id).short_name());
                }
            }
        }
        for (i, write) in self.resource_writes.iter().enumerate() {
            let again = self.resource_writes[..i].iter().any(|w| w.id == write.id)
                || self.resource_reads.iter().any(|r| r.id == write.id);
            if again {
                note(write.name.clone());
            }
        }
        found
    }

    /// The names of the data two systems would fight over, were they to run in either order.
    fn clashes_with(&self, other: &SystemAccess, components: &Components) -> Vec<String> {
        let mut found = Vec::new();
        for a in &self.queries {
            for b in &other.queries {
                for id in Self::query_clashes(a, b) {
                    let name = components.info(id).short_name();
                    if !found.contains(&name) {
                        found.push(name);
                    }
                }
            }
        }
        let mut resource =
            |writes: &[ResourceUse], reads: &[ResourceUse], writes_too: &[ResourceUse]| {
                for write in writes {
                    let touched = reads.iter().chain(writes_too).any(|r| r.id == write.id);
                    if touched && !found.contains(&write.name) {
                        found.push(write.name.clone());
                    }
                }
            };
        resource(
            &self.resource_writes,
            &other.resource_reads,
            &other.resource_writes,
        );
        resource(
            &other.resource_writes,
            &self.resource_reads,
            &self.resource_writes,
        );
        found
    }

    /// Whether this system touches anything an exclusive system could change under it.
    fn touches_anything(&self) -> bool {
        !self.queries.is_empty()
            || !self.resource_reads.is_empty()
            || !self.resource_writes.is_empty()
            || self.commands
    }

    /// What a condition uses to change something.
    fn writes(&self, components: &Components) -> Vec<String> {
        let mut found = Vec::new();
        for query in &self.queries {
            found.extend(
                query
                    .writes
                    .iter()
                    .map(|id| components.info(*id).short_name()),
            );
        }
        found.extend(self.resource_writes.iter().map(|w| w.name.clone()));
        if self.commands {
            found.push("Commands".to_owned());
        }
        found
    }

    fn merge(&mut self, other: &SystemAccess) {
        self.queries.extend(other.queries.iter().cloned());
        self.aliased.extend(other.aliased.iter().copied());
        self.resource_reads
            .extend(other.resource_reads.iter().cloned());
        self.resource_writes
            .extend(other.resource_writes.iter().cloned());
        self.commands |= other.commands;
        self.messages |= other.messages;
    }

    /// The access in words, each thing named once.
    /// What it reads and writes, by name, components then resources, each once.
    fn names(&self, components: &Components) -> (Vec<String>, Vec<String>) {
        let mut reads: Vec<String> = Vec::new();
        let mut writes: Vec<String> = Vec::new();
        let note = |list: &mut Vec<String>, name: String| {
            if !list.contains(&name) {
                list.push(name);
            }
        };
        for query in &self.queries {
            for id in query.reads.iter().chain(&query.changed).chain(&query.added) {
                note(&mut reads, components.info(*id).short_name());
            }
            for id in &query.writes {
                note(&mut writes, components.info(*id).short_name());
            }
        }
        for resource in &self.resource_reads {
            note(&mut reads, resource.name.clone());
        }
        for resource in &self.resource_writes {
            note(&mut writes, resource.name.clone());
        }
        (reads, writes)
    }

    fn describe(&self, components: &Components) -> String {
        let (reads, writes) = self.names(components);
        let mut words: Vec<String> = reads.iter().map(|name| format!("reads {name}")).collect();
        words.extend(writes.iter().map(|name| format!("writes {name}")));
        if self.commands {
            words.push("records commands".to_owned());
        }
        words.join(", ")
    }
}

/// Keeps [`SystemParam`] to this crate's parameters. Its `fetch` gets the world during a run, and one
/// written elsewhere could read through that past the checks a schedule's build makes.
pub(crate) mod sealed {
    pub trait Sealed {}
}

/// Something a system's function can ask for.
pub trait SystemParam: sealed::Sealed {
    /// What this parameter keeps between runs.
    type State: Send + 'static;
    /// The parameter as a system receives it.
    type Item<'w, 's>;

    /// Registers what this parameter touches, when the schedule builds.
    fn init(world: &mut World, access: &mut SystemAccess) -> Self::State;

    /// Makes the parameter for one run, with that run's ticks.
    fn fetch<'w, 's>(
        world: &'w World,
        state: &'s mut Self::State,
        ticks: RunTicks,
    ) -> Self::Item<'w, 's>;

    /// Adds any command buffer this parameter holds.
    fn buffers<'a>(_: &'a mut Self::State, _: &mut Vec<&'a mut CommandBuffer>) {}

    /// Adds what this parameter visited, for the profiler.
    fn visited(_: &Self::State, _: &mut Vec<(Vec<ComponentId>, u64, u64)>) {}

    /// Clears what [`SystemParam::visited`] reports.
    fn reset_visited(_: &mut Self::State) {}

    /// Hands what this parameter held back to the world, at a sync point: a sender's messages.
    fn flush(_: &mut Self::State, _: &mut World) {}

    /// Unregisters anything this parameter registered with the world: a reader.
    fn release(_: &mut Self::State, _: &mut World) {}
}

/// A parameter's type as a system receives it.
pub type ItemOf<'w, 's, P> = <P as SystemParam>::Item<'w, 's>;

/// Reads a resource.
#[derive(Debug)]
pub struct Res<'w, T> {
    value: &'w T,
    changed: bool,
}

impl<T> Res<'_, T> {
    /// Whether it changed since this system last ran: set, or taken to change.
    pub fn is_changed(&self) -> bool {
        self.changed
    }
}

impl<T> Deref for Res<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        self.value
    }
}

/// Changes a resource. Taking it is a change.
#[derive(Debug)]
pub struct ResMut<'w, T> {
    value: &'w mut T,
    changed: bool,
}

impl<T> ResMut<'_, T> {
    /// Whether something else changed it since this system last ran.
    pub fn is_changed(&self) -> bool {
        self.changed
    }
}

impl<T> Deref for ResMut<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for ResMut<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        self.value
    }
}

fn removed_resource<T>() -> ! {
    panic!(
        "the resource `{}` was removed after the schedule was built",
        short_name(std::any::type_name::<T>())
    )
}

impl<T> sealed::Sealed for Res<'_, T> {}
impl<T> sealed::Sealed for ResMut<'_, T> {}
impl<T> sealed::Sealed for MessageWriter<'_, T> {}
impl<T> sealed::Sealed for MessageReader<'_, T> {}
impl<T> sealed::Sealed for Removed<'_, T> {}
impl sealed::Sealed for Despawned<'_> {}

impl<T: Send + Sync + 'static> SystemParam for MessageWriter<'_, T> {
    type State = Vec<T>;
    type Item<'w, 's> = MessageWriter<'s, T>;

    fn init(_: &mut World, access: &mut SystemAccess) -> Vec<T> {
        access.messages = true;
        Vec::new()
    }

    #[inline]
    fn fetch<'s>(_: &World, state: &'s mut Vec<T>, _: RunTicks) -> MessageWriter<'s, T> {
        MessageWriter { buffer: state }
    }

    fn flush(state: &mut Vec<T>, world: &mut World) {
        for message in state.drain(..) {
            world.send_message(message);
        }
    }
}

impl<T: Send + Sync + 'static> SystemParam for MessageReader<'_, T> {
    type State = ReaderId;
    type Item<'w, 's> = MessageReader<'w, T>;

    fn init(world: &mut World, _: &mut SystemAccess) -> ReaderId {
        world.add_message_reader::<T>()
    }

    #[inline]
    fn fetch<'w>(world: &'w World, state: &mut ReaderId, _: RunTicks) -> MessageReader<'w, T> {
        MessageReader {
            queue: world.messages.queue::<T>(),
            slot: state.slot(),
        }
    }

    fn release(state: &mut ReaderId, world: &mut World) {
        world.remove_message_reader(*state);
    }
}

impl<T: Component> SystemParam for Removed<'_, T> {
    type State = (ComponentId, ReaderId);
    type Item<'w, 's> = Removed<'w, T>;

    fn init(world: &mut World, _: &mut SystemAccess) -> (ComponentId, ReaderId) {
        let id = match world.components.register::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        };
        (id, world.messages.add_removal_reader(id))
    }

    #[inline]
    fn fetch<'w>(
        world: &'w World,
        (id, reader): &mut (ComponentId, ReaderId),
        _: RunTicks,
    ) -> Removed<'w, T> {
        Removed {
            queue: world.messages.removed_queue(*id),
            slot: reader.slot(),
            marker: PhantomData,
        }
    }

    fn release((_, reader): &mut (ComponentId, ReaderId), world: &mut World) {
        world.remove_message_reader(*reader);
    }
}

impl SystemParam for Despawned<'_> {
    type State = ReaderId;
    type Item<'w, 's> = Despawned<'w>;

    fn init(world: &mut World, _: &mut SystemAccess) -> ReaderId {
        world.messages.add_despawn_reader()
    }

    #[inline]
    fn fetch<'w>(world: &'w World, state: &mut ReaderId, _: RunTicks) -> Despawned<'w> {
        Despawned {
            queue: world.messages.despawned_queue(),
            slot: state.slot(),
        }
    }

    fn release(state: &mut ReaderId, world: &mut World) {
        world.remove_message_reader(*state);
    }
}
impl sealed::Sealed for Commands<'_> {}
impl<D: QueryData, F: QueryFilter> sealed::Sealed for Query<'_, '_, D, F> {}

impl<T: Send + Sync + 'static> SystemParam for Res<'_, T> {
    type State = ();
    type Item<'w, 's> = Res<'w, T>;

    fn init(_: &mut World, access: &mut SystemAccess) {
        access.resource_reads.push(ResourceUse::of::<T>());
    }

    #[inline]
    fn fetch<'w>(world: &'w World, (): &mut (), ticks: RunTicks) -> Res<'w, T> {
        match world.resources.cell::<T>() {
            Some(cell) => Res {
                value: cell.shared(),
                changed: cell.changed() > ticks.last_run,
            },
            None => removed_resource::<T>(),
        }
    }
}

impl<T: Send + Sync + 'static> SystemParam for ResMut<'_, T> {
    type State = ();
    type Item<'w, 's> = ResMut<'w, T>;

    fn init(_: &mut World, access: &mut SystemAccess) {
        access.resource_writes.push(ResourceUse::of::<T>());
    }

    #[inline]
    fn fetch<'w>(world: &'w World, (): &mut (), ticks: RunTicks) -> ResMut<'w, T> {
        match world.resources.cell::<T>() {
            Some(cell) => ResMut {
                changed: cell.changed() > ticks.last_run,
                value: cell.exclusive(ticks.this_run),
            },
            None => removed_resource::<T>(),
        }
    }
}

impl SystemParam for Commands<'_> {
    type State = CommandsState;
    type Item<'w, 's> = Commands<'s>;

    fn init(_: &mut World, access: &mut SystemAccess) -> CommandsState {
        access.commands = true;
        CommandsState::default()
    }

    #[inline]
    fn fetch<'s>(_: &World, state: &'s mut CommandsState, _: RunTicks) -> Commands<'s> {
        Commands::new(state)
    }

    fn buffers<'a>(state: &'a mut CommandsState, out: &mut Vec<&'a mut CommandBuffer>) {
        state.buffers(out);
    }
}

impl<D, F> SystemParam for Query<'_, '_, D, F>
where
    D: QueryData + 'static,
    F: QueryFilter + 'static,
{
    type State = QueryState<D, F>;
    type Item<'w, 's> = Query<'w, 's, D, F>;

    fn init(world: &mut World, access: &mut SystemAccess) -> QueryState<D, F> {
        let (mut state, aliased) = QueryState::for_system(world);
        state.set_periods(world, access.periods);
        state.set_counting(world.is_profiling());
        access.aliased.extend(aliased);
        access.queries.push(state.plan().clone());
        state
    }

    #[inline]
    fn fetch<'w, 's>(
        world: &'w World,
        state: &'s mut QueryState<D, F>,
        ticks: RunTicks,
    ) -> Query<'w, 's, D, F> {
        Query::new(world, state, ticks)
    }

    fn visited(state: &QueryState<D, F>, out: &mut Vec<(Vec<ComponentId>, u64, u64)>) {
        out.push(state.visited());
    }

    fn reset_visited(state: &mut QueryState<D, F>) {
        state.reset_visited();
    }
}

macro_rules! tuple_params {
    ($($name:ident),*) => {
        impl<$($name: SystemParam),*> sealed::Sealed for ($($name,)*) {}

        #[allow(non_snake_case, clippy::unused_unit)]
        impl<$($name: SystemParam),*> SystemParam for ($($name,)*) {
            type State = ($($name::State,)*);
            type Item<'w, 's> = ($($name::Item<'w, 's>,)*);

            #[allow(unused_variables)]
            fn init(world: &mut World, access: &mut SystemAccess) -> Self::State {
                ($($name::init(world, access),)*)
            }

            #[allow(unused_variables)]
            #[inline]
            fn fetch<'w, 's>(
                world: &'w World,
                state: &'s mut Self::State,
                ticks: RunTicks,
            ) -> Self::Item<'w, 's> {
                let ($($name,)*) = state;
                ($($name::fetch(world, $name, ticks),)*)
            }

            #[allow(unused_variables)]
            fn buffers<'a>(state: &'a mut Self::State, out: &mut Vec<&'a mut CommandBuffer>) {
                let ($($name,)*) = state;
                $($name::buffers($name, out);)*
            }

            #[allow(unused_variables)]
            fn visited(state: &Self::State, out: &mut Vec<(Vec<ComponentId>, u64, u64)>) {
                let ($($name,)*) = state;
                $($name::visited($name, out);)*
            }

            #[allow(unused_variables)]
            fn reset_visited(state: &mut Self::State) {
                let ($($name,)*) = state;
                $($name::reset_visited($name);)*
            }

            #[allow(unused_variables)]
            fn flush(state: &mut Self::State, world: &mut World) {
                let ($($name,)*) = state;
                $($name::flush($name, world);)*
            }

            #[allow(unused_variables)]
            fn release(state: &mut Self::State, world: &mut World) {
                let ($($name,)*) = state;
                $($name::release($name, world);)*
            }
        }

        // The second bound lets a function name its parameters with any lifetimes; the first fixes
        // which parameter types it has. Both are what the plan's plain function needs.
        #[allow(non_snake_case)]
        impl<Out, Func, $($name: SystemParam),*> SystemFn<fn($($name,)*) -> Out> for Func
        where
            Func: Send + 'static,
            for<'a> &'a mut Func: FnMut($($name),*) -> Out + FnMut($(ItemOf<'_, '_, $name>),*) -> Out,
        {
            type Out = Out;
            type Params = ($($name,)*);

            #[inline]
            fn call(&mut self, items: ItemOf<'_, '_, Self::Params>) -> Out {
                #[inline]
                #[allow(clippy::too_many_arguments)]
                fn call_inner<Out, $($name),*>(
                    mut function: impl FnMut($($name),*) -> Out,
                    $($name: $name,)*
                ) -> Out {
                    function($($name),*)
                }
                let ($($name,)*) = items;
                call_inner(self, $($name),*)
            }
        }
    };
}

/// A function a system can be made from. `Marker` is its signature, which keeps these impls apart.
pub trait SystemFn<Marker>: Send + 'static {
    type Out;
    type Params: SystemParam;

    fn call(&mut self, items: ItemOf<'_, '_, Self::Params>) -> Self::Out;
}

tuple_params!();
tuple_params!(A);
tuple_params!(A, B);
tuple_params!(A, B, C);
tuple_params!(A, B, C, D);
tuple_params!(A, B, C, D, E);
tuple_params!(A, B, C, D, E, F);
tuple_params!(A, B, C, D, E, F, G);
tuple_params!(A, B, C, D, E, F, G, H);

/// A system with its function's types erased.
pub(crate) trait System<Out>: Send {
    fn init(&mut self, world: &mut World, periods: Option<[u32; 3]>) -> SystemAccess;

    /// Runs it at `this_run`, which it remembers as its last run.
    fn run(&mut self, world: &World, this_run: u64) -> Out;

    fn buffers<'a>(&'a mut self, out: &mut Vec<&'a mut CommandBuffer>);

    fn visited(&self, out: &mut Vec<(Vec<ComponentId>, u64, u64)>);

    fn reset_visited(&mut self);

    /// Hands a sender's messages to the world, at a sync point.
    fn flush(&mut self, world: &mut World);

    /// Unregisters its readers.
    fn release(&mut self, world: &mut World);
}

struct FunctionSystem<Marker, Func: SystemFn<Marker>> {
    function: Func,
    state: Option<<Func::Params as SystemParam>::State>,
    /// The tick of its last run: changes after it are new to it.
    last_run: u64,
    marker: PhantomData<fn() -> Marker>,
}

impl<Marker: 'static, Func: SystemFn<Marker>> System<Func::Out> for FunctionSystem<Marker, Func> {
    fn init(&mut self, world: &mut World, periods: Option<[u32; 3]>) -> SystemAccess {
        let mut access = SystemAccess {
            periods,
            ..SystemAccess::default()
        };
        // A build again would otherwise leave the last build's readers holding messages forever.
        self.release(world);
        self.state = Some(<Func::Params as SystemParam>::init(world, &mut access));
        access
    }

    fn flush(&mut self, world: &mut World) {
        if let Some(state) = self.state.as_mut() {
            <Func::Params as SystemParam>::flush(state, world);
        }
    }

    fn release(&mut self, world: &mut World) {
        if let Some(mut state) = self.state.take() {
            <Func::Params as SystemParam>::release(&mut state, world);
        }
    }

    #[inline]
    fn run(&mut self, world: &World, this_run: u64) -> Func::Out {
        let state = self
            .state
            .as_mut()
            .expect("a system is built before it runs");
        let ticks = RunTicks {
            last_run: self.last_run,
            this_run,
        };
        self.last_run = this_run;
        let items = <Func::Params as SystemParam>::fetch(world, state, ticks);
        self.function.call(items)
    }

    fn buffers<'a>(&'a mut self, out: &mut Vec<&'a mut CommandBuffer>) {
        if let Some(state) = self.state.as_mut() {
            <Func::Params as SystemParam>::buffers(state, out);
        }
    }

    fn visited(&self, out: &mut Vec<(Vec<ComponentId>, u64, u64)>) {
        if let Some(state) = self.state.as_ref() {
            <Func::Params as SystemParam>::visited(state, out);
        }
    }

    fn reset_visited(&mut self) {
        if let Some(state) = self.state.as_mut() {
            <Func::Params as SystemParam>::reset_visited(state);
        }
    }
}

fn boxed<Marker: 'static, Func: SystemFn<Marker>>(function: Func) -> Box<dyn System<Func::Out>>
where
    Func::Out: 'static,
{
    Box::new(FunctionSystem {
        function,
        state: None,
        last_run: 0,
        marker: PhantomData,
    })
}

/// A system's place in a schedule, with its name, orders, sets and run conditions.
pub struct SystemConfig {
    pub(crate) name: String,
    pub(crate) body: Body,
    pub(crate) place: Place,
}

/// What a schedule does at one entry.
pub(crate) enum Body {
    System(Box<dyn System<()>>),
    Exclusive(Box<dyn FnMut(&mut World) + Send>),
}

/// How an entry relates to the others.
#[derive(Default)]
pub(crate) struct Place {
    pub(crate) before: Vec<String>,
    pub(crate) after: Vec<String>,
    sets: Vec<String>,
    /// Labels it accepts either order against.
    ambiguous_with: Vec<String>,
    /// How often its queries visit each band.
    rates: Option<Rates>,
    pub(crate) conditions: Vec<Box<dyn System<bool>>>,
}

/// Picks out functions in [`IntoSystem`]'s impls.
#[derive(Debug)]
pub struct FunctionMarker;

/// Picks out a system already configured in [`IntoSystem`]'s impls.
#[derive(Debug)]
pub struct ConfigMarker;

/// A function or a configured system, which can be given more configuration.
pub trait IntoSystem<Marker>: Sized {
    fn config(self) -> SystemConfig;

    /// Calls this system by another name. A closure needs one to be ordered against.
    fn named(self, name: &str) -> SystemConfig {
        let mut config = self.config();
        config.name = name.to_owned();
        config
    }

    /// Runs this system after the named system, or every system of the named set.
    fn after(self, label: &str) -> SystemConfig {
        let mut config = self.config();
        config.place.after.push(label.to_owned());
        config
    }

    /// Runs this system before the named system, or every system of the named set.
    fn before(self, label: &str) -> SystemConfig {
        let mut config = self.config();
        config.place.before.push(label.to_owned());
        config
    }

    /// Adds this system to a set, a name others can order against.
    fn in_set(self, set: &str) -> SystemConfig {
        let mut config = self.config();
        config.place.sets.push(set.to_owned());
        config
    }

    /// Accepts either order against the named system, or each system of the named set, though they
    /// fight over data. They still never run at once.
    fn ambiguous_with(self, label: &str) -> SystemConfig {
        let mut config = self.config();
        config.place.ambiguous_with.push(label.to_owned());
        config
    }

    /// Runs this system's chunk visits on each band at these rates, skipping chunks that aren't due. The
    /// system itself still runs every step, and can still reach a row by entity.
    fn tick_rates(self, rates: Rates) -> SystemConfig {
        let mut config = self.config();
        config.place.rates = Some(rates);
        config
    }

    /// Runs this system only when the condition holds, checked each run. Every condition has to hold.
    fn run_if<ConditionMarker>(
        self,
        condition: impl IntoCondition<ConditionMarker>,
    ) -> SystemConfig {
        let mut config = self.config();
        config.place.conditions.push(condition.condition());
        config
    }
}

impl<Marker: 'static, Func: SystemFn<Marker, Out = ()>> IntoSystem<(FunctionMarker, Marker)>
    for Func
{
    fn config(self) -> SystemConfig {
        SystemConfig {
            name: short_name(std::any::type_name::<Func>()),
            body: Body::System(boxed(self)),
            place: Place::default(),
        }
    }
}

impl IntoSystem<ConfigMarker> for SystemConfig {
    fn config(self) -> SystemConfig {
        self
    }
}

/// A function a run condition can be made from: a system returning whether to run.
pub trait IntoCondition<Marker> {
    #[doc(hidden)]
    #[allow(private_interfaces)]
    fn condition(self) -> Box<dyn System<bool>>;
}

impl<Marker: 'static, Func: SystemFn<Marker, Out = bool>> IntoCondition<Marker> for Func {
    #[allow(private_interfaces)]
    fn condition(self) -> Box<dyn System<bool>> {
        boxed(self)
    }
}

struct Entry {
    name: String,
    body: Body,
    place: Place,
    /// Where it was added, which breaks ties in the order.
    added: u32,
    /// What the body and its conditions touch together.
    access: SystemAccess,
    /// Its numbers since the last reset. The visits and name are filled in when a report is made.
    numbers: SystemProfile,
    /// How long its last run on many threads took, if it's had one, for deciding whether its stage is
    /// worth sharing.
    last_took: Option<u64>,
    /// The tick of the run it's in, handed out in built order before it runs.
    this_run: u64,
}

impl Entry {
    /// This entry's numbers for a report, with what its queries visited.
    fn profile(&self, phase: Option<Phase>) -> SystemProfile {
        let mut found = Vec::new();
        if let Body::System(system) = &self.body {
            system.visited(&mut found);
        }
        for condition in &self.place.conditions {
            condition.visited(&mut found);
        }
        let mut numbers = self.numbers.clone();
        numbers.name = self.name.clone();
        numbers.phase = phase;
        for (components, chunks, rows) in found {
            numbers.chunks += chunks;
            numbers.rows += rows;
            numbers.visits.push(ComponentVisit { components, rows });
        }
        numbers
    }

    fn reset_profile(&mut self) {
        self.numbers = SystemProfile::default();
        if let Body::System(system) = &mut self.body {
            system.reset_visited();
        }
        for condition in &mut self.place.conditions {
            condition.reset_visited();
        }
    }
}

/// One thing a built schedule does on one thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Run(u32),
    /// Applies the commands recorded so far.
    Sync,
}

/// One thing a built schedule does on many threads.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    /// Systems between sync points, each after those it has an order with. These never fight over
    /// data, since any two that do have a path between them: a stage holds a run of the order, so a
    /// path between two of its systems stays inside it.
    Systems {
        /// Entries, ascending.
        entries: Vec<u32>,
        /// By place in `entries`.
        successors: Vec<Vec<u32>>,
        waiting: Vec<u32>,
    },
    Exclusive(u32),
    Sync,
}

#[derive(Debug)]
struct Built {
    world: u64,
    steps: Vec<Step>,
    stages: Vec<Stage>,
    sync_points: u32,
    /// Pairs that fight over data but opted out of ordering, in words.
    either_order: Vec<String>,
}

/// Systems in an order, with sync points where they're needed.
///
/// [`Schedule::build`] must succeed before [`Schedule::run`]. Commands apply at sync points and when
/// a run ends. A sync point goes in only ahead of a system ordered after one that records commands,
/// since that order is how a system says it needs the result; what the commands will do can't be
/// known ahead of time.
#[derive(Default)]
pub struct Schedule {
    entries: Vec<Entry>,
    next_added: u32,
    built: Option<Built>,
    /// Time applying commands since the last reset, if the world profiles.
    sync_ns: u64,
}

impl fmt::Debug for Schedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Schedule")
            .field("order", &self.order())
            .field("built", &self.built)
            .finish()
    }
}

/// Adds edges: each of `from` runs before each of `to`.
fn add_edges(edges: &mut [Vec<usize>], incoming: &mut [u32], from: &[usize], to: &[usize]) {
    for a in from {
        for b in to {
            if a != b && !edges[*a].contains(b) {
                edges[*a].push(*b);
                incoming[*b] += 1;
            }
        }
    }
}

impl Schedule {
    pub fn new() -> Schedule {
        Schedule::default()
    }

    fn push(&mut self, name: String, body: Body, place: Place) {
        self.built = None;
        self.entries.push(Entry {
            name,
            body,
            place,
            added: self.next_added,
            access: SystemAccess::default(),
            numbers: SystemProfile::default(),
            last_took: None,
            this_run: 0,
        });
        self.next_added += 1;
    }

    /// Adds a system. It needs a [`Schedule::build`] before the schedule runs again.
    pub fn add<Marker>(&mut self, system: impl IntoSystem<Marker>) {
        let config = system.config();
        self.push(config.name, config.body, config.place);
    }

    /// Removes the system with this name, releasing what it registered, so its code can be unloaded
    /// (`DECISIONS.md`, "ECS tier 1, systems from a dylib, Phase 5 step 3"). It needs a
    /// [`Schedule::build`] before the schedule runs again. False if no system has the name.
    pub fn remove(&mut self, world: &mut World, name: &str) -> bool {
        let Some(at) = self.entries.iter().position(|e| e.name == name) else {
            return false;
        };
        let mut entry = self.entries.remove(at);
        if let Body::System(system) = &mut entry.body {
            system.release(world);
        }
        for condition in &mut entry.place.conditions {
            condition.release(world);
        }
        self.built = None;
        true
    }

    /// Adds a system with the whole world to itself, at a sync point, as agent transactions and editor
    /// tools need (`docs/design/ecs.md`, "Structural changes and commands"). Say `.after` or `.before`
    /// on the result to order it.
    pub fn add_exclusive(
        &mut self,
        name: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> ExclusiveOrder<'_> {
        self.push(
            name.to_owned(),
            Body::Exclusive(Box::new(system)),
            Place::default(),
        );
        ExclusiveOrder {
            place: &mut self.entries.last_mut().expect("just added").place,
        }
    }

    /// Reads every system's access, checks it and works out the order, reporting every problem.
    pub fn build(&mut self, world: &mut World) -> Result<(), Vec<ScheduleError>> {
        self.built = None;
        let mut errors = Vec::new();
        self.check_systems(world, &mut errors);
        let labels = self.labels(&mut errors);
        let order = self.order_systems(&labels, &mut errors);
        let waived = self.waived_pairs(&labels, &mut errors);
        // A bad name leaves orders out, which would report ambiguities that aren't there.
        let names_ok = !errors.iter().any(|error| {
            matches!(
                error,
                ScheduleError::UnknownLabel { .. } | ScheduleError::DuplicateName { .. }
            )
        });
        let mut either_order = Vec::new();
        let mut clashing = Vec::new();
        let mut built = None;
        if let Some((order, edges)) = order
            && names_ok
        {
            let follows = reach(&order, &edges);
            (either_order, clashing) = self.check_ambiguity(world, &follows, &waived, &mut errors);
            built = Some((order, edges, follows));
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let (order, edges, follows) = built.expect("no errors means an order");
        self.finish(world, &order, &edges, &follows, &clashing, either_order);
        Ok(())
    }

    /// The pairs that accepted either order, by index, lower first.
    fn waived_pairs(
        &self,
        labels: &BTreeMap<String, Vec<usize>>,
        errors: &mut Vec<ScheduleError>,
    ) -> BTreeSet<(usize, usize)> {
        let mut waived = BTreeSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            for label in &entry.place.ambiguous_with {
                match labels.get(label) {
                    Some(others) => {
                        for other in others {
                            waived.insert((index.min(*other), index.max(*other)));
                        }
                    }
                    None => errors.push(ScheduleError::UnknownLabel {
                        system: entry.name.clone(),
                        label: label.clone(),
                        known: labels.keys().cloned().collect(),
                    }),
                }
            }
        }
        waived
    }

    /// Reports each pair that fights over data with no order between them, in the order added, and
    /// returns the waived ones in words and by index, which still can't run at once.
    fn check_ambiguity(
        &self,
        world: &World,
        follows: &[Vec<bool>],
        waived: &BTreeSet<(usize, usize)>,
        errors: &mut Vec<ScheduleError>,
    ) -> (Vec<String>, Vec<(usize, usize)>) {
        let mut by_added: Vec<usize> = (0..self.entries.len()).collect();
        by_added.sort_by_key(|i| self.entries[*i].added);
        let mut either_order = Vec::new();
        let mut clashing = Vec::new();
        for (place, a) in by_added.iter().enumerate() {
            for b in &by_added[place + 1..] {
                if follows[*a][*b] || follows[*b][*a] {
                    continue;
                }
                let (first, second) = (&self.entries[*a], &self.entries[*b]);
                let data = first.clashes_with(second, &world.components);
                if data.is_empty() {
                    continue;
                }
                if waived.contains(&((*a).min(*b), (*a).max(*b))) {
                    clashing.push((*a, *b));
                    either_order.push(format!(
                        "either order: {}, {} over {}",
                        first.name,
                        second.name,
                        data.join(", ")
                    ));
                } else {
                    errors.push(ScheduleError::Ambiguity {
                        first: first.name.clone(),
                        second: second.name.clone(),
                        data,
                    });
                }
            }
        }
        (either_order, clashing)
    }

    /// Initializes each system's parameters and checks them.
    fn check_systems(&mut self, world: &mut World, errors: &mut Vec<ScheduleError>) {
        for entry in &mut self.entries {
            let periods = entry.place.rates.map(|rates| {
                periods_of(rates, world.step_hz(), |hz| {
                    errors.push(ScheduleError::BadRate {
                        system: entry.name.clone(),
                        hz,
                        step_hz: world.step_hz(),
                    });
                })
            });
            let mut access = match &mut entry.body {
                Body::System(system) => system.init(world, periods),
                Body::Exclusive(_) => SystemAccess::default(),
            };
            for data in access.conflicts(&world.components) {
                errors.push(ScheduleError::Conflict {
                    system: entry.name.clone(),
                    data,
                });
            }
            for condition in &mut entry.place.conditions {
                let reads = condition.init(world, None);
                for data in reads.conflicts(&world.components) {
                    errors.push(ScheduleError::Conflict {
                        system: entry.name.clone(),
                        data,
                    });
                }
                for data in reads.writes(&world.components) {
                    errors.push(ScheduleError::ConditionWrites {
                        system: entry.name.clone(),
                        data,
                    });
                }
                access.merge(&reads);
            }
            let needed = access.resource_reads.iter().chain(&access.resource_writes);
            let mut reported: Vec<TypeId> = Vec::new();
            for resource in needed {
                if !world.resources.contains(resource.id) && !reported.contains(&resource.id) {
                    reported.push(resource.id);
                    errors.push(ScheduleError::MissingResource {
                        system: entry.name.clone(),
                        resource: resource.name.clone(),
                    });
                }
            }
            entry.access = access;
        }
    }

    /// Each name's entries: one for a system, every member for a set. Sorted, so a message's list of
    /// names comes out the same each time.
    fn labels(&self, errors: &mut Vec<ScheduleError>) -> BTreeMap<String, Vec<usize>> {
        let mut labels: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if labels.insert(entry.name.clone(), vec![index]).is_some() {
                errors.push(ScheduleError::DuplicateName {
                    name: entry.name.clone(),
                });
            }
        }
        let systems = labels.len();
        let names: Vec<String> = labels.keys().cloned().collect();
        for (index, entry) in self.entries.iter().enumerate() {
            for set in &entry.place.sets {
                if names.contains(set) {
                    errors.push(ScheduleError::DuplicateName { name: set.clone() });
                } else {
                    labels.entry(set.clone()).or_default().push(index);
                }
            }
        }
        debug_assert!(labels.len() >= systems);
        labels
    }

    /// A topological order, taking the earliest added of those ready. Returns each entry's edges too.
    fn order_systems(
        &self,
        labels: &BTreeMap<String, Vec<usize>>,
        errors: &mut Vec<ScheduleError>,
    ) -> Option<(Vec<usize>, Vec<Vec<usize>>)> {
        let count = self.entries.len();
        let mut edges = vec![Vec::new(); count];
        let mut incoming = vec![0u32; count];
        for (index, entry) in self.entries.iter().enumerate() {
            let mut resolve = |label: &String| -> Option<&Vec<usize>> {
                let found = labels.get(label);
                if found.is_none() {
                    errors.push(ScheduleError::UnknownLabel {
                        system: entry.name.clone(),
                        label: label.clone(),
                        known: labels.keys().cloned().collect(),
                    });
                }
                found
            };
            for label in &entry.place.after {
                if let Some(others) = resolve(label) {
                    add_edges(&mut edges, &mut incoming, others, &[index]);
                }
            }
            for label in &entry.place.before {
                if let Some(others) = resolve(label) {
                    add_edges(&mut edges, &mut incoming, &[index], others);
                }
            }
        }
        let mut order = Vec::with_capacity(count);
        let mut done = vec![false; count];
        let mut left = incoming.clone();
        while order.len() < count {
            let next = (0..count)
                .filter(|i| !done[*i] && left[*i] == 0)
                .min_by_key(|i| self.entries[*i].added);
            let Some(next) = next else { break };
            done[next] = true;
            order.push(next);
            for to in &edges[next] {
                left[*to] -= 1;
            }
        }
        if order.len() < count {
            errors.push(ScheduleError::Cycle {
                systems: self.in_a_cycle(&edges, &done),
            });
            return None;
        }
        Some((order, edges))
    }

    /// Of the systems left unordered, those in a cycle: the ones downstream of one are dropped, since
    /// each of them has something still waiting only because of the cycle.
    fn in_a_cycle(&self, edges: &[Vec<usize>], done: &[bool]) -> Vec<String> {
        let mut stuck: Vec<bool> = done.iter().map(|d| !d).collect();
        loop {
            let leaf =
                (0..stuck.len()).find(|i| stuck[*i] && !edges[*i].iter().any(|to| stuck[*to]));
            match leaf {
                Some(leaf) => stuck[leaf] = false,
                None => break,
            }
        }
        (0..stuck.len())
            .filter(|i| stuck[*i])
            .map(|i| self.entries[i].name.clone())
            .collect()
    }

    /// Puts the entries in order and works out the sync points.
    fn finish(
        &mut self,
        world: &World,
        order: &[usize],
        edges: &[Vec<usize>],
        follows: &[Vec<bool>],
        clashing: &[(usize, usize)],
        either_order: Vec<String>,
    ) {
        let count = order.len();
        let mut steps = Vec::with_capacity(count);
        let mut sync_points = 0;
        let mut waiting: Vec<usize> = Vec::new();
        for (place, old) in order.iter().enumerate() {
            let entry = &self.entries[*old];
            let exclusive = matches!(entry.body, Body::Exclusive(_));
            let needs = waiting.iter().any(|w| follows[*w][*old]);
            if (exclusive && !waiting.is_empty()) || needs {
                steps.push(Step::Sync);
                sync_points += 1;
                waiting.clear();
            }
            steps.push(Step::Run(place as u32));
            // Messages hand over at a sync point as commands do, so a sender needs one too.
            if entry.access.commands || entry.access.messages {
                waiting.push(*old);
            }
        }
        let exclusive: Vec<bool> = order
            .iter()
            .map(|old| matches!(self.entries[*old].body, Body::Exclusive(_)))
            .collect();
        let stages = stages_of(&steps, &exclusive, order, edges, clashing);
        let mut entries: Vec<Option<Entry>> = std::mem::take(&mut self.entries)
            .into_iter()
            .map(Some)
            .collect();
        self.entries = order
            .iter()
            .map(|old| entries[*old].take().expect("each entry is placed once"))
            .collect();
        self.built = Some(Built {
            world: world.id,
            steps,
            stages,
            sync_points,
            either_order,
        });
    }

    /// Runs every system once, as one fixed step, applying commands at the sync points and at the end.
    /// On many threads, systems with no order between them run at once, and on one they run in the
    /// built order.
    pub fn run(&mut self, world: &mut World) {
        world.deliver_due_signals();
        self.run_without_step(world);
        world.step += 1;
    }

    /// Runs every system once, leaving the step count alone, for [`Phases`] to advance it once a step.
    fn run_without_step(&mut self, world: &mut World) {
        let built = self
            .built
            .as_ref()
            .expect("a schedule needs a `build` after systems are added, before it runs");
        assert!(
            built.world == world.id,
            "this schedule was built for another world, whose component ids differ"
        );
        let Schedule {
            entries,
            built,
            sync_ns,
            ..
        } = self;
        let built = built.as_ref().expect("checked above");
        if world.threads() > 1 {
            run_stages(&built.stages, entries, world, sync_ns);
        } else {
            for step in &built.steps {
                match step {
                    Step::Sync => apply_commands(entries, world, sync_ns),
                    Step::Run(index) => {
                        let entry = &mut entries[*index as usize];
                        entry.this_run = world.next_tick();
                        match entry.body {
                            Body::Exclusive(_) => run_exclusive(entry, world),
                            Body::System(_) => run_system(entry, world),
                        }
                    }
                }
            }
        }
        apply_commands(entries, world, sync_ns);
    }

    /// What this schedule's systems measured, and what the world looks like now.
    pub fn profile(&self, world: &World) -> Profile {
        let systems = self
            .entries
            .iter()
            .map(|entry| entry.profile(None))
            .collect();
        world.gather_profile(systems, self.sync_ns)
    }

    /// Starts a new window: clears this schedule's numbers and the world's window for rates. The world's
    /// lifetime churn counters stay.
    pub fn reset_profile(&mut self, world: &mut World) {
        self.clear_numbers();
        world.reset_profile_base();
    }

    /// Unregisters every reader its systems and conditions registered, so they hold nothing back. It
    /// needs a [`Schedule::build`] before it runs again.
    pub fn release(&mut self, world: &mut World) {
        for entry in &mut self.entries {
            if let Body::System(system) = &mut entry.body {
                system.release(world);
            }
            for condition in &mut entry.place.conditions {
                condition.release(world);
            }
        }
        self.built = None;
        world.messages.trim();
    }

    fn clear_numbers(&mut self) {
        self.sync_ns = 0;
        for entry in &mut self.entries {
            entry.reset_profile();
        }
    }

    /// The system names, in the order they run once built.
    pub fn order(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    /// How many sync points this schedule needs between systems, not counting the end of a run.
    pub fn sync_points(&self) -> u32 {
        self.built.as_ref().map_or(0, |built| built.sync_points)
    }

    /// The built order as JSON, for agents (`DECISIONS.md`, "ECS Phase 4 plan" step 4): `{"built", "steps":
    /// [{"system", "kind", "reads", "writes", "commands", "runs", "last_ns", "total_ns"} | {"sync": true}],
    /// "either_order": [...]}`. `kind` is "system" or "exclusive"; `either_order` lists, in words, pairs
    /// that touch the same data and opted out of an order.
    pub fn graph_json(&self, world: &World) -> String {
        use crate::json::quote;
        let Some(built) = &self.built else {
            return "{\"built\":false,\"steps\":[],\"either_order\":[]}".to_owned();
        };
        let list = |names: &[String]| {
            format!(
                "[{}]",
                names.iter().map(|n| quote(n)).collect::<Vec<_>>().join(",")
            )
        };
        let steps: Vec<String> = built
            .steps
            .iter()
            .map(|step| match step {
                Step::Sync => "{\"sync\":true}".to_owned(),
                Step::Run(index) => {
                    let entry = &self.entries[*index as usize];
                    let (reads, writes) = entry.access.names(&world.components);
                    let kind = match entry.body {
                        Body::System(_) => "system",
                        Body::Exclusive(_) => "exclusive",
                    };
                    let numbers = entry.profile(None);
                    format!(
                        "{{\"system\":{},\"kind\":\"{kind}\",\"reads\":{},\"writes\":{},\"commands\":{},\"runs\":{},\"last_ns\":{},\"total_ns\":{}}}",
                        quote(&entry.name),
                        list(&reads),
                        list(&writes),
                        entry.access.commands,
                        numbers.runs,
                        numbers.last_ns,
                        numbers.total_ns
                    )
                }
            })
            .collect();
        format!(
            "{{\"built\":true,\"steps\":[{}],\"either_order\":{}}}",
            steps.join(","),
            list(&built.either_order)
        )
    }

    /// The built order in words, with each system's access, for an agent to read back.
    pub fn describe(&self, world: &World) -> String {
        let Some(built) = &self.built else {
            return "not built".to_owned();
        };
        let mut lines = Vec::new();
        for step in &built.steps {
            match step {
                Step::Sync => lines.push("sync point".to_owned()),
                Step::Run(index) => {
                    let entry = &self.entries[*index as usize];
                    let access = entry.access.describe(&world.components);
                    let kind = match entry.body {
                        Body::System(_) if access.is_empty() => "touches nothing".to_owned(),
                        Body::System(_) => access,
                        Body::Exclusive(_) => "has the whole world".to_owned(),
                    };
                    let rates = entry.place.rates.map_or(String::new(), |rates| {
                        let [high, medium, low] = rates.as_array();
                        format!(", at {high}, {medium} and {low} Hz")
                    });
                    lines.push(format!("{}: {kind}{rates}", entry.name));
                }
            }
        }
        lines.extend(built.either_order.iter().cloned());
        lines.join("\n")
    }
}

/// Turns rates into steps between ticks, with zero for never, telling `bad` about each that doesn't turn
/// into a whole number of steps.
fn periods_of(rates: Rates, step_hz: u32, mut bad: impl FnMut(u32)) -> [u32; 3] {
    rates.as_array().map(|hz| {
        if hz == 0 {
            return 0;
        }
        if hz > step_hz || !step_hz.is_multiple_of(hz) {
            bad(hz);
            return 0;
        }
        step_hz / hz
    })
}

/// For each entry, which entries run after it, directly or not, by index. `order` is topological.
fn reach(order: &[usize], edges: &[Vec<usize>]) -> Vec<Vec<bool>> {
    let count = order.len();
    let mut follows = vec![vec![false; count]; count];
    for from in order.iter().rev() {
        for to in &edges[*from] {
            let below = follows[*to].clone();
            let row = &mut follows[*from];
            row[*to] = true;
            for (cell, reached) in row.iter_mut().zip(below) {
                *cell |= reached;
            }
        }
    }
    follows
}

impl Entry {
    /// The data this entry would fight over with another, were they unordered.
    fn clashes_with(&self, other: &Entry, components: &Components) -> Vec<String> {
        let exclusive = |entry: &Entry| matches!(entry.body, Body::Exclusive(_));
        // An exclusive system's parameters don't say what it does, so it takes on anything that
        // touches the world, and any other exclusive system.
        let whole_world = (exclusive(self)
            && (exclusive(other) || other.access.touches_anything()))
            || (exclusive(other) && self.access.touches_anything());
        if whole_world {
            return vec!["the whole world".to_owned()];
        }
        self.access.clashes_with(&other.access, components)
    }
}

/// Whether all of an entry's run conditions hold. All of them run, each time.
fn conditions_hold(entry: &mut Entry, world: &World) -> bool {
    let mut proceed = true;
    for condition in &mut entry.place.conditions {
        proceed &= condition.run(world, entry.this_run);
    }
    proceed
}

/// Records a run in an entry's numbers, if the world profiles.
#[inline]
fn note_run(entry: &mut Entry, world_profiles: bool, began: u64, ran: bool) {
    if world_profiles {
        if ran {
            let took = now_ns().saturating_sub(began);
            entry.numbers.runs += 1;
            entry.numbers.last_ns = took;
            entry.numbers.total_ns += took;
            entry.numbers.last_began_ns = began;
            entry.numbers.last_worker = crate::executor::current_worker();
        } else {
            entry.numbers.skipped += 1;
        }
    }
}

/// Runs a system that isn't exclusive, if its conditions hold.
fn run_system(entry: &mut Entry, world: &World) {
    let profiling = world.is_profiling();
    let began = if profiling { now_ns() } else { 0 };
    let ran = conditions_hold(entry, world);
    if ran && let Body::System(system) = &mut entry.body {
        system.run(world, entry.this_run);
    }
    note_run(entry, profiling, began, ran);
}

/// Runs a system, remembering how long it took for deciding whether its stage is worth sharing.
#[inline]
fn run_timed(entry: &mut Entry, world: &World) {
    let began = now_ns();
    run_system(entry, world);
    entry.last_took = Some(now_ns().saturating_sub(began));
}

/// Runs an exclusive system, if its conditions hold.
fn run_exclusive(entry: &mut Entry, world: &mut World) {
    let profiling = world.is_profiling();
    let began = if profiling { now_ns() } else { 0 };
    let ran = conditions_hold(entry, world);
    if ran && let Body::Exclusive(system) = &mut entry.body {
        system(world);
    }
    note_run(entry, profiling, began, ran);
}

/// Runs a schedule's stages across the world's threads.
fn run_stages(stages: &[Stage], entries: &mut [Entry], world: &mut World, sync_ns: &mut u64) {
    for stage in stages {
        match stage {
            Stage::Sync => apply_commands(entries, world, sync_ns),
            Stage::Exclusive(index) => {
                let entry = &mut entries[*index as usize];
                entry.this_run = world.next_tick();
                run_exclusive(entry, world);
            }
            Stage::Systems {
                entries: members,
                successors,
                waiting,
            } => {
                // Ticks go out in built order before any member runs, so they're the same on any
                // thread count, whichever member a thread takes first.
                for member in members {
                    entries[*member as usize].this_run = world.next_tick();
                }
                if let [only] = members.as_slice() {
                    run_system(&mut entries[*only as usize], world);
                    continue;
                }
                // A stage too small to share runs here, in the built order, which can't change a
                // result: its systems don't fight over data, and a pair that opted out has an order.
                let mut worth_sharing = !clock_available();
                let mut total = 0;
                for member in members {
                    match entries[*member as usize].last_took {
                        Some(took) => {
                            total += took;
                            worth_sharing |= took >= WORTH_SHARING_NS;
                        }
                        None => worth_sharing = true,
                    }
                }
                if !worth_sharing && total < STAGE_WORTH_SHARING_NS {
                    for member in members {
                        run_timed(&mut entries[*member as usize], world);
                    }
                    continue;
                }
                // Each cell holds a member's entry, and the graph runs each node once.
                let mut wanted = members.iter().copied().peekable();
                let cells: Vec<TaskCell<&mut Entry>> = entries
                    .iter_mut()
                    .enumerate()
                    .filter(|(index, _)| wanted.next_if_eq(&(*index as u32)).is_some())
                    .map(|(_, entry)| TaskCell::new(entry))
                    .collect();
                let world: &World = world;
                let pool = world
                    .pool()
                    .expect("this runs only with more than one thread");
                pool.run_graph(successors, waiting, &|node| {
                    run_timed(cells[node].exclusive(), world);
                });
            }
        }
    }
}

/// Splits a built order into what can run on many threads: runs of systems between sync points and
/// exclusive systems, each with the orders inside it, plus an order for each pair that accepted either
/// order but clashes, in the order they were built, so those two can't run at once.
fn stages_of(
    steps: &[Step],
    exclusive: &[bool],
    order: &[usize],
    edges: &[Vec<usize>],
    clashing: &[(usize, usize)],
) -> Vec<Stage> {
    let mut stages = Vec::new();
    let mut run: Vec<u32> = Vec::new();
    let flush = |run: &mut Vec<u32>, stages: &mut Vec<Stage>| {
        if run.is_empty() {
            return;
        }
        let members = std::mem::take(run);
        let mut successors = vec![Vec::new(); members.len()];
        let mut waiting = vec![0u32; members.len()];
        for (from, a) in members.iter().enumerate() {
            let old_a = order[*a as usize];
            for (to, b) in members.iter().enumerate().skip(from + 1) {
                let old_b = order[*b as usize];
                let ordered = edges[old_a].contains(&old_b)
                    || clashing.contains(&(old_a, old_b))
                    || clashing.contains(&(old_b, old_a));
                if ordered {
                    successors[from].push(to as u32);
                    waiting[to] += 1;
                }
            }
        }
        stages.push(Stage::Systems {
            entries: members,
            successors,
            waiting,
        });
    };
    for step in steps {
        match step {
            Step::Sync => {
                flush(&mut run, &mut stages);
                stages.push(Stage::Sync);
            }
            Step::Run(index) if exclusive[*index as usize] => {
                flush(&mut run, &mut stages);
                stages.push(Stage::Exclusive(*index));
            }
            Step::Run(index) => run.push(*index),
        }
    }
    flush(&mut run, &mut stages);
    stages
}

/// Applies every command recorded so far, in system order, as one batch.
fn apply_commands(entries: &mut [Entry], world: &mut World, sync_ns: &mut u64) {
    let profiling = world.is_profiling();
    let began = if profiling { now_ns() } else { 0 };
    let mut buffers: Vec<&mut CommandBuffer> = Vec::new();
    let mut groups = Vec::new();
    // Each recording system's name, by entry, for a refused command's message.
    let mut names: Vec<Option<String>> = Vec::new();
    for (index, entry) in entries.iter_mut().enumerate() {
        let Entry {
            name,
            access,
            body,
            numbers,
            ..
        } = entry;
        if access.commands
            && let Body::System(system) = body
        {
            let before = buffers.len();
            system.buffers(&mut buffers);
            groups.resize(buffers.len(), index as u32);
            if buffers[before..].iter().any(|buffer| !buffer.is_empty()) {
                names.resize(index + 1, None);
                names[index] = Some(name.clone());
            }
            if profiling {
                numbers.commands += buffers[before..]
                    .iter()
                    .map(|buffer| buffer.len() as u64)
                    .sum::<u64>();
            }
        }
    }
    let mut kept = groups.iter();
    let mut groups_kept = Vec::new();
    buffers.retain(|buffer| {
        let group = *kept.next().expect("one group per buffer");
        if buffer.is_empty() {
            return false;
        }
        groups_kept.push(group);
        true
    });
    if !buffers.is_empty() {
        world.recorder_names = names;
        world.apply_groups(&mut buffers, Some(&groups_kept));
    }
    world.recorder_names.clear();
    flush_messages(entries, world);
    if profiling {
        *sync_ns += now_ns().saturating_sub(began);
    }
}

/// Hands every sender's messages to the world in built order, and drops what every reader has read.
fn flush_messages(entries: &mut [Entry], world: &mut World) {
    for entry in entries.iter_mut() {
        if entry.access.messages
            && let Body::System(system) = &mut entry.body
        {
            system.flush(world);
        }
    }
    world.messages.trim();
}

/// An exclusive system's order, while it's being set.
#[derive(Debug)]
pub struct ExclusiveOrder<'a> {
    place: &'a mut Place,
}

impl fmt::Debug for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Place")
            .field("before", &self.before)
            .field("after", &self.after)
            .field("sets", &self.sets)
            .finish_non_exhaustive()
    }
}

impl ExclusiveOrder<'_> {
    /// Runs it after the named system, or every system of the named set.
    pub fn after(self, label: &str) -> Self {
        self.place.after.push(label.to_owned());
        self
    }

    /// Runs it before the named system, or every system of the named set.
    pub fn before(self, label: &str) -> Self {
        self.place.before.push(label.to_owned());
        self
    }

    /// Adds it to a set, a name others can order against.
    pub fn in_set(self, set: &str) -> Self {
        self.place.sets.push(set.to_owned());
        self
    }

    /// Accepts either order against the named system, or each system of the named set.
    pub fn ambiguous_with(self, label: &str) -> Self {
        self.place.ambiguous_with.push(label.to_owned());
        self
    }
}

/// When a group of systems runs, tying them to the engine's subsystems (`docs/design/ecs.md`,
/// "Scheduling and parallelism"). The six are fixed, and a game uses sets inside one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    Input,
    PrePhysics,
    Physics,
    PostPhysics,
    Presentation,
    FrameEnd,
}

impl Phase {
    /// What each fixed step runs, in order.
    pub const STEP: [Phase; 4] = [
        Phase::Input,
        Phase::PrePhysics,
        Phase::Physics,
        Phase::PostPhysics,
    ];

    /// What each frame runs, in order.
    pub const FRAME: [Phase; 2] = [Phase::Presentation, Phase::FrameEnd];

    /// All six, in order.
    pub const ALL: [Phase; 6] = [
        Phase::Input,
        Phase::PrePhysics,
        Phase::Physics,
        Phase::PostPhysics,
        Phase::Presentation,
        Phase::FrameEnd,
    ];
}

impl fmt::Display for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Phase::Input => "input",
            Phase::PrePhysics => "pre-physics",
            Phase::Physics => "physics",
            Phase::PostPhysics => "post-physics",
            Phase::Presentation => "presentation",
            Phase::FrameEnd => "frame end",
        })
    }
}

/// A problem with one phase's schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseError {
    pub phase: Phase,
    pub error: ScheduleError,
}

impl fmt::Display for PhaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "in the {} phase: {}", self.phase, self.error)
    }
}

impl std::error::Error for PhaseError {}

/// One schedule per phase. A game's `step` calls [`Phases::run_step`] and each frame calls
/// [`Phases::run_frame`], so the host's fixed-step loop stays the only clock (`DECISIONS.md`, "ECS
/// phases"). Each phase has its own graph: phases already order systems across them, so there's no
/// ambiguity between phases, an order can't name a system in another, and commands apply by the end
/// of the phase that recorded them.
#[derive(Debug, Default)]
pub struct Phases {
    schedules: [Schedule; 6],
    /// Systems named for traits to list, each added to its phase the first build a loaded trait
    /// lists it (`DECISIONS.md`, "ECS templates, step 10").
    named: Vec<NamedSystem>,
}

/// A system named for traits: its name, its phase, and its configuration until it's added.
struct NamedSystem {
    name: String,
    phase: Phase,
    config: Option<SystemConfig>,
}

impl fmt::Debug for NamedSystem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NamedSystem")
            .field("name", &self.name)
            .field("phase", &self.phase)
            .field("added", &self.config.is_none())
            .finish()
    }
}

impl Phases {
    pub fn new() -> Phases {
        Phases::default()
    }

    /// Adds a system to a phase. It needs a [`Phases::build`] before they run again.
    pub fn add<Marker>(&mut self, phase: Phase, system: impl IntoSystem<Marker>) {
        self.schedules[phase as usize].add(system);
    }

    /// Adds an exclusive system to a phase. See [`Schedule::add_exclusive`].
    pub fn add_exclusive(
        &mut self,
        phase: Phase,
        name: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> ExclusiveOrder<'_> {
        self.schedules[phase as usize].add_exclusive(name, system)
    }

    /// Names a system with its phase, for traits' JSON to list. It's added to the phase the first time
    /// [`Phases::build`] finds a loaded trait listing it, once, however many list it; until then it
    /// doesn't run. It keeps this name, so orders can name it.
    pub fn name_system<Marker>(
        &mut self,
        name: &str,
        phase: Phase,
        system: impl IntoSystem<Marker>,
    ) {
        self.named.push(NamedSystem {
            name: name.to_owned(),
            phase,
            config: Some(system.named(name)),
        });
    }

    /// Adds every named system a loaded trait lists and that isn't added yet, and reports each
    /// listed name nothing named.
    fn add_trait_systems(&mut self, world: &World, errors: &mut Vec<PhaseError>) {
        for (trait_name, system) in world.templates.listed_systems() {
            let mut found = false;
            for named in self.named.iter_mut().filter(|n| n.name == system) {
                found = true;
                if let Some(config) = named.config.take() {
                    self.schedules[named.phase as usize].add(config);
                }
            }
            if !found {
                let mut known: Vec<String> = self.named.iter().map(|n| n.name.clone()).collect();
                known.sort();
                known.dedup();
                errors.push(PhaseError {
                    phase: Phase::Input,
                    error: ScheduleError::UnknownTraitSystem {
                        trait_name: trait_name.to_owned(),
                        system: system.to_owned(),
                        known,
                    },
                });
            }
        }
    }

    /// Builds every phase, reporting every problem in all of them. Named systems a loaded trait lists
    /// are added first.
    pub fn build(&mut self, world: &mut World) -> Result<(), Vec<PhaseError>> {
        let mut errors = Vec::new();
        self.add_trait_systems(world, &mut errors);
        for phase in Phase::ALL {
            if let Err(found) = self.schedules[phase as usize].build(world) {
                errors.extend(found.into_iter().map(|error| PhaseError { phase, error }));
            }
        }
        for phase in Phase::FRAME {
            let schedule = &mut self.schedules[phase as usize];
            for entry in &schedule.entries {
                if entry.place.rates.is_some() {
                    errors.push(PhaseError {
                        phase,
                        error: ScheduleError::RatesInFramePhase {
                            system: entry.name.clone(),
                        },
                    });
                    schedule.built = None;
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Runs one fixed step: input, pre-physics, physics, post-physics.
    pub fn run_step(&mut self, world: &mut World) {
        // Signals due this step arrive before its input phase.
        world.deliver_due_signals();
        for phase in Phase::STEP {
            self.schedules[phase as usize].run_without_step(world);
        }
        world.step += 1;
    }

    /// Runs one frame's phases: presentation, frame end.
    pub fn run_frame(&mut self, world: &mut World) {
        for phase in Phase::FRAME {
            self.schedules[phase as usize].run_without_step(world);
        }
    }

    /// One phase's schedule, to read.
    pub fn schedule(&self, phase: Phase) -> &Schedule {
        &self.schedules[phase as usize]
    }

    /// What every phase's systems measured, and what the world looks like now.
    pub fn profile(&self, world: &World) -> Profile {
        let mut systems = Vec::new();
        let mut sync_ns = 0;
        for phase in Phase::ALL {
            let schedule = &self.schedules[phase as usize];
            systems.extend(
                schedule
                    .entries
                    .iter()
                    .map(|entry| entry.profile(Some(phase))),
            );
            sync_ns += schedule.sync_ns;
        }
        world.gather_profile(systems, sync_ns)
    }

    /// Starts a new window: clears every phase's numbers and the world's window for rates.
    pub fn reset_profile(&mut self, world: &mut World) {
        for schedule in &mut self.schedules {
            schedule.clear_numbers();
        }
        world.reset_profile_base();
    }

    /// Removes every system with this name from every phase, as [`Schedule::remove`] does; how many it
    /// removed. It needs a [`Phases::build`] before they run again.
    pub fn remove(&mut self, world: &mut World, name: &str) -> usize {
        let mut removed = 0;
        for schedule in &mut self.schedules {
            while schedule.remove(world, name) {
                removed += 1;
            }
        }
        removed
    }

    /// Unregisters every reader in every phase, as [`Schedule::release`] does.
    pub fn release(&mut self, world: &mut World) {
        for schedule in &mut self.schedules {
            schedule.release(world);
        }
    }

    /// Every phase's built order as JSON, for agents: `{"phases": [{"phase", ...Schedule::graph_json}]}`.
    pub fn graph_json(&self, world: &World) -> String {
        let phases: Vec<String> = Phase::ALL
            .iter()
            .map(|phase| {
                let graph = self.schedules[*phase as usize].graph_json(world);
                format!("{{\"phase\":\"{phase}\",{}", &graph[1..])
            })
            .collect();
        format!("{{\"phases\":[{}]}}", phases.join(","))
    }

    /// Every phase's built order in words, for an agent to read back.
    pub fn describe(&self, world: &World) -> String {
        Phase::ALL
            .iter()
            .map(|phase| {
                let schedule = &self.schedules[*phase as usize];
                format!("{phase}:\n{}", schedule.describe(world))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
