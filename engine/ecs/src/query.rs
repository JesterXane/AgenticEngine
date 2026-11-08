//! Typed queries (`docs/design/ecs.md`, "Queries and iteration"; `DECISIONS.md`, "ECS Phase 1 plan").
//!
//! A [`QueryState`] keeps the list of archetypes it matches, testing each new archetype once. It is
//! checked for aliasing when it's built (`DECISIONS.md`, "ECS aliasing checks"). Its terms are in
//! [`crate::storage`]: `&T`, `&mut T`, `Option<term>`, `Entity`, [`Has`], and the filters [`With`],
//! [`Without`], [`Disabled`], [`ChunkRef`], [`ChunkMut`], [`Changed`] and [`Added`]. A row whose
//! enableable component is off counts as not having it. A [`Query`] is one of these as a system's
//! parameter. A query keeps the tick of its last run, so `Changed` and `Added` pass what's new to it.
//! Outside a schedule each visit is a run of its own.

use crate::archetype::{Archetype, GroupKey};
use crate::bundle::PerChunk;
use crate::commands::{CommandBuffer, Commands};
use crate::component::{ChunkComponent, Component, ComponentId, Components, SharedComponent};
use crate::entity::Entity;
use crate::lod::Band;
use crate::profile::{WORTH_SHARING_NS, clock_available, now_ns};
use crate::relation::{PairTerm, Relation};
use crate::shared::{SharedRef, SharedStores};
use crate::signal::Asleep;
use crate::storage::{
    Chunk, ChunkLayout, ChunkRows, RunTicks, Stores, Terms, Ticks, chunk_may_pass, one_row,
    rows_for_query,
};
use crate::world::World;
use std::any::TypeId;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

pub use crate::bundle::{ConstShared, Shared};
pub use crate::storage::{
    Added, Changed, ChunkMut, ChunkRef, Disabled, Has, QueryData, QueryFilter, ReadOnlyQueryData,
    With, Without,
};

/// What a query means, independent of how it was written: a typed query and a query's text with the
/// same terms make equal plans (`docs/design/ecs.md`, G7). Each list is sorted, with no repeats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryPlan {
    pub(crate) reads: Vec<ComponentId>,
    pub(crate) writes: Vec<ComponentId>,
    /// An archetype must have these.
    pub(crate) required: Vec<ComponentId>,
    /// An archetype must not have these.
    pub(crate) excluded: Vec<ComponentId>,
    /// A row must have these, on: they are sparse or enableable, so an archetype can't say.
    pub(crate) row_on: Vec<ComponentId>,
    /// A row must lack these, or have them off.
    pub(crate) row_off: Vec<ComponentId>,
    /// A row must have these, off.
    pub(crate) row_disabled: Vec<ComponentId>,
    /// A row must have changed these since the visitor last ran.
    pub(crate) changed: Vec<ComponentId>,
    /// A row must have gained these since the visitor last ran.
    pub(crate) added: Vec<ComponentId>,
    /// A row must have a pair matching each of these.
    pub(crate) pairs: Vec<PairTerm>,
    /// A row must have no pair matching any of these.
    pub(crate) no_pairs: Vec<PairTerm>,
    /// Reads, also in `reads`, that reach rows outside the matched archetypes, such as `Up`'s
    /// ancestors.
    pub(crate) reads_beyond: Vec<ComponentId>,
    /// A row must have these on, owned or inherited from a prefab.
    pub(crate) row_inherit: Vec<ComponentId>,
    /// A row must have none of these on, owned or inherited.
    pub(crate) row_no_inherit: Vec<ComponentId>,
}

impl QueryPlan {
    /// The components this plan reads, for a scheduler to compare.
    pub fn reads(&self) -> &[ComponentId] {
        &self.reads
    }

    /// The components this plan writes, for a scheduler to compare.
    pub fn writes(&self) -> &[ComponentId] {
        &self.writes
    }

    pub(crate) fn from_terms(terms: Terms) -> QueryPlan {
        let mut plan = QueryPlan {
            reads: terms.reads,
            writes: terms.writes,
            required: terms.required,
            excluded: terms.excluded,
            row_on: terms.row_on,
            row_off: terms.row_off,
            row_disabled: terms.row_disabled,
            changed: terms.changed,
            added: terms.added,
            pairs: terms.pairs,
            no_pairs: terms.no_pairs,
            reads_beyond: terms.reads_beyond,
            row_inherit: terms.row_inherit,
            row_no_inherit: terms.row_no_inherit,
        };
        plan.canonicalize();
        plan
    }

