//! Saving and loading the whole world (`docs/design/ecs.md`, "Snapshots, replay and multiplayer
//! readiness"; `DECISIONS.md`, "ECS Phase 3 plan" step 6 and "ECS saves, step 6").
//!
//! A save is the binary format ([`crate::binary`]):
//! 1. `AESV`, the format's version, the world's step, its change tick and its stable-id generator's
//!    state;
//! 2. a table of every stored type's schema record, each marked component or resource;
//! 3. every live entity's handle, in storage order;
//! 4. each chunk's reflected components, a column at a time, with enable bits, the chunk's ticks
//!    and, for a component tracked per row, each row's;
//! 5. each sparse component's entities, values and ticks;
//! 6. each reflected relation's pairs and their data;
//! 7. each reflected resource;
//! 8. each pending signal: its type, due step, entity and payload.
//!
//! Loading builds the saved world in a fresh one, silently: hooks, observers and reactive queries don't
//! fire, since the save holds what they had already done. Entities get new handles, and every entity a
//! value names is remapped; one that wasn't saved becomes [`Entity::DANGLING`], which is never live.

use crate::binary::{DecodeError, Reader, StoredShape, Writer};
use crate::component::ComponentId;
use crate::entity::Entity;
use crate::fast_hash::FastMap;
use crate::reflect::{
    Migration, Reflect, ReflectError, Reflection, RelationReflection, Schema, StableId, Value,
    run_migrations,
};
use crate::storage::Ticks;
use crate::world::World;
use std::any::TypeId;

const MAGIC: &[u8; 4] = b"AESV";
/// The save layout's version, apart from each type's own.
const FORMAT: u32 = 1;

const COMPONENT: u8 = 0;
const RESOURCE: u8 = 1;
const RELATION: u8 = 2;
const SIGNAL: u8 = 3;

/// Why a world couldn't be saved.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveError {
    /// A pending signal's payload type isn't registered as reflected, so the save can't hold it
    /// (`DECISIONS.md`, "ECS saves, step 6").
    UnreflectedSignal { payload: &'static str },
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::UnreflectedSignal { payload } => write!(
                f,
                "a pending signal carries `{payload}`, which isn't registered with \
                 `register_reflected_signal`, so the save can't hold it"
            ),
        }
    }
}

impl std::error::Error for SaveError {}

/// Why a save couldn't be loaded. On an error the world is left partly loaded; drop it.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// The bytes don't start as a save does.
    NotASave,
    /// A save layout this build can't read.
    UnsupportedFormat { found: u32 },
    /// The world already has entities; a save loads into a fresh one.
    NotFresh,
    /// No snapshot at this place.
    NoSnapshot { index: usize },
    /// A saved component or resource this build doesn't know, by its stable path.
    UnknownType { path: String },
    /// Damaged bytes.
    Decode(DecodeError),
    /// A value that doesn't fit its type, or can't be migrated to its current version.
    Value(ReflectError),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::NotASave => write!(f, "these bytes aren't a save"),
            LoadError::UnsupportedFormat { found } => {
                write!(f, "save layout {found} is newer than this build's {FORMAT}")
            }
            LoadError::NotFresh => write!(f, "a save loads into a world with no entities"),
            LoadError::NoSnapshot { index } => write!(f, "there's no snapshot {index}"),
            LoadError::UnknownType { path } => write!(
                f,
                "the save holds `{path}`, which this build doesn't register"
            ),
            LoadError::Decode(error) => write!(f, "{error}"),
            LoadError::Value(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<DecodeError> for LoadError {
    fn from(error: DecodeError) -> LoadError {
        LoadError::Decode(error)
    }
}

impl From<ReflectError> for LoadError {
    fn from(error: ReflectError) -> LoadError {
        LoadError::Value(error)
    }
}

/// How the world reaches a reflected resource without its type.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResourceReflection {
    pub(crate) type_id: TypeId,
    pub(crate) schema: fn() -> Schema,
    pub(crate) get: fn(&World) -> Option<Value>,
    pub(crate) set: fn(&mut World, &Value) -> Result<(), ReflectError>,
    migrations: fn() -> Vec<Migration>,
    /// The tick it last changed at, if it's set.
    pub(crate) changed: fn(&World) -> Option<u64>,
    /// Its declared `Default` as a value, for fields a save lacks.
    pub(crate) default: fn() -> Option<Value>,
}

