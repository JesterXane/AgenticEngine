//! The profiler and adaptive storage recommendations (`docs/design/ecs.md`, "Adaptive storage (G1)" and
//! "Profiling"; `DECISIONS.md`, "ECS profiler"). `WorldConfig { profile: true }` collects per-system
//! numbers, and churn is always counted. Nothing here reaches the simulation or the world hash.

use crate::component::{Churn, ComponentId, Storage};
use crate::schedule::Phase;
use crate::world::World;
use std::fmt;
use std::sync::OnceLock;

static CLOCK: OnceLock<fn() -> f64> = OnceLock::new();

/// Gives this process a clock in milliseconds where `std::time::Instant` isn't there. A web host calls this
/// once with `performance.now`. Later calls change nothing.
pub fn set_clock(now_ms: fn() -> f64) {
    let _ = CLOCK.set(now_ms);
}

/// Now, in nanoseconds since some fixed moment. On the web with no clock set, it stays at zero.
#[inline]
pub fn now_ns() -> u64 {
    if let Some(now_ms) = CLOCK.get() {
        return (now_ms() * 1e6) as u64;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static BEGAN: OnceLock<std::time::Instant> = OnceLock::new();
        BEGAN
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_nanos() as u64
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

/// Whether [`now_ns`] tells the time, which it doesn't on the web before a host sets a clock.
#[inline]
pub(crate) fn clock_available() -> bool {
    cfg!(not(target_arch = "wasm32")) || CLOCK.get().is_some()
}

/// A system or chunk visit taking at least this long is worth sharing: waking a thread costs about this
/// much (my judgment; `cargo xtask bench-ecs --scheduling` measures it).
pub(crate) const WORTH_SHARING_NS: u64 = 100_000;

/// A stage of small systems taking at least this long in all is worth sharing. It's higher than for one
/// system because many small systems share badly: a woken thread takes each one cold, so sharing can take
/// longer than not, as measured with 200 small systems a frame. Its timings run high while shared, which
/// this leaves room for, so a stage can find its way back (my judgment, from the same benchmark).
pub(crate) const STAGE_WORTH_SHARING_NS: u64 = 1_000_000;

/// One system's numbers since the last reset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemProfile {
    pub name: String,
    /// The phase it's in, if it came through `Phases`.
    pub phase: Option<Phase>,
    pub runs: u64,
    /// Runs its conditions turned down.
    pub skipped: u64,
    /// Its run's time, which can include helping with other work while it waits for its chunks.
    pub last_ns: u64,
    pub total_ns: u64,
    /// When its last run began, from [`now_ns`], and which worker ran it. With `last_ns`, these place it
    /// on a timeline, one lane per worker.
    pub last_began_ns: u64,
    pub last_worker: u32,
    /// Chunks its queries visited, and their live rows.
    pub chunks: u64,
    pub rows: u64,
    /// Commands it recorded, counting those from chunk visits.
    pub commands: u64,
    /// Rates aren't counted against it: a rated system's unvisited chunks are simply not here.
    pub(crate) visits: Vec<ComponentVisit>,
}

/// How many rows a query visited, for each component it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ComponentVisit {
    pub(crate) components: Vec<ComponentId>,
    pub(crate) rows: u64,
}

/// How full the world's chunks are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Occupancy {
    /// Chunks holding at least one row.
    pub chunks: u32,
    /// Chunks kept empty, ready to fill again.
    pub empty_chunks: u32,
    pub rows: u32,
    /// How many rows the chunks holding any could hold.
    pub capacity: u32,
}

impl Occupancy {
    /// How full the chunks holding any rows are, from 0 to 1.
    pub fn fill(&self) -> f64 {
        if self.capacity == 0 {
            0.0
        } else {
            f64::from(self.rows) / f64::from(self.capacity)
        }
    }
}

/// One component's churn since the last reset.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentChurn {
    pub component: String,
    pub storage: Storage,
    pub adds: u64,
    pub removes: u64,
    pub changes: u64,
    /// Rows holding it now.
    pub rows: u64,
    /// Rows visited by systems' queries naming it.
    pub rows_visited: u64,
}

/// Which way a recommendation would switch a component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageChange {
    ToSparse,
    ToChunked,
}

/// A suggestion to change a component's storage, with the measurement behind it. Nothing switches on its
/// own: a switch applies at load or hot reload, never mid-frame.
#[derive(Clone, Debug, PartialEq)]
pub struct StorageRecommendation {
    pub component: String,
    pub change: StorageChange,
    pub seconds: f64,
    pub changes: u64,
    pub rows: u64,
    pub rows_visited: u64,
}

impl StorageRecommendation {
    fn changes_per_row_per_second(&self) -> f64 {
        self.changes as f64 / self.rows.max(1) as f64 / self.seconds
    }

    fn visits_per_change(&self) -> f64 {
        self.rows_visited as f64 / self.changes.max(1) as f64
    }
}