    /// Sorts each list and drops repeats, so equal meaning gives equal plans. Call after the aliasing
    /// check, which needs to see repeats.
    pub(crate) fn canonicalize(&mut self) {
        for list in [
            &mut self.reads,
            &mut self.writes,
            &mut self.required,
            &mut self.excluded,
            &mut self.row_on,
            &mut self.row_off,
            &mut self.row_disabled,
            &mut self.changed,
            &mut self.added,
            &mut self.reads_beyond,
            &mut self.row_inherit,
            &mut self.row_no_inherit,
        ] {
            list.sort_unstable();
            list.dedup();
        }
        for list in [&mut self.pairs, &mut self.no_pairs] {
            list.sort_unstable();
            list.dedup();
        }
    }

    /// The first component written along with another use of it, if there is one.
    pub(crate) fn check_writes(&self) -> Result<(), ComponentId> {
        for (i, id) in self.writes.iter().enumerate() {
            if self.writes[..i].contains(id) || self.reads.contains(id) {
                return Err(*id);
            }
        }
        Ok(())
    }

    /// The first component no row could satisfy these terms for, if there is one.
    pub(crate) fn check_satisfiable(&self) -> Result<(), ComponentId> {
        let conflict =
            |a: &[ComponentId], b: &[ComponentId]| a.iter().find(|id| b.contains(id)).copied();
        let found = conflict(&self.required, &self.excluded)
            .or(conflict(&self.row_on, &self.row_off))
            .or(conflict(&self.row_on, &self.row_disabled))
            .or(conflict(&self.row_inherit, &self.row_no_inherit));
        found.map_or(Ok(()), Err)
    }

    /// Whether any term names this component.
    pub(crate) fn mentions(&self, id: ComponentId) -> bool {
        [
            &self.reads,
            &self.writes,
            &self.required,
            &self.excluded,
            &self.row_on,
            &self.row_off,
            &self.row_disabled,
            &self.changed,
            &self.added,
            &self.row_inherit,
            &self.row_no_inherit,
        ]
        .iter()
        .any(|list| list.contains(&id))
    }

    /// `Prefab`'s id, if a query with this plan skips prefabs: `Prefab` is registered and no term names
    /// it (`DECISIONS.md`, "ECS IsA prefabs, step 10").
    pub(crate) fn skips_prefab(&self, components: &Components) -> Option<ComponentId> {
        components
            .id_of(TypeId::of::<crate::relation::Prefab>())
            .filter(|id| !self.mentions(*id))
    }

    /// `Asleep`'s id, if a query with this plan skips sleepers: `Asleep` is registered and no term names
    /// it (`DECISIONS.md`, "ECS signals and sleep, step 6").
    pub(crate) fn skips_asleep(&self, components: &Components) -> Option<ComponentId> {
        components
            .id_of(TypeId::of::<Asleep>())
            .filter(|id| !self.mentions(*id))
    }

    /// Whether an archetype can hold rows of this query.
    pub(crate) fn matches(&self, archetype: &Archetype) -> bool {
        self.required.iter().all(|id| archetype.has(*id))
            && !self.excluded.iter().any(|id| archetype.has(*id))
    }

    /// Whether one row qualifies, with the types erased, for a query's text, counting changes and
    /// additions after `since`.
    pub(crate) fn row_passes(
        &self,
        world: &World,
        chunk: &Chunk,
        layout: &ChunkLayout,
        row: u32,
        entity: Entity,
        since: u64,
    ) -> bool {
        let present = |id: &ComponentId| {
            let info = world.components.info(*id);
            if info.sparse {
                return world.sparse.contains_erased(info.type_id, entity);
            }
            match layout.enable_of(*id) {
                Some(mask) => chunk.is_enabled(layout, mask, row),
                None => layout.column_of(*id).is_some(),
            }
        };
        // A row's ticks: its own if it has them, else its chunk's.
        let ticks = |id: &ComponentId| -> Option<Ticks> {
            let info = world.components.info(*id);
            if info.sparse {
                return world.sparse.ticks_erased(info.type_id, entity);
            }
            match layout.tracked_of(*id) {
                Some(tracked) => Some(chunk.row_ticks(layout, tracked, row)),
                None => layout.tick_of(*id).map(|index| chunk.ticks(layout, index)),
            }
        };
        self.row_on.iter().all(present)
            && !self.row_off.iter().any(present)
            && !self.row_disabled.iter().any(present)
            && self
                .changed
                .iter()
                .all(|id| ticks(id).is_some_and(|t| t.changed > since))
            && self
                .added
                .iter()
                .all(|id| ticks(id).is_some_and(|t| t.added > since))
            && self.pairs_pass(world, entity)
            && self
                .row_inherit
                .iter()
                .all(|id| world.has_on_erased(*id, entity))
            && !self
                .row_no_inherit
                .iter()
                .any(|id| world.has_on_erased(*id, entity))
    }

