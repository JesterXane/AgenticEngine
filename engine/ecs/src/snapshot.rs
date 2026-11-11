//! Delta snapshots from change ticks (`docs/design/ecs.md`, "Snapshots, replay and multiplayer
//! readiness"; `DECISIONS.md`, "ECS snapshots, step 7").
//!
//! A snapshot holds, as decoded values, what changed since the last one. A chunk whose column ticks
//! or structural mark moved is held whole: its entities, and each reflected column with its enable
//! bits and ticks. A sparse set, relation or resource that changed is held whole too, and every
//! pending signal is held each time. Every `base_every` snapshots one is a base, holding everything,
//! so restoring replays a base and at most `base_every - 1` deltas.

use crate::reflect::{StableTypeId, Value};
use crate::storage::{Ticks, current_version};
use crate::world::World;

/// How often a base is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotConfig {
    /// A base every this many snapshots, the first among them.
    pub base_every: u32,
}

impl Default for SnapshotConfig {
    /// A base every 60 snapshots (`DECISIONS.md`, "ECS snapshots, step 7").
    fn default() -> SnapshotConfig {
        SnapshotConfig { base_every: 60 }
    }
}

/// One component column of a chunk, as captured.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ColumnRecord {
    pub(crate) stable_id: StableTypeId,
    pub(crate) values: Vec<Value>,
    /// Each row's on or off bit, for an enableable component.
    pub(crate) enabled: Option<Vec<bool>>,
    /// The chunk's ticks for it, for a ticked component.
    pub(crate) ticks: Option<Ticks>,
    /// Each row's ticks, for a component tracked per row.
    pub(crate) row_ticks: Option<Vec<Ticks>>,
}

/// One chunk as captured: its entities' handles, and its reflected columns. A chunk that emptied is
/// held with no rows, so a restore knows it emptied.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChunkRecord {
    pub(crate) archetype: u32,
    pub(crate) chunk: u32,
    pub(crate) entities: Vec<u64>,
    pub(crate) columns: Vec<ColumnRecord>,
}

/// One sparse component type's holders, values and ticks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SparseRecord {
    pub(crate) stable_id: StableTypeId,
    pub(crate) name: String,
    pub(crate) holders: Vec<(u64, Value, Ticks)>,
}

/// One relation's pairs and their data.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RelationRecord {
    pub(crate) path: &'static str,
    pub(crate) pairs: Vec<(u64, u64, Value)>,
}

/// One resource's value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ResourceRecord {
    pub(crate) stable_id: StableTypeId,
    pub(crate) name: &'static str,
    pub(crate) value: Value,
}

/// One pending signal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SignalRecord {
    pub(crate) stable_id: StableTypeId,
    pub(crate) due: u64,
    pub(crate) entity: u64,
    pub(crate) value: Value,
}

/// One snapshot: a base, holding everything, or a delta, holding what changed since the snapshot before.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    base: bool,
    pub(crate) step: u64,
    pub(crate) change_tick: u64,
    pub(crate) rng: (u64, u64),
    pub(crate) chunks: Vec<ChunkRecord>,
    pub(crate) sparse: Vec<SparseRecord>,
    pub(crate) relations: Vec<RelationRecord>,
    pub(crate) resources: Vec<ResourceRecord>,
    pub(crate) signals: Vec<SignalRecord>,
}

impl Snapshot {
    /// Whether it holds everything rather than what changed.
    pub fn is_base(&self) -> bool {
        self.base
    }

    /// How many chunks it holds.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// How many rows its chunks hold: what it cost to take, roughly.
    pub fn row_count(&self) -> usize {
        self.chunks.iter().map(|c| c.entities.len()).sum()
    }

    /// The sparse components, relations and resources it holds, by name: sparse components by short
    /// name, relations by path, resources by schema name.
    pub fn types(&self) -> Vec<String> {
        self.sparse
            .iter()
            .map(|s| s.name.clone())
            .chain(self.relations.iter().map(|r| r.path.to_owned()))
            .chain(self.resources.iter().map(|r| r.name.to_owned()))
            .collect()
    }

    /// The world's step when it was taken.
    pub fn step(&self) -> u64 {
        self.step
    }
}

/// Where the last snapshot left off: the world's change tick and the structural marks handed out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Since {
    tick: u64,
    version: u64,
}

/// A series of snapshots of one world, bases and deltas.
#[derive(Clone, Debug)]
pub struct Snapshots {
    config: SnapshotConfig,
    list: Vec<Snapshot>,
    since: Option<Since>,
}

impl Snapshots {
    pub fn new(config: SnapshotConfig) -> Snapshots {
        assert!(config.base_every > 0, "a base every 0 snapshots can't be");
        Snapshots {
            config,
            list: Vec::new(),
            since: None,
        }
    }

    /// How many it holds.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// One by its place, the first taken at 0.
    pub fn get(&self, index: usize) -> Option<&Snapshot> {
        self.list.get(index)
    }