fn resource_changed<R: Send + Sync + 'static>(world: &World) -> Option<u64> {
    world
        .resources
        .cell::<R>()
        .map(crate::resource::ResourceCell::changed)
}

fn get_resource<R: Reflect + Send + Sync>(world: &World) -> Option<Value> {
    world.resource::<R>().map(Reflect::to_value)
}

fn set_resource<R: Reflect + Send + Sync>(
    world: &mut World,
    value: &Value,
) -> Result<(), ReflectError> {
    let value = R::from_value(value)?;
    world.insert_resource(value);
    Ok(())
}

/// How saves reach a pending signal's payload without its type.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SignalReflection {
    pub(crate) type_id: TypeId,
    pub(crate) schema: fn() -> Schema,
    pub(crate) to_value: fn(&crate::signal::Payload) -> Value,
    queue: fn(&mut World, Entity, &Value, u64) -> Result<(), ReflectError>,
    migrations: fn() -> Vec<Migration>,
}

fn payload_value<P: Reflect>(payload: &crate::signal::Payload) -> Value {
    payload
        .downcast_ref::<P>()
        .expect("the payload's type was checked by its id")
        .to_value()
}

fn queue_signal<P: Reflect + Send + Sync>(
    world: &mut World,
    entity: Entity,
    value: &Value,
    due: u64,
) -> Result<(), ReflectError> {
    let payload = P::from_value(value)?;
    world.signal_at(entity, payload, due);
    Ok(())
}

/// A stored type as loading resolves it.
enum Target {
    Signal(SignalReflection),
    Component(Reflection),
    Resource(ResourceReflection),
    Relation(RelationReflection),
}

struct Resolved {
    shape: StoredShape,
    version: u32,
    target: Target,
}

fn write_ticks(out: &mut Writer, ticks: Ticks) {
    out.u64(ticks.changed);
    out.u64(ticks.added);
}

fn read_ticks(input: &mut Reader<'_>) -> Result<Ticks, DecodeError> {
    Ok(Ticks {
        changed: input.u64()?,
        added: input.u64()?,
    })
}

/// Points every entity a value names at its loaded entity, or at [`Entity::DANGLING`].
fn remap(value: &mut Value, map: &FastMap<u64, Entity>) {
    match value {
        Value::Entity(e) => *e = map.get(&e.to_bits()).copied().unwrap_or(Entity::DANGLING),
        Value::List(items) => items.iter_mut().for_each(|v| remap(v, map)),
        Value::Map(entries) => entries.iter_mut().for_each(|(k, v)| {
            remap(k, map);
            remap(v, map);
        }),
        Value::Option(Some(v)) => remap(v, map),
        Value::Struct(fields) => fields.iter_mut().for_each(|(_, v)| remap(v, map)),
        Value::Enum { value: Some(v), .. } => remap(v, map),
        _ => {}
    }
}

impl World {
    /// Declares a resource type as reflected, so saves hold it (`DECISIONS.md`, "ECS saves, step 6").
    pub fn register_reflected_resource<R: Reflect + Send + Sync>(&mut self) {
        let type_id = TypeId::of::<R>();
        if self
            .reflected_resources
            .iter()
            .any(|r| r.type_id == type_id)
        {
            return;
        }
        self.reflected_resources.push(ResourceReflection {
            type_id,
            schema: <R as Reflect>::schema,
            get: get_resource::<R>,
            set: set_resource::<R>,
            migrations: <R as Reflect>::migrations,
            changed: resource_changed::<R>,
            default: <R as Reflect>::default_value,
        });
    }