    /// Whether an entity's pairs satisfy this plan's pair terms.
    pub(crate) fn pairs_pass(&self, world: &World, entity: Entity) -> bool {
        let relations = &world.components.relations;
        self.pairs
            .iter()
            .all(|term| relations.matches(*term, entity))
            && !self
                .no_pairs
                .iter()
                .any(|term| relations.matches(*term, entity))
    }

    /// The plan in words, for an agent to read back.
    pub fn describe(&self, components: &Components) -> String {
        let mut text = Vec::new();
        let relations = &components.relations;
        let pair = |term: &PairTerm| {
            let relation = term
                .relation
                .map_or("*".to_owned(), |id| relations.name(id));
            let target = term.target.map_or("*".to_owned(), |e| e.to_string());
            format!("({relation}, {target})")
        };
        for term in &self.pairs {
            text.push(format!("needs pair {}", pair(term)));
        }
        for term in &self.no_pairs {
            text.push(format!("needs no pair {}", pair(term)));
        }
        for (word, list) in [
            ("reads", &self.reads),
            ("writes", &self.writes),
            ("requires", &self.required),
            ("excludes", &self.excluded),
            ("needs on", &self.row_on),
            ("needs absent or off", &self.row_off),
            ("needs off", &self.row_disabled),
            ("needs changed", &self.changed),
            ("needs added", &self.added),
            ("needs on, owned or inherited,", &self.row_inherit),
            ("needs none on, owned or inherited,", &self.row_no_inherit),
        ] {
            for id in list {
                text.push(format!("{word} {}", components.info(*id).short_name()));
            }
        }
        text.join(", ")
    }
}

/// One archetype a query matches, with its terms' places in it.
struct Matched<D: QueryData, F: QueryFilter> {
    archetype: u32,
    data: D::Cached,
    filter: F::Cached,
    /// `Asleep`'s enable mask here, if this query skips sleepers and the archetype can have them.
    asleep: Option<u32>,
}

/// A query's plan: the terms, and the archetypes that match so far.
pub struct QueryState<D: QueryData, F: QueryFilter = ()> {
    world: u64,
    data_ids: D::Ids,
    filter_ids: F::Ids,
    plan: QueryPlan,
    matched: Vec<Matched<D, F>>,
    /// Per tested archetype, its place in `matched`, or `NOT_MATCHED`.
    by_archetype: Vec<u32>,
    /// A parallel visit's chunks, by place in `matched`, chunk number and elapsed steps, kept to reuse
    /// its memory.
    chunk_list: Vec<(u32, u32, u32)>,
    /// Steps between ticks for High, Medium and Low, with zero for never, if its system has rates.
    periods: Option<[u32; 3]>,
    /// `ConstShared<Band>`'s id, set along with `periods`.
    band_id: Option<ComponentId>,
    /// What a whole parallel visit last cost in thread time, if it's had one, for deciding whether the
    /// next is worth sharing.
    last_visit_cost: Option<u64>,
    /// The ticks of the run visiting now, and the tick of the last one.
    ticks: RunTicks,
    last_run: u64,
    /// Whether this query counts what it visits, for the profiler.
    counting: bool,
    chunks_visited: AtomicU64,
    rows_visited: AtomicU64,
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

/// How many tasks a parallel visit splits into per worker, at most.
const TASKS_PER_THREAD: usize = 8;

/// In [`QueryState::by_archetype`], an archetype this query doesn't match.
const NOT_MATCHED: u32 = u32::MAX;

/// The first component the terms write and also read or write again.
fn aliased_in(terms: &Terms) -> Option<ComponentId> {
    terms
        .writes
        .iter()
        .enumerate()
        .find(|(i, id)| terms.writes[..*i].contains(id) || terms.reads.contains(id))
        .map(|(_, id)| *id)
}

impl<D: QueryData, F: QueryFilter> QueryState<D, F> {
    /// Builds a query, registering its components. Panics if its terms alias, naming the component.
    pub fn new(world: &mut World) -> Self {
        let (state, aliased) = Self::for_system(world);
        if let Some(id) = aliased {
            panic!(
                "a query names `{}` for writing along with another use of it, which would alias it",
                world.components.info(id).name
            );
        }
        state
    }