    /// Builds the world as it was at a snapshot in `world`, which must have no entities and must
    /// register the same types: the base before it and every delta up to it merge into one save, which
    /// loads silently (`DECISIONS.md`, "ECS snapshots, step 7").
    pub fn restore(&self, index: usize, world: &mut World) -> Result<(), crate::save::LoadError> {
        let mut loader = self.begin_restore(index, world)?;
        while !loader.advance(world, &mut || true)? {}
        Ok(())
    }

    /// The start of [`Snapshots::restore`], for a restore built over several calls: the merged save
    /// written, its head read and its entities spawned; the [`crate::save::Loader`] loads the rest.
    pub(crate) fn begin_restore(
        &self,
        index: usize,
        world: &mut World,
    ) -> Result<crate::save::Loader, crate::save::LoadError> {
        if index >= self.list.len() {
            return Err(crate::save::LoadError::NoSnapshot { index });
        }
        if !world.is_empty() {
            return Err(crate::save::LoadError::NotFresh);
        }
        let merged = self.merged(index);
        world.register_builtins();
        let bytes = crate::save::write_save(&merged, world)?;
        crate::save::Loader::begin(world, &bytes)
    }

    /// The base before `index` with every delta up to it laid over it: a later chunk, sparse set,
    /// relation or resource replaces the earlier one, and the signals are the last snapshot's.
    pub(crate) fn merged(&self, index: usize) -> Snapshot {
        let base = (0..=index)
            .rev()
            .find(|i| self.list[*i].base)
            .expect("the first snapshot is a base");
        let mut merged = self.list[base].clone();
        for delta in &self.list[base + 1..=index] {
            merged.lay_over(delta);
        }
        merged
    }

    /// Takes the next snapshot: a base every `base_every`, else what changed since the last one.
    pub fn take(&mut self, world: &World) {
        let run = self.list.iter().rev().take_while(|s| !s.base).count() + 1;
        let base = self.since.is_none() || run >= self.config.base_every as usize;
        let since = if base { None } else { self.since };
        let mark = Since {
            tick: world.change_tick(),
            version: current_version(),
        };
        self.list.push(world.capture(since));
        self.since = Some(mark);
    }

    /// Drops the oldest snapshot, folding it into the next, which becomes a base, so every snapshot
    /// left still restores (`DECISIONS.md`, "ECS rewind, step 9").
    #[cfg(feature = "rewind")]
    pub(crate) fn drop_oldest(&mut self) {
        if self.list.is_empty() {
            return;
        }
        let mut oldest = self.list.remove(0);
        if let Some(next) = self.list.first_mut()
            && !next.base
        {
            oldest.lay_over(next);
            *next = oldest;
        }
    }

    /// Drops every snapshot after `index`, and takes the next as a base: a restored world lays its
    /// chunks out afresh, so a delta of it can't lay over the snapshots before.
    #[cfg(feature = "rewind")]
    pub(crate) fn truncate_after(&mut self, index: usize) {
        self.list.truncate(index + 1);
        self.since = None;
    }
}

impl Snapshot {
    /// Lays a later delta over this one: its chunks, sparse sets, relations and resources replace
    /// these, and its step, ticks, generator and signals are taken whole.
    fn lay_over(&mut self, delta: &Snapshot) {
        for chunk in &delta.chunks {
            match self
                .chunks
                .iter_mut()
                .find(|c| (c.archetype, c.chunk) == (chunk.archetype, chunk.chunk))
            {
                Some(old) => *old = chunk.clone(),
                None => self.chunks.push(chunk.clone()),
            }
        }
        for sparse in &delta.sparse {
            match self
                .sparse
                .iter_mut()
                .find(|s| s.stable_id == sparse.stable_id)
            {
                Some(old) => *old = sparse.clone(),
                None => self.sparse.push(sparse.clone()),
            }
        }
        for relation in &delta.relations {
            match self.relations.iter_mut().find(|r| r.path == relation.path) {
                Some(old) => *old = relation.clone(),
                None => self.relations.push(relation.clone()),
            }
        }
        for resource in &delta.resources {
            match self
                .resources
                .iter_mut()
                .find(|r| r.stable_id == resource.stable_id)
            {
                Some(old) => *old = resource.clone(),
                None => self.resources.push(resource.clone()),
            }
        }
        self.step = delta.step;
        self.change_tick = delta.change_tick;
        self.rng = delta.rng;
        self.signals = delta.signals.clone();
    }
}