    /// Declares a signal payload type as reflected, so saves hold its pending signals (`DECISIONS.md`,
    /// "ECS saves, step 6").
    pub fn register_reflected_signal<P: Reflect + Send + Sync>(&mut self) {
        let type_id = TypeId::of::<P>();
        if self.reflected_signals.iter().any(|s| s.type_id == type_id) {
            return;
        }
        self.reflected_signals.push(SignalReflection {
            type_id,
            schema: <P as Reflect>::schema,
            to_value: payload_value::<P>,
            queue: queue_signal::<P>,
            migrations: <P as Reflect>::migrations,
        });
    }

    /// Registers a shared component type as `Shared<T>`, so a save holding it can load first.
    pub fn register_shared<T: crate::component::SharedComponent>(&mut self) -> ComponentId {
        self.components.register_shared::<T>()
    }

    /// Registers a shared component type as `ConstShared<T>`, so a save holding it can load first.
    pub fn register_const_shared<T: crate::component::SharedComponent>(&mut self) -> ComponentId {
        self.components.register_const_shared::<T>()
    }

    /// Registers a chunk component type, so a save holding it can load first.
    pub fn register_per_chunk<T: crate::component::ChunkComponent>(
        &mut self,
    ) -> Result<ComponentId, crate::error::EcsError> {
        self.components.register_per_chunk::<T>()
    }

    /// Gives an entity's chunk a chunk component it lacks, at its default. Returns false if the handle
    /// is stale.
    pub(crate) fn add_per_chunk<T: crate::component::ChunkComponent>(
        &mut self,
        entity: Entity,
    ) -> bool {
        let id = match self.components.register_per_chunk::<T>() {
            Ok(id) => id,
            Err(error) => panic!("{error}"),
        };
        self.add_mark(entity, id)
    }

    /// Registers a relation, so a save holding it can load before the relation is first used.
    pub fn register_relation<R: crate::relation::Relation>(&mut self) {
        self.components.relations.register::<R>();
    }