impl fmt::Display for StorageRecommendation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.seconds;
        let (component, rows) = (&self.component, self.rows);
        match self.change {
            StorageChange::ToSparse => write!(
                f,
                "`{component}` in chunks: {rows} rows, {:.2} changes per row per second over {seconds:.1} s; \
                 consider Storage::Sparse",
                self.changes_per_row_per_second()
            ),
            StorageChange::ToChunked => write!(
                f,
                "`{component}` in a sparse set: {rows} rows, {:.0} visits per change over {seconds:.1} s; \
                 consider Storage::Chunked",
                self.visits_per_change()
            ),
        }?;
        write!(
            f,
            ". A switch applies at load or hot reload, never mid-frame"
        )
    }
}

/// When a component's numbers earn a recommendation. The defaults are my judgment, approved to start with
/// and tuned by what step 10 measures (`DECISIONS.md`, "ECS profiler").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StorageThresholds {
    /// A chunked component changing at least this often is flagged for sparse.
    pub sparse_changes_per_row_per_second: f64,
    /// A sparse component visited at least this many times per change is flagged for chunked.
    pub chunked_visits_per_change: f64,
    /// Less time than this is too little to go on.
    pub min_seconds: f64,
    /// Fewer rows than this is too few to matter.
    pub min_rows: u64,
}

impl Default for StorageThresholds {
    fn default() -> StorageThresholds {
        StorageThresholds {
            sparse_changes_per_row_per_second: 1.0,
            chunked_visits_per_change: 100.0,
            min_seconds: 5.0,
            min_rows: 64,
        }
    }
}

/// What a schedule or phases measured, and what the world looks like now.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// Whether the world collects per-system numbers. Churn is always counted.
    pub enabled: bool,
    /// Fixed steps since the last reset.
    pub steps: u64,
    pub systems: Vec<SystemProfile>,
    /// Time applying commands, across sync points and ends of runs.
    pub sync_ns: u64,
    pub occupancy: Occupancy,
    pub churn: Vec<ComponentChurn>,
    pub recommendations: Vec<StorageRecommendation>,
}

impl Profile {
    /// The profile as JSON, for agents (`DECISIONS.md`, "ECS Phase 4 plan" step 4): whether it's on, the
    /// steps in the window, each system's numbers, the sync time, chunk occupancy, each component's churn
    /// and any storage recommendations.
    pub fn to_json(&self) -> String {
        use crate::json::quote;
        let systems: Vec<String> = self
            .systems
            .iter()
            .map(|s| {
                format!(
                    "{{\"name\":{},\"phase\":{},\"runs\":{},\"skipped\":{},\"last_ns\":{},\"total_ns\":{},\"chunks\":{},\"rows\":{},\"commands\":{}}}",
                    quote(&s.name),
                    s.phase.map_or("null".to_owned(), |p| quote(&p.to_string())),
                    s.runs,
                    s.skipped,
                    s.last_ns,
                    s.total_ns,
                    s.chunks,
                    s.rows,
                    s.commands
                )
            })
            .collect();
        let churn: Vec<String> = self
            .churn
            .iter()
            .map(|c| {
                format!(
                    "{{\"component\":{},\"storage\":{},\"adds\":{},\"removes\":{},\"changes\":{},\"rows\":{},\"rows_visited\":{}}}",
                    quote(&c.component),
                    quote(&format!("{:?}", c.storage)),
                    c.adds,
                    c.removes,
                    c.changes,
                    c.rows,
                    c.rows_visited
                )
            })
            .collect();
        let recommendations: Vec<String> = self
            .recommendations
            .iter()
            .map(|r| {
                format!(
                    "{{\"component\":{},\"change\":{},\"seconds\":{},\"changes\":{},\"rows\":{},\"rows_visited\":{}}}",
                    quote(&r.component),
                    quote(&format!("{:?}", r.change)),
                    r.seconds,
                    r.changes,
                    r.rows,
                    r.rows_visited
                )
            })
            .collect();
        let o = &self.occupancy;
        format!(
            "{{\"enabled\":{},\"steps\":{},\"sync_ns\":{},\"occupancy\":{{\"chunks\":{},\"empty_chunks\":{},\"rows\":{},\"capacity\":{},\"fill\":{:.4}}},\"systems\":[{}],\"churn\":[{}],\"recommendations\":[{}]}}",
            self.enabled,
            self.steps,
            self.sync_ns,
            o.chunks,
            o.empty_chunks,
            o.rows,
            o.capacity,
            o.fill(),
            systems.join(","),
            churn.join(","),
            recommendations.join(",")
        )
    }
}

/// Where a world's profile window began.
#[derive(Clone, Debug, Default)]
pub(crate) struct ProfileBase {
    step: u64,
    churn: Vec<Churn>,
}

impl World {
    /// Whether this world collects per-system numbers.
    pub fn is_profiling(&self) -> bool {
        self.profiling
    }

    /// Sets when a component's numbers earn a recommendation.
    pub fn set_storage_thresholds(&mut self, thresholds: StorageThresholds) {
        self.storage_thresholds = thresholds;
    }