impl World {
    /// What changed since `since`, or everything if none.
    pub(crate) fn capture(&self, since: Option<Since>) -> Snapshot {
        let changed_tick = |ticks: Ticks| since.is_none_or(|s| ticks.changed > s.tick);
        let moved = |version: u64| since.is_none_or(|s| version > s.version);

        let mut chunks = Vec::new();
        for (a, archetype) in self.archetypes.iter().enumerate() {
            let layout = archetype.layout();
            for (c, chunk) in archetype.chunks().iter().enumerate() {
                let rows = chunk.entities(layout);
                let changed = match since {
                    // A base holds every chunk with rows.
                    None => !rows.is_empty(),
                    Some(_) => {
                        moved(chunk.version())
                            || (0..u32::try_from(layout.ticked().len()).expect("few"))
                                .any(|i| changed_tick(chunk.ticks(layout, i)))
                    }
                };
                if !changed {
                    continue;
                }
                let mut columns = Vec::new();
                for id in archetype.signature() {
                    let Some(reflect) = self.components.info(*id).reflect else {
                        continue;
                    };
                    let values = rows
                        .iter()
                        .map(|e| (reflect.get)(self, *e).expect("in its archetype"))
                        .collect();
                    let enabled = layout.enable_of(*id).map(|mask| {
                        (0..rows.len())
                            .map(|row| {
                                chunk.is_enabled(layout, mask, u32::try_from(row).expect("fits"))
                            })
                            .collect()
                    });
                    let ticks = layout.tick_of(*id).map(|i| chunk.ticks(layout, i));
                    let row_ticks = layout.tracked_of(*id).map(|tracked| {
                        (0..rows.len())
                            .map(|row| {
                                chunk.row_ticks(layout, tracked, u32::try_from(row).expect("fits"))
                            })
                            .collect()
                    });
                    columns.push(ColumnRecord {
                        stable_id: (reflect.stable_id)(),
                        values,
                        enabled,
                        ticks,
                        row_ticks,
                    });
                }
                chunks.push(ChunkRecord {
                    archetype: u32::try_from(a).expect("under 2^32 archetypes"),
                    chunk: u32::try_from(c).expect("under 2^32 chunks"),
                    entities: rows.iter().map(|e| e.to_bits()).collect(),
                    columns,
                });
            }
        }

        // Every live entity, for sparse holders and relation pairs: gathered only when a changed
        // sparse set or relation needs it, so a delta's cost follows what changed, not the world's
        // size (the snapshot gate, `DECISIONS.md`, "ECS snapshot benchmarks, step 12").
        let all = std::cell::OnceCell::new();
        let entities = || -> &Vec<crate::entity::Entity> {
            all.get_or_init(|| {
                self.archetypes
                    .iter()
                    .flat_map(|a| a.chunks().iter().flat_map(|c| c.entities(a.layout())))
                    .copied()
                    .collect()
            })
        };

        let mut sparse = Vec::new();
        for id in self.components.sparse_ids() {
            let info = self.components.info(id);
            let Some(reflect) = info.reflect else {
                continue;
            };
            let Some((version, ticks)) = self.sparse.changes_erased(info.type_id) else {
                continue;
            };
            let changed = match since {
                None => !ticks.is_empty(),
                Some(_) => moved(version) || ticks.iter().any(|t| changed_tick(*t)),
            };
            if !changed {
                continue;
            }
            let holders = entities()
                .iter()
                .filter_map(|e| {
                    let ticks = self.sparse.ticks_erased(info.type_id, *e)?;
                    Some((e.to_bits(), (reflect.get)(self, *e)?, ticks))
                })
                .collect();
            sparse.push(SparseRecord {
                stable_id: (reflect.stable_id)(),
                name: info.short_name(),
                holders,
            });
        }

        let mut relations = Vec::new();
        for (reflect, version) in self.components.relations.reflections_with_versions() {
            // A delta skips an unmoved relation before collecting its pairs.
            if since.is_some() && !moved(version) {
                continue;
            }
            let pairs: crate::reflect::Pairs = (reflect.pairs)(self, entities());
            let changed = since.is_some() || !pairs.is_empty();
            if changed {
                relations.push(RelationRecord {
                    path: reflect.path,
                    pairs: pairs
                        .into_iter()
                        .map(|(s, t, v)| (s.to_bits(), t.to_bits(), v))
                        .collect(),
                });
            }
        }

        let mut resources = Vec::new();
        for resource in &self.reflected_resources {
            let Some(changed) = (resource.changed)(self) else {
                continue;
            };
            if since.is_none_or(|s| changed > s.tick) {
                let schema = (resource.schema)();
                resources.push(ResourceRecord {
                    stable_id: schema.stable_id(),
                    name: schema.name,
                    value: (resource.get)(self).expect("it's set"),
                });
            }
        }

        let signals = self
            .timers
            .pending()
            .into_iter()
            .filter_map(|p| {
                let reflect = self
                    .reflected_signals
                    .iter()
                    .find(|s| s.type_id == p.payload_type)?;
                Some(SignalRecord {
                    stable_id: (reflect.schema)().stable_id(),
                    due: p.due,
                    entity: p.entity.to_bits(),
                    value: (reflect.to_value)(&p.payload),
                })
            })
            .collect();

        Snapshot {
            base: since.is_none(),
            step: self.step(),
            change_tick: self.change_tick(),
            rng: self.stable_rng.to_parts(),
            chunks,
            sparse,
            relations,
            resources,
            signals,
        }
    }
}