    /// Builds a query, and says which component its terms alias, if one. It mustn't be run if so: a
    /// schedule reports this as an error, and never runs a schedule that has one.
    pub(crate) fn for_system(world: &mut World) -> (Self, Option<ComponentId>) {
        let data_ids = D::ids(&mut world.components);
        let filter_ids = F::ids(&mut world.components);
        let mut terms = Terms::default();
        D::declare(data_ids, &mut terms);
        F::declare(filter_ids, &mut terms);
        let aliased = aliased_in(&terms);
        let state = QueryState {
            world: world.id,
            data_ids,
            filter_ids,
            plan: QueryPlan::from_terms(terms),
            matched: Vec::new(),
            by_archetype: Vec::new(),
            chunk_list: Vec::new(),
            periods: None,
            band_id: None,
            last_visit_cost: None,
            ticks: RunTicks::default(),
            last_run: 0,
            counting: false,
            chunks_visited: AtomicU64::new(0),
            rows_visited: AtomicU64::new(0),
            next_archetype: 0,
            tested: 0,
        };
        (state, aliased)
    }

    /// Has this query count what it visits, for the profiler.
    pub(crate) fn set_counting(&mut self, counting: bool) {
        self.counting = counting;
    }

    /// The components this query names, with how many chunks and rows it has visited, for the profiler.
    pub(crate) fn visited(&self) -> (Vec<ComponentId>, u64, u64) {
        let mut components = self.plan.reads.clone();
        components.extend_from_slice(&self.plan.writes);
        (
            components,
            self.chunks_visited.load(Relaxed),
            self.rows_visited.load(Relaxed),
        )
    }

    /// Clears what [`QueryState::visited`] reports.
    pub(crate) fn reset_visited(&mut self) {
        *self.chunks_visited.get_mut() = 0;
        *self.rows_visited.get_mut() = 0;
    }

    /// Counts one chunk's visit, if this query counts.
    #[inline]
    fn count_visit(&self, rows: u32) {
        if self.counting {
            self.chunks_visited.fetch_add(1, Relaxed);
            self.rows_visited.fetch_add(u64::from(rows), Relaxed);
        }
    }

    /// Sets the rates of the system this query belongs to.
    pub(crate) fn set_periods(&mut self, world: &mut World, periods: Option<[u32; 3]>) {
        self.periods = periods;
        self.band_id = periods.map(|_| world.components.register_const_shared::<Band>());
    }

    /// The steps a chunk's visit covers now, or `None` if it isn't due. A chunk with no band, or a query
    /// with no rates, is due every step and covers one.
    #[inline]
    fn due(
        &self,
        world: &World,
        archetype: &Archetype,
        number: u32,
        key: &GroupKey,
    ) -> Option<u32> {
        let (Some(periods), Some(band_id)) = (self.periods, self.band_id) else {
            return Some(1);
        };
        let Some((_, reference)) = key.iter().find(|(component, _)| *component == band_id) else {
            return Some(1);
        };
        let band = *world.const_values.get::<Band>(SharedRef(*reference))?;
        if band == Band::Off {
            return None;
        }
        let period = periods[band as usize];
        if period == 0 {
            return None;
        }
        let place = u64::from(archetype.chunk_place(number));
        (world.step + place)
            .is_multiple_of(u64::from(period))
            .then_some(period)
    }

    /// What this query means, which a query's text with the same terms also compiles to.
    pub fn plan(&self) -> &QueryPlan {
        &self.plan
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
        let asleep = self.plan.skips_asleep(&world.components);
        let prefab = self.plan.skips_prefab(&world.components);
        for index in self.next_archetype..count {
            self.tested += 1;
            let archetype = &world.archetypes[index as usize];
            let has = |id: ComponentId| archetype.has(id);
            if self.plan.matches(archetype) && !prefab.is_some_and(|id| archetype.has(id)) {
                let layout = archetype.layout();
                self.by_archetype.push(self.matched.len() as u32);
                self.matched.push(Matched {
                    archetype: index,
                    data: D::cache(self.data_ids, layout, &has),
                    filter: F::cache(self.filter_ids, layout, &has),
                    asleep: asleep.and_then(|id| layout.enable_of(id)),
                });
            } else {
                self.by_archetype.push(NOT_MATCHED);
            }
        }
        self.next_archetype = count;
    }

    /// Starts a run of this query outside a schedule, with a fresh tick.
    fn begin_run(&mut self, world: &mut World) {
        self.update(world);
        let this_run = world.next_tick();
        self.ticks = RunTicks {
            last_run: self.last_run,
            this_run,
        };
        self.last_run = this_run;
    }

    /// Sets the ticks of a system's run.
    #[inline]
    pub(crate) fn set_ticks(&mut self, ticks: RunTicks) {
        self.ticks = ticks;
        self.last_run = ticks.this_run;
    }