    /// Starts a new window for churn rates and recommendations. The lifetime counters stay.
    pub(crate) fn reset_profile_base(&mut self) {
        self.profile_base = ProfileBase {
            step: self.step,
            churn: self
                .components
                .ids()
                .map(|id| self.components.info(id).churn)
                .collect(),
        };
    }

    fn occupancy(&self) -> Occupancy {
        let mut occupancy = Occupancy::default();
        for archetype in &self.archetypes {
            let capacity = archetype.layout().capacity();
            for chunk in archetype.chunks() {
                if chunk.is_empty() {
                    occupancy.empty_chunks += 1;
                } else {
                    occupancy.chunks += 1;
                    occupancy.rows += chunk.len();
                    occupancy.capacity += capacity;
                }
            }
        }
        occupancy
    }

    /// How many rows hold a component now.
    fn rows_holding(&self, id: ComponentId) -> u64 {
        let info = self.components.info(id);
        if info.sparse {
            return u64::from(self.sparse.count_erased(info.type_id));
        }
        self.archetypes
            .iter()
            .filter(|archetype| archetype.has(id))
            .flat_map(|archetype| archetype.chunks())
            .map(|chunk| u64::from(chunk.len()))
            .sum()
    }

    /// Puts together a report from the systems' numbers.
    pub(crate) fn gather_profile(&self, systems: Vec<SystemProfile>, sync_ns: u64) -> Profile {
        let base = &self.profile_base;
        let steps = self.step - base.step;
        let seconds = steps as f64 / f64::from(self.step_hz());
        let thresholds = self.storage_thresholds;
        let mut churn = Vec::new();
        let mut recommendations = Vec::new();
        for id in self.components.ids() {
            let info = self.components.info(id);
            // Only row components have a storage to choose: the shared kinds and per-chunk values don't.
            if info.per_chunk || info.const_shared || info.kind.is_some() {
                continue;
            }
            let before = base
                .churn
                .get(id.index() as usize)
                .copied()
                .unwrap_or_default();
            let (adds, removes) = (
                info.churn.adds - before.adds,
                info.churn.removes - before.removes,
            );
            let changes = adds + removes;
            let rows = self.rows_holding(id);
            let rows_visited: u64 = systems
                .iter()
                .flat_map(|system| &system.visits)
                .filter(|visit| visit.components.contains(&id))
                .map(|visit| visit.rows)
                .sum();
            let storage = if info.sparse {
                Storage::Sparse
            } else {
                Storage::Chunked
            };
            let name = info.short_name();
            if seconds >= thresholds.min_seconds && rows >= thresholds.min_rows {
                let per_row_per_second = changes as f64 / rows as f64 / seconds;
                let visits_per_change = rows_visited as f64 / changes.max(1) as f64;
                let change = match storage {
                    Storage::Chunked
                        if per_row_per_second >= thresholds.sparse_changes_per_row_per_second =>
                    {
                        Some(StorageChange::ToSparse)
                    }
                    Storage::Sparse
                        if visits_per_change >= thresholds.chunked_visits_per_change =>
                    {
                        Some(StorageChange::ToChunked)
                    }
                    _ => None,
                };
                if let Some(change) = change {
                    recommendations.push(StorageRecommendation {
                        component: name.clone(),
                        change,
                        seconds,
                        changes,
                        rows,
                        rows_visited,
                    });
                }
            }
            churn.push(ComponentChurn {
                component: name,
                storage,
                adds,
                removes,
                changes,
                rows,
                rows_visited,
            });
        }
        Profile {
            enabled: self.profiling,
            steps,
            systems,
            sync_ns,
            occupancy: self.occupancy(),
            churn,
            recommendations,
        }
    }
}

/// A duration in milliseconds, to read.
fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.enabled {
            writeln!(
                f,
                "per-system numbers are off: set `WorldConfig {{ profile: true, .. }}`"
            )?;
        }
        writeln!(
            f,
            "{} steps; {:.3} ms applying commands",
            self.steps,
            ms(self.sync_ns)
        )?;
        for system in &self.systems {
            let phase = system
                .phase
                .map_or(String::new(), |phase| format!("[{phase}] "));
            writeln!(
                f,
                "{phase}{}: {} runs, {} skipped, {:.3} ms last, {:.3} ms total, {} chunks, {} rows, {} commands",
                system.name,
                system.runs,
                system.skipped,
                ms(system.last_ns),
                ms(system.total_ns),
                system.chunks,
                system.rows,
                system.commands
            )?;
        }
        let occupancy = &self.occupancy;
        writeln!(
            f,
            "{} chunks, {} kept empty, {} rows, {:.0}% full",
            occupancy.chunks,
            occupancy.empty_chunks,
            occupancy.rows,
            occupancy.fill() * 100.0
        )?;
        for churn in &self.churn {
            writeln!(
                f,
                "{}: {} adds, {} removes, {} rows, {} rows visited",
                churn.component, churn.adds, churn.removes, churn.rows, churn.rows_visited
            )?;
        }
        for recommendation in &self.recommendations {
            writeln!(f, "{recommendation}")?;
        }
        Ok(())
    }
}