    /// The world as bytes: every entity, its reflected components with their enable bits and ticks, its
    /// reflected sparse components, relations, resources and pending signals. The same world always
    /// gives the same bytes. It's a base snapshot written in the save layout, so saves and restores share
    /// one writer.
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        for signal in self.timers.pending() {
            if !self
                .reflected_signals
                .iter()
                .any(|s| s.type_id == signal.payload_type)
            {
                return Err(SaveError::UnreflectedSignal {
                    payload: signal.payload_name,
                });
            }
        }
        let snapshot = self.capture(None);
        Ok(write_save(&snapshot, self).expect("a world's own reflected types are registered"))
    }

    /// The engine's own reflected types, which a game never registers itself: registered when a save
    /// loads or a snapshot restores, not in every world, so worlds that don't keep their component ids.
    pub(crate) fn register_builtins(&mut self) {
        self.components
            .register::<StableId>()
            .expect("StableId can be stored");
        self.components
            .register::<crate::relation::Prefab>()
            .expect("Prefab can be stored");
        self.components
            .register::<crate::signal::Asleep>()
            .expect("Asleep can be stored");
        self.register_relation::<crate::relation::ChildOf>();
        self.register_relation::<crate::relation::IsA>();
    }

    /// Builds a save's world in this one, which must have no entities and must register every type the
    /// save holds. Loading is silent: hooks, observers and reactive queries don't fire.
    pub fn load(&mut self, bytes: &[u8]) -> Result<(), LoadError> {
        if !self.is_empty() {
            return Err(LoadError::NotFresh);
        }
        if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
            return Err(LoadError::NotASave);
        }
        self.silent = true;
        let result = self.load_silently(&bytes[MAGIC.len()..]);
        self.silent = false;
        result
    }

    fn load_silently(&mut self, bytes: &[u8]) -> Result<(), LoadError> {
        let mut input = Reader::new(bytes);
        let format = input.u32()?;
        if format != FORMAT {
            return Err(LoadError::UnsupportedFormat { found: format });
        }
        let step = input.u64()?;
        let change_tick = input.u64()?;
        let rng = (input.u64()?, input.u64()?);

        self.register_builtins();

        let type_count = input.u32()? as usize;
        let mut types = Vec::with_capacity(type_count.min(1024));
        for _ in 0..type_count {
            let kind = input.u8()?;
            let relation_path = if kind == RELATION {
                Some(input.str()?)
            } else {
                None
            };
            let mut record = input.schema()?;
            if let Some(path) = relation_path {
                record.path = path;
            }
            let unknown = || LoadError::UnknownType {
                path: record.path.clone(),
            };
            let target = match kind {
                COMPONENT => {
                    let id = self
                        .components
                        .by_stable_id(record.stable_id)
                        .ok_or_else(unknown)?;
                    Target::Component(self.components.info(id).reflect.ok_or_else(unknown)?)
                }
                RELATION => Target::Relation(
                    self.components
                        .relations
                        .reflections()
                        .find(|r| r.path == record.path)
                        .ok_or_else(unknown)?,
                ),
                SIGNAL => Target::Signal(
                    *self
                        .reflected_signals
                        .iter()
                        .find(|s| (s.schema)().stable_id() == record.stable_id)
                        .ok_or_else(unknown)?,
                ),
                RESOURCE => Target::Resource(
                    *self
                        .reflected_resources
                        .iter()
                        .find(|r| (r.schema)().stable_id() == record.stable_id)
                        .ok_or_else(unknown)?,
                ),
                _ => return Err(LoadError::NotASave),
            };
            types.push(Resolved {
                shape: record.shape,
                version: record.version,
                target,
            });
        }

        let entity_count = input.u32()? as usize;
        let mut map: FastMap<u64, Entity> = FastMap::default();
        let mut loaded = Vec::with_capacity(entity_count.min(bytes.len() / 8));
        for _ in 0..entity_count {
            let old = input.u64()?;
            let entity = self.spawn(());
            map.insert(old, entity);
            loaded.push(entity);
        }
        let entity_at = |input: &Reader<'_>, i: u32| {
            loaded.get(i as usize).copied().ok_or_else(|| {
                LoadError::Decode(DecodeError {
                    at: input.position(),
                    message: format!("entity {i} of {}", loaded.len()),
                })
            })
        };
        let resolved = |input: &Reader<'_>, i: u32| {
            types.get(i as usize).ok_or_else(|| {
                LoadError::Decode(DecodeError {
                    at: input.position(),
                    message: format!("type {i} of {}", types.len()),
                })
            })
        };
        // A value as its current version reads it, entities remapped.
        // Fitted to the current shape, so a field added or dropped without a version bump loads.
        let current = |value: Value,
                       ty: &Resolved,
                       schema: &Schema,
                       migrations: &[Migration],
                       default: Option<Value>| {
            let value = run_migrations(schema, migrations, value, ty.version)?;
            let mut value = crate::reflect::fit_fields(value, &schema.shape, default.as_ref())
                .map_err(|e| e.within(schema.name))?;
            remap(&mut value, &map);
            Ok::<Value, LoadError>(value)
        };

        // Ticks to restore once every row has landed: each row's chunk ticks and row ticks.
        let mut chunk_ticks: Vec<(Entity, ComponentId, Ticks)> = Vec::new();
        let mut row_ticks: Vec<(Entity, ComponentId, Ticks)> = Vec::new();
        let mut sparse_ticks: Vec<(Entity, TypeId, Ticks)> = Vec::new();

        let sections = input.u32()?;
        for _ in 0..sections {
            let rows = input.u32()? as usize;
            if rows > bytes.len() {
                return Err(LoadError::Decode(DecodeError {
                    at: input.position(),
                    message: format!("{rows} rows in a chunk"),
                }));
            }
            let mut members = Vec::with_capacity(rows);
            for _ in 0..rows {
                let i = input.u32()?;
                members.push(entity_at(&input, i)?);
            }
            let columns = input.u32()?;
            for _ in 0..columns {
                let at = input.u32()?;
                let ty = resolved(&input, at)?;
                let Target::Component(reflect) = ty.target else {
                    return Err(LoadError::NotASave);
                };
                let schema = (reflect.schema)();
                let migrations = (reflect.migrations)();
                let values = input.column(&ty.shape)?;
                if values.len() != members.len() {
                    return Err(LoadError::Decode(DecodeError {
                        at: input.position(),
                        message: "a column's length isn't its chunk's".into(),
                    }));
                }
                for (entity, value) in members.iter().zip(values) {
                    let value = current(value, ty, &schema, &migrations, (reflect.default)())?;
                    (reflect.set)(self, *entity, &value)?;
                }
                let id = self
                    .components
                    .by_stable_id((reflect.stable_id)())
                    .expect("resolved above");
                if input.u8()? == 1 {
                    for entity in &members {
                        let on = input.u8()? != 0;
                        if !on {
                            self.set_enabled_by_id(*entity, id, false);
                        }
                    }
                }
                if input.u8()? == 1 {
                    let ticks = read_ticks(&mut input)?;
                    chunk_ticks.extend(members.iter().map(|e| (*e, id, ticks)));
                }
                if input.u8()? == 1 {
                    for entity in &members {
                        row_ticks.push((*entity, id, read_ticks(&mut input)?));
                    }
                }
            }
        }

        let sparse = input.u32()?;
        for _ in 0..sparse {
            let at = input.u32()?;
            let ty = resolved(&input, at)?;
            let Target::Component(reflect) = ty.target else {
                return Err(LoadError::NotASave);
            };
            let schema = (reflect.schema)();
            let migrations = (reflect.migrations)();
            let holders = input.u32()?;
            for _ in 0..holders {
                let i = input.u32()?;
                let entity = entity_at(&input, i)?;
                let value = current(
                    input.value(&ty.shape)?,
                    ty,
                    &schema,
                    &migrations,
                    (reflect.default)(),
                )?;
                (reflect.set)(self, entity, &value)?;
                let id = self
                    .components
                    .by_stable_id((reflect.stable_id)())
                    .expect("resolved above");
                sparse_ticks.push((
                    entity,
                    self.components.info(id).type_id,
                    read_ticks(&mut input)?,
                ));
            }
        }

        let relations = input.u32()?;
        for _ in 0..relations {
            let at = input.u32()?;
            let ty = resolved(&input, at)?;
            let Target::Relation(reflect) = ty.target else {
                return Err(LoadError::NotASave);
            };
            let schema = (reflect.data_schema)();
            let migrations = (reflect.data_migrations)();
            let pairs = input.u32()?;
            for _ in 0..pairs {
                let (s, t) = (input.u32()?, input.u32()?);
                let (source, target) = (entity_at(&input, s)?, entity_at(&input, t)?);
                let value = current(input.value(&ty.shape)?, ty, &schema, &migrations, None)?;
                (reflect.set_pair)(self, source, target, &value)?;
            }
        }

        let resources = input.u32()?;
        for _ in 0..resources {
            let at = input.u32()?;
            let ty = resolved(&input, at)?;
            let Target::Resource(reflect) = ty.target else {
                return Err(LoadError::NotASave);
            };
            let schema = (reflect.schema)();
            let migrations = (reflect.migrations)();
            let value = current(
                input.value(&ty.shape)?,
                ty,
                &schema,
                &migrations,
                (reflect.default)(),
            )?;
            (reflect.set)(self, &value)?;
        }
        let signals = input.u32()?;
        for _ in 0..signals {
            let at = input.u32()?;
            let ty = resolved(&input, at)?;
            let Target::Signal(reflect) = ty.target else {
                return Err(LoadError::NotASave);
            };
            let due = input.u64()?;
            let entity = map.get(&input.u64()?).copied().unwrap_or(Entity::DANGLING);
            let schema = (reflect.schema)();
            let migrations = (reflect.migrations)();
            let value = current(input.value(&ty.shape)?, ty, &schema, &migrations, None)?;
            (reflect.queue)(self, entity, &value, due)?;
        }

        if !input.is_done() {
            return Err(LoadError::Decode(DecodeError {
                at: input.position(),
                message: "more after the save".into(),
            }));
        }
        self.step = step;
        self.restore_ticks(&chunk_ticks, &row_ticks, &sparse_ticks);

        // Stable ids were inserted silently, so their map is rebuilt here.
        for entity in &loaded {
            if let Some(id) = self.get::<StableId>(*entity) {
                let id = id.0;
                self.stable_ids.insert(id, *entity);
            }
        }
        self.stable_rng = engine_core::rng::Pcg32::from_parts(rng.0, rng.1);
        self.raise_change_tick(change_tick);
        Ok(())
    }

    /// Puts saved change ticks back over the ones loading stamped. A chunk that gathered rows from
    /// several saved chunks takes the latest of their ticks.
    fn restore_ticks(
        &mut self,
        chunk_ticks: &[(Entity, ComponentId, Ticks)],
        row_ticks: &[(Entity, ComponentId, Ticks)],
        sparse_ticks: &[(Entity, TypeId, Ticks)],
    ) {
        let mut per_chunk: FastMap<(u32, u32, u32), Ticks> = FastMap::default();
        let mut order = Vec::new();
        for (entity, id, ticks) in chunk_ticks {
            let Some(at) = self.location(*entity) else {
                continue;
            };
            let Some(index) = self.archetypes[at.archetype() as usize]
                .layout()
                .tick_of(*id)
            else {
                continue;
            };
            let key = (at.archetype(), at.chunk(), index);
            match per_chunk.get_mut(&key) {
                Some(kept) => *kept = kept.latest(*ticks),
                None => {
                    per_chunk.insert(key, *ticks);
                    order.push(key);
                }
            }
        }
        for key @ (archetype, chunk, index) in order {
            let archetype = &self.archetypes[archetype as usize];
            archetype
                .chunk(chunk)
                .set_ticks(archetype.layout(), index, per_chunk[&key]);
        }
        for (entity, id, ticks) in row_ticks {
            let Some(at) = self.location(*entity) else {
                continue;
            };
            let archetype = &self.archetypes[at.archetype() as usize];
            if let Some(tracked) = archetype.layout().tracked_of(*id) {
                archetype.chunk(at.chunk()).set_row_ticks(
                    archetype.layout(),
                    tracked,
                    at.row(),
                    *ticks,
                );
            }
        }
        for (entity, type_id, ticks) in sparse_ticks {
            self.sparse.set_ticks_erased(*type_id, *entity, *ticks);
        }
    }

    /// Turns a component on or off by id, without its type.
    fn set_enabled_by_id(&mut self, entity: Entity, id: ComponentId, on: bool) {
        let Some(at) = self.location(entity) else {
            return;
        };
        let archetype = &mut self.archetypes[at.archetype() as usize];
        if let Some(mask) = archetype.layout().enable_of(id) {
            let (chunk, layout) = archetype.chunk_and_layout(at.chunk());
            chunk.set_enabled(layout, mask, at.row(), on);
        }
    }
}