    /// Visits every qualifying row, in archetype, chunk and row order.
    pub fn for_each(&mut self, world: &mut World, visit: impl for<'a> FnMut(D::Row<'a>)) {
        self.begin_run(world);
        self.visit_rows(world, visit);
    }

    /// Visits every qualifying row with each parent before its children through R: roots first, then
    /// by depth, in chunk order within a depth (`DECISIONS.md`, "ECS fragmenting relations, ChildOf and
    /// traversal, step 9").
    pub fn for_each_cascade<R: Relation>(
        &mut self,
        world: &mut World,
        visit: impl for<'a> FnMut(D::Row<'a>),
    ) {
        self.begin_run(world);
        self.visit_cascade::<R>(world, visit);
    }

    /// The cascade visit, for a query whose run has begun.
    pub(crate) fn visit_cascade<R: Relation>(
        &self,
        world: &World,
        mut visit: impl for<'a> FnMut(D::Row<'a>),
    ) {
        let mut order: Vec<(u32, Entity)> = Vec::new();
        self.visit_chunks(world, |chunk| {
            order.extend(chunk.entities().iter().map(|e| (world.depth::<R>(*e), *e)));
        });
        // Stable, so chunk order holds within a depth.
        order.sort_by_key(|(depth, _)| *depth);
        for (_, entity) in order {
            if let Some(row) = self.row_of(world, entity) {
                visit(row);
            }
        }
    }

    /// Visits each non-empty chunk of the matching archetypes, in creation order.
    pub fn for_each_chunk(
        &mut self,
        world: &mut World,
        visit: impl for<'a> FnMut(ChunkView<'a, D, F>),
    ) {
        self.begin_run(world);
        self.visit_chunks(world, visit);
    }

    /// Visits each non-empty chunk of the matching archetypes, across this world's threads. Which
    /// chunk runs when isn't fixed, so a visit mustn't depend on it.
    pub fn par_for_each_chunk(
        &mut self,
        world: &mut World,
        visit: impl for<'a> Fn(ChunkView<'a, D, F>) + Sync,
    ) {
        self.begin_run(world);
        self.visit_chunks_parallel(world, |_, chunk| visit(chunk));
    }

    /// Whether any row of this chunk could pass the filter, by the chunk's ticks.
    #[inline]
    fn may_pass(
        &self,
        world: &World,
        chunk: &Chunk,
        layout: &ChunkLayout,
        matched: &Matched<D, F>,
    ) -> bool {
        chunk_may_pass::<F>(chunk, layout, world.stores(), &matched.filter, self.ticks)
    }

    /// Lists the non-empty chunks, in the order a plain visit reaches them.
    fn list_chunks(&mut self, world: &World) {
        let mut list = std::mem::take(&mut self.chunk_list);
        list.clear();
        for (place, matched) in self.matched.iter().enumerate() {
            let archetype = &world.archetypes[matched.archetype as usize];
            for (number, chunk) in archetype.chunks().iter().enumerate() {
                let number = number as u32;
                if !chunk.is_empty()
                    && self.may_pass(world, chunk, archetype.layout(), matched)
                    && let Some(elapsed) =
                        self.due(world, archetype, number, archetype.chunk_key(number))
                {
                    list.push((place as u32, number, elapsed));
                }
            }
        }
        self.chunk_list = list;
    }

    /// Runs `visit` with each non-empty chunk and its place in the list, across the world's threads.
    /// It holds this query mutably, so no other visit of it overlaps, and each chunk goes to one task,
    /// so the views' rows don't overlap each other. As with `visit_chunks`, its caller holds the world
    /// mutably or runs as a system, whose access a schedule's build checked.
    fn visit_chunks_parallel(
        &mut self,
        world: &World,
        visit: impl for<'a> Fn(usize, ChunkView<'a, D, F>) + Sync,
    ) {
        self.list_chunks(world);
        let this = &*self;
        let count = this.chunk_list.len();
        let visit_one = |place: usize| {
            let (matched, number, elapsed) = this.chunk_list[place];
            let matched = &this.matched[matched as usize];
            let archetype = &world.archetypes[matched.archetype as usize];
            this.count_visit(archetype.chunk(number).len());
            visit(
                place,
                ChunkView {
                    chunk: archetype.chunk(number),
                    layout: archetype.layout(),
                    key: archetype.chunk_key(number),
                    components: &world.components,
                    const_values: &world.const_values,
                    sparse: world.stores(),
                    plan: &this.plan,
                    elapsed,
                    ticks: this.ticks,
                    data: &matched.data,
                    filter: &matched.filter,
                    asleep: matched.asleep,
                },
            );
        };
        // A visit too small to share runs here, in order. A chunk's visit doesn't depend on which others
        // have run, so that can't change a result.
        let small = clock_available()
            && this
                .last_visit_cost
                .is_some_and(|cost| cost < WORTH_SHARING_NS);
        // What the visit costs in thread time, which is what a later visit on one thread would take, and
        // doesn't depend on how many threads shared this one.
        let cost = AtomicU64::new(0);
        match world.pool() {
            Some(pool) if count > 1 && !small => {
                // More tasks than workers, so a slow chunk doesn't hold others up, but not one per
                // chunk, since a chunk can take less time than stealing it (my judgment; step 10
                // measures it).
                let tasks = count.min(pool.threads() * TASKS_PER_THREAD);
                pool.parallel_for(tasks, &|task| {
                    let began = now_ns();
                    for place in (count * task / tasks)..(count * (task + 1) / tasks) {
                        visit_one(place);
                    }
                    cost.fetch_add(now_ns().saturating_sub(began), Relaxed);
                });
            }
            _ => {
                let began = now_ns();
                (0..count).for_each(visit_one);
                cost.store(now_ns().saturating_sub(began), Relaxed);
            }
        }
        self.last_visit_cost = Some(cost.into_inner());
    }

    fn visit_rows(&self, world: &World, mut visit: impl for<'a> FnMut(D::Row<'a>)) {
        self.visit_chunks(world, |mut chunk| {
            for row in chunk.iter_mut() {
                visit(row);
            }
        });
    }

    /// The caller holds this query mutably, so two visits of one query can't overlap, and either holds
    /// the world mutably or runs as a system, whose access a schedule's build checked.
    fn visit_chunks(&self, world: &World, mut visit: impl for<'a> FnMut(ChunkView<'a, D, F>)) {
        let World {
            archetypes,
            components,
            const_values,
            ..
        } = world;
        let sparse = world.stores();
        for matched in &self.matched {
            let archetype = &archetypes[matched.archetype as usize];
            archetype.each_chunk_shared(|number, chunk, layout, key| {
                if !chunk.is_empty()
                    && self.may_pass(world, chunk, layout, matched)
                    && let Some(elapsed) = self.due(world, archetype, number, key)
                {
                    self.count_visit(chunk.len());
                    visit(ChunkView {
                        chunk,
                        layout,
                        key,
                        components,
                        const_values,
                        sparse,
                        plan: &self.plan,
                        elapsed,
                        ticks: self.ticks,
                        data: &matched.data,
                        filter: &matched.filter,
                        asleep: matched.asleep,
                    });
                }
            });
        }
    }

    /// One entity's row, if it's alive and qualifies. The caller keeps results from aliasing.
    fn row_of<'a>(&'a self, world: &'a World, entity: Entity) -> Option<D::Row<'a>> {
        let location = world.location(entity)?;
        let archetype = location.archetype();
        let place = *self.by_archetype.get(archetype as usize)?;
        if place == NOT_MATCHED {
            return None;
        }
        let matched = &self.matched[place as usize];
        let archetype = &world.archetypes[archetype as usize];
        one_row::<D, F>(
            archetype.chunk(location.chunk()),
            archetype.layout(),
            world.stores(),
            (&matched.data, &matched.filter),
            (location.row(), entity),
            self.ticks,
            matched.asleep,
        )
    }
}

/// A query as a system's parameter. It can only be made by a schedule, whose build checks its access.
pub struct Query<'w, 's, D: QueryData, F: QueryFilter = ()> {
    world: &'w World,
    state: &'s mut QueryState<D, F>,
}

impl<D: QueryData, F: QueryFilter> std::fmt::Debug for Query<'_, '_, D, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Query").field("state", &self.state).finish()
    }
}

impl<'w, 's, D: QueryData, F: QueryFilter> Query<'w, 's, D, F> {
    /// Catches the query up on archetypes made since its last run, for a run with these ticks.
    #[inline]
    pub(crate) fn new(world: &'w World, state: &'s mut QueryState<D, F>, ticks: RunTicks) -> Self {
        state.update(world);
        state.set_ticks(ticks);
        Query { world, state }
    }

    /// Visits every qualifying row, in archetype, chunk and row order.
    pub fn for_each(&mut self, visit: impl for<'a> FnMut(D::Row<'a>)) {
        self.state.visit_rows(self.world, visit);
    }

    /// Visits every qualifying row with each parent before its children through R: roots first, then
    /// by depth, in chunk order within a depth.
    pub fn for_each_cascade<R: Relation>(&mut self, visit: impl for<'a> FnMut(D::Row<'a>)) {
        self.state.visit_cascade::<R>(self.world, visit);
    }

    /// Visits each non-empty chunk of the matching archetypes, in creation order.
    pub fn for_each_chunk(&mut self, visit: impl for<'a> FnMut(ChunkView<'a, D, F>)) {
        self.state.visit_chunks(self.world, visit);
    }

    /// Visits each non-empty chunk of the matching archetypes, across this world's threads. Which
    /// chunk runs when isn't fixed, so a visit mustn't depend on it.
    pub fn par_for_each_chunk(&mut self, visit: impl for<'a> Fn(ChunkView<'a, D, F>) + Sync) {
        self.state
            .visit_chunks_parallel(self.world, |_, chunk| visit(chunk));
    }

    /// As [`Query::par_for_each_chunk`], with a command buffer for each chunk. They apply after the
    /// system's own commands, in the order a plain visit reaches their chunks, so the result is the same
    /// on any number of threads.
    pub fn par_for_each_chunk_with(
        &mut self,
        commands: &mut Commands<'_>,
        visit: impl for<'a> Fn(ChunkView<'a, D, F>, &mut CommandBuffer) + Sync,
    ) {
        self.state.list_chunks(self.world);
        let buffers = commands.chunk_buffers(self.state.chunk_list.len());
        self.state
            .visit_chunks_parallel(self.world, |place, chunk| {
                visit(chunk, buffers[place].exclusive());
            });
    }

    /// One entity's row, if it's alive and qualifies. Looking it up is O(1).
    pub fn get_mut(&mut self, entity: Entity) -> Option<D::Row<'_>> {
        self.state.row_of(self.world, entity)
    }

    /// The rows of the entities with the pair (R, target), in the order the pairs were made: a
    /// relation's sources as a query sees them. A transitive relation's chains count, breadth first.
    pub fn with_target<R: Relation>(&mut self, target: Entity) -> Targeted<'_, 'w, 's, D, F> {
        let sources = self.world.sources_for_lookup::<R>(target);
        Targeted {
            query: self,
            sources,
        }
    }

    /// How many archetypes match so far.
    pub fn matched_archetypes(&self) -> usize {
        self.state.matched_archetypes()
    }
}