/// A type a save's table names, resolved in the registry world.
enum Stored {
    Component(Reflection),
    Resource(ResourceReflection),
    Relation(RelationReflection),
    Signal(SignalReflection),
}

/// A full capture, a base or a merged series of snapshots, written in the save layout. `registry`
/// gives each type's schema: the world the capture came from, or the fresh one a snapshot restores
/// into, which registers the same types.
pub(crate) fn write_save(
    capture: &crate::snapshot::Snapshot,
    registry: &World,
) -> Result<Vec<u8>, LoadError> {
    let unknown = |id: crate::reflect::StableTypeId| LoadError::UnknownType {
        path: format!("stable id {:016x}", id.0),
    };
    let mut chunks: Vec<&crate::snapshot::ChunkRecord> = capture
        .chunks
        .iter()
        .filter(|c| !c.entities.is_empty())
        .collect();
    chunks.sort_by_key(|c| (c.archetype, c.chunk));
    let entities: Vec<u64> = chunks
        .iter()
        .flat_map(|c| c.entities.iter().copied())
        .collect();
    let index: FastMap<u64, u32> = entities
        .iter()
        .enumerate()
        .map(|(i, e)| (*e, u32::try_from(i).expect("under 2^32 entities")))
        .collect();

    // The table: components in registration order, then resources, relations and signals in the
    // capture's order.
    let mut component_ids: Vec<ComponentId> = Vec::new();
    for id in chunks
        .iter()
        .flat_map(|c| c.columns.iter().map(|col| col.stable_id))
        .chain(
            capture
                .sparse
                .iter()
                .filter(|s| !s.holders.is_empty())
                .map(|s| s.stable_id),
        )
    {
        let cid = registry
            .components
            .by_stable_id(id)
            .ok_or_else(|| unknown(id))?;
        if !component_ids.contains(&cid) {
            component_ids.push(cid);
        }
    }
    component_ids.sort_by_key(|id| id.index());
    let mut table: Vec<(crate::reflect::StableTypeId, Stored)> = Vec::new();
    for cid in &component_ids {
        let reflect = registry
            .components
            .info(*cid)
            .reflect
            .expect("found by its stable id");
        table.push(((reflect.stable_id)(), Stored::Component(reflect)));
    }
    for resource in &capture.resources {
        let reflect = registry
            .reflected_resources
            .iter()
            .find(|r| (r.schema)().stable_id() == resource.stable_id)
            .ok_or_else(|| unknown(resource.stable_id))?;
        table.push((resource.stable_id, Stored::Resource(*reflect)));
    }
    let relations: Vec<&crate::snapshot::RelationRecord> = capture
        .relations
        .iter()
        .filter(|r| !r.pairs.is_empty())
        .collect();
    for relation in &relations {
        let reflect = registry
            .components
            .relations
            .reflections()
            .find(|r| r.path == relation.path)
            .ok_or_else(|| LoadError::UnknownType {
                path: relation.path.to_owned(),
            })?;
        table.push((reflect.stable_id(), Stored::Relation(reflect)));
    }
    for signal in &capture.signals {
        if table
            .iter()
            .any(|(id, kind)| *id == signal.stable_id && matches!(kind, Stored::Signal(_)))
        {
            continue;
        }
        let reflect = registry
            .reflected_signals
            .iter()
            .find(|s| (s.schema)().stable_id() == signal.stable_id)
            .ok_or_else(|| unknown(signal.stable_id))?;
        table.push((signal.stable_id, Stored::Signal(*reflect)));
    }
    let at = |id: crate::reflect::StableTypeId, signal: bool| {
        u32::try_from(
            table
                .iter()
                .position(|(t, kind)| *t == id && matches!(kind, Stored::Signal(_)) == signal)
                .expect("in the table"),
        )
        .expect("few types")
    };
    let shape =
        |id: crate::reflect::StableTypeId, signal: bool| match &table[at(id, signal) as usize].1 {
            Stored::Component(r) => (r.schema)().shape,
            Stored::Resource(r) => (r.schema)().shape,
            Stored::Relation(r) => (r.data_schema)().shape,
            Stored::Signal(r) => (r.schema)().shape,
        };

    let mut out = Writer::new();
    for byte in MAGIC {
        out.u8(*byte);
    }
    out.u32(FORMAT);
    out.u64(capture.step);
    out.u64(capture.change_tick);
    out.u64(capture.rng.0);
    out.u64(capture.rng.1);

    out.u32(u32::try_from(table.len()).expect("few types"));
    for (id, kind) in &table {
        match kind {
            Stored::Component(r) => {
                out.u8(COMPONENT);
                out.schema_as(&(r.schema)(), *id);
            }
            Stored::Resource(r) => {
                out.u8(RESOURCE);
                out.schema(&(r.schema)());
            }
            Stored::Relation(r) => {
                out.u8(RELATION);
                out.str(r.path);
                out.schema(&(r.data_schema)());
            }
            Stored::Signal(r) => {
                out.u8(SIGNAL);
                out.schema(&(r.schema)());
            }
        }
    }

    out.u32(u32::try_from(entities.len()).expect("under 2^32 entities"));
    for e in &entities {
        out.u64(*e);
    }

    let sections: Vec<&&crate::snapshot::ChunkRecord> =
        chunks.iter().filter(|c| !c.columns.is_empty()).collect();
    out.u32(u32::try_from(sections.len()).expect("under 2^32 chunks"));
    for chunk in sections {
        out.u32(u32::try_from(chunk.entities.len()).expect("rows fit a chunk"));
        for e in &chunk.entities {
            out.u32(index[e]);
        }
        out.u32(u32::try_from(chunk.columns.len()).expect("few components"));
        for column in &chunk.columns {
            out.u32(at(column.stable_id, false));
            out.column(&column.values, &shape(column.stable_id, false));
            match &column.enabled {
                Some(bits) => {
                    out.u8(1);
                    for on in bits {
                        out.u8(u8::from(*on));
                    }
                }
                None => out.u8(0),
            }
            match column.ticks {
                Some(ticks) => {
                    out.u8(1);
                    write_ticks(&mut out, ticks);
                }
                None => out.u8(0),
            }
            match &column.row_ticks {
                Some(rows) => {
                    out.u8(1);
                    for ticks in rows {
                        write_ticks(&mut out, *ticks);
                    }
                }
                None => out.u8(0),
            }
        }
    }

    let sparse: Vec<&crate::snapshot::SparseRecord> = capture
        .sparse
        .iter()
        .filter(|s| !s.holders.is_empty())
        .collect();
    out.u32(u32::try_from(sparse.len()).expect("few components"));
    for record in sparse {
        let shape = shape(record.stable_id, false);
        out.u32(at(record.stable_id, false));
        out.u32(u32::try_from(record.holders.len()).expect("under 2^32 entities"));
        for (entity, value, ticks) in &record.holders {
            out.u32(index[entity]);
            out.value(value, &shape);
            write_ticks(&mut out, *ticks);
        }
    }

    out.u32(u32::try_from(relations.len()).expect("few relations"));
    for record in relations {
        let reflect = registry
            .components
            .relations
            .reflections()
            .find(|r| r.path == record.path)
            .expect("in the table");
        let id = reflect.stable_id();
        let shape = shape(id, false);
        out.u32(at(id, false));
        out.u32(u32::try_from(record.pairs.len()).expect("under 2^32 pairs"));
        for (source, target, value) in &record.pairs {
            out.u32(index[source]);
            out.u32(index[target]);
            out.value(value, &shape);
        }
    }

    out.u32(u32::try_from(capture.resources.len()).expect("few resources"));
    for resource in &capture.resources {
        out.u32(at(resource.stable_id, false));
        out.value(&resource.value, &shape(resource.stable_id, false));
    }

    out.u32(u32::try_from(capture.signals.len()).expect("under 2^32 signals"));
    for signal in &capture.signals {
        out.u32(at(signal.stable_id, true));
        out.u64(signal.due);
        out.u64(signal.entity);
        out.value(&signal.value, &shape(signal.stable_id, true));
    }
    Ok(out.into_bytes())
}