impl<D: ReadOnlyQueryData, F: QueryFilter> Query<'_, '_, D, F> {
    /// One entity's row, if it's alive and qualifies. Looking it up is O(1).
    pub fn get(&self, entity: Entity) -> Option<D::Row<'_>> {
        self.state.row_of(self.world, entity)
    }
}

/// A query narrowed to one target's sources, from [`Query::with_target`].
pub struct Targeted<'q, 'w, 's, D: QueryData, F: QueryFilter> {
    query: &'q mut Query<'w, 's, D, F>,
    sources: Vec<Entity>,
}

impl<D: QueryData, F: QueryFilter> Targeted<'_, '_, '_, D, F> {
    /// Visits each source's row that qualifies, in the order the pairs were made.
    pub fn for_each(&mut self, mut visit: impl for<'a> FnMut(D::Row<'a>)) {
        for source in &self.sources {
            if let Some(row) = self.query.get_mut(*source) {
                visit(row);
            }
        }
    }
}

impl<D: QueryData, F: QueryFilter> std::fmt::Debug for Targeted<'_, '_, '_, D, F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Targeted")
            .field("sources", &self.sources)
            .finish()
    }
}

/// One chunk in a query's visit.
pub struct ChunkView<'a, D: QueryData, F: QueryFilter> {
    chunk: &'a Chunk,
    layout: &'a ChunkLayout,
    key: &'a GroupKey,
    components: &'a Components,
    const_values: &'a SharedStores,
    sparse: Stores<'a>,
    plan: &'a QueryPlan,
    elapsed: u32,
    ticks: RunTicks,
    data: &'a D::Cached,
    filter: &'a F::Cached,
    asleep: Option<u32>,
}

impl<D: QueryData, F: QueryFilter> ChunkView<'_, D, F> {
    /// How many live rows this chunk has, qualifying or not.
    pub fn len(&self) -> usize {
        self.chunk.len() as usize
    }

    pub fn is_empty(&self) -> bool {
        self.chunk.is_empty()
    }

    /// This chunk's LOD band, if its rows have one.
    pub fn band(&self) -> Option<Band> {
        self.const_shared::<Band>().copied()
    }

    /// How many steps this visit covers: a system with rates visits a chunk every so many steps, so its
    /// time should pass that many at once. A row that just changed band can be up to a period out.
    pub fn elapsed_steps(&self) -> u32 {
        self.elapsed
    }

    /// This chunk's entities, one per live row, qualifying or not.
    pub fn entities(&self) -> &[Entity] {
        self.chunk.entities(self.layout)
    }

    /// The targets every row of this chunk has through R, for a fragmenting relation whose pairs carry
    /// no data: its first row's, in the order that row made them (`DECISIONS.md`, "ECS fragmenting
    /// visit for the shared gate, step 11"). A visit can then loop once per target over `entities()`.
    /// `None` for any other relation, whose rows can differ.
    pub fn pairs<R: Relation>(&self) -> Option<&[(Entity, R::Data)]> {
        if !R::FRAGMENTING || size_of::<R::Data>() != 0 {
            return None;
        }
        let Some(first) = self.entities().first() else {
            return Some(&[]);
        };
        Some(
            self.sparse
                .relations
                .store::<R>()
                .map_or(&[], |store| store.targets(*first)),
        )
    }

    /// The qualifying rows. The borrow of the view keeps them from overlapping any other use of it.
    pub fn iter_mut(&mut self) -> ChunkRows<'_, D, F> {
        rows_for_query::<D, F>(
            self.chunk,
            self.layout,
            self.sparse,
            self.data,
            self.filter,
            self.ticks,
            self.asleep,
        )
    }

    /// Panics unless this query declared a read or write of the component, so its access sets tell
    /// the whole truth.
    fn require_read(&self, id: ComponentId) {
        assert!(
            self.plan.reads.binary_search(&id).is_ok()
                || self.plan.writes.binary_search(&id).is_ok(),
            "this query doesn't declare `{name}`, so it can't reach it; add a term for it, such as \
             `&{name}` or `ChunkRef<{name}>`",
            name = self.components.info(id).name,
        );
    }

    /// Panics unless this query declared a write of the component.
    fn require_write(&self, id: ComponentId) {
        assert!(
            self.plan.writes.binary_search(&id).is_ok(),
            "this query doesn't declare writing `{name}`, so it can't change it; add a term for it, \
             such as `&mut {name}` or `ChunkMut<{name}>`",
            name = self.components.info(id).name,
        );
    }

    /// A column's live values, or `None` if this chunk has no such column. Every row is here,
    /// including any a filter would skip. Panics if the query doesn't declare the component.
    pub fn column<T: Component>(&self) -> Option<&[T]> {
        let id = self.components.id_of(TypeId::of::<T>())?;
        self.require_read(id);
        let index = self.layout.column_of(id)?;
        Some(self.chunk.column::<T>(self.layout, index))
    }

    /// A column's live values to change, or `None` if this chunk has no such column. Panics if the
    /// query doesn't declare writing the component. Taking it is a change to every row.
    pub fn column_mut<T: Component>(&mut self) -> Option<&mut [T]> {
        let id = self.components.id_of(TypeId::of::<T>())?;
        self.require_write(id);
        let index = self.layout.column_of(id)?;
        let tick = self.ticks.this_run;
        if let Some(ticked) = self.layout.tick_of(id) {
            self.chunk.mark_changed(self.layout, ticked, tick);
        }
        if let Some(tracked) = self.layout.tracked_of(id) {
            for row in 0..self.chunk.len() {
                self.chunk.mark_row_changed(self.layout, tracked, row, tick);
            }
        }
        Some(self.chunk.column_for_write::<T>(self.layout, index))
    }

    /// This chunk's const-shared value, if its archetype has that component.
    pub fn const_shared<T: SharedComponent>(&self) -> Option<&T> {
        let id = self.components.id_of(TypeId::of::<ConstShared<T>>())?;
        let (_, reference) = self.key.iter().find(|(component, _)| *component == id)?;
        self.const_values.get::<T>(SharedRef(*reference))
    }

    /// This chunk's value of a chunk component, if its archetype has one. Panics unless the query
    /// declares [`ChunkRef`] or [`ChunkMut`] of it.
    pub fn per_chunk<T: ChunkComponent>(&self) -> Option<&T> {
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        self.require_read(id);
        let slot = self.layout.per_chunk_of(id)?;
        Some(self.chunk.per_chunk::<T>(self.layout, slot))
    }

    /// This chunk's value of a chunk component to change, if its archetype has one. A system can test
    /// it before touching any row. Panics unless the query declares [`ChunkMut`] of it.
    pub fn per_chunk_mut<T: ChunkComponent>(&mut self) -> Option<&mut T> {
        let id = self.components.id_of(TypeId::of::<PerChunk<T>>())?;
        self.require_write(id);
        let slot = self.layout.per_chunk_of(id)?;
        Some(self.chunk.per_chunk_for_write::<T>(self.layout, slot))
    }
}
