//! Saving and loading the whole world (`docs/design/ecs.md`, "Snapshots, replay and multiplayer
//! readiness"; `DECISIONS.md`, "ECS Phase 3 plan" step 6 and "ECS saves, step 6").
//!
//! A save is the binary format ([`crate::binary`]):
//! 1. `AESV`, the format's version, the world's change tick and its stable-id generator's state;
//! 2. a table of every stored type's schema record, each marked component or resource;
//! 3. every live entity's handle, in storage order;
//! 4. each chunk's reflected components, a column at a time, with enable bits;
//! 5. each sparse component's entities and values;
//! 6. each reflected relation's pairs and their data;
//! 7. each reflected resource.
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
use crate::world::World;
use std::any::TypeId;

const MAGIC: &[u8; 4] = b"AESV";
/// The save layout's version, apart from each type's own.
const FORMAT: u32 = 1;

const COMPONENT: u8 = 0;
const RESOURCE: u8 = 1;
const RELATION: u8 = 2;

/// Why a world couldn't be saved. None can happen yet; pending signals with unreflected payloads will
/// be one (`DECISIONS.md`, "ECS saves, step 6").
#[derive(Clone, Debug, PartialEq)]
pub enum SaveError {}

impl std::fmt::Display for SaveError {
    fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {}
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
    type_id: TypeId,
    schema: fn() -> Schema,
    get: fn(&World) -> Option<Value>,
    set: fn(&mut World, &Value) -> Result<(), ReflectError>,
    migrations: fn() -> Vec<Migration>,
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

/// A stored type as loading resolves it.
enum Target {
    Component(Reflection),
    Resource(ResourceReflection),
    Relation(RelationReflection),
}

struct Resolved {
    shape: StoredShape,
    version: u32,
    target: Target,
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

    /// Every live entity, in storage order: archetype by archetype, chunk by chunk, row by row.
    fn stored_entities(&self) -> Vec<Entity> {
        let mut out = Vec::new();
        for archetype in &self.archetypes {
            for chunk in archetype.chunks() {
                out.extend_from_slice(chunk.entities(archetype.layout()));
            }
        }
        out
    }

    /// The world as bytes: every entity, its reflected components and enable bits, and the reflected
    /// resources. The same world always gives the same bytes.
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        let entities = self.stored_entities();
        let index: FastMap<u64, u32> = entities
            .iter()
            .enumerate()
            .map(|(i, e)| (e.to_bits(), u32::try_from(i).expect("under 2^32 entities")))
            .collect();

        // The types with data: reflected chunked components in use, reflected sparse ones held by
        // anyone, then the reflected resources present.
        let mut component_types: Vec<ComponentId> = Vec::new();
        for archetype in &self.archetypes {
            if archetype
                .chunks()
                .iter()
                .all(crate::storage::Chunk::is_empty)
            {
                continue;
            }
            for id in archetype.signature() {
                let info = self.components.info(*id);
                if info.reflect.is_some() && !component_types.contains(id) {
                    component_types.push(*id);
                }
            }
        }
        let sparse: Vec<ComponentId> = self
            .components
            .sparse_ids()
            .filter(|id| {
                let info = self.components.info(*id);
                info.reflect.is_some()
                    && entities
                        .iter()
                        .any(|e| self.sparse.contains_erased(info.type_id, *e))
            })
            .collect();
        component_types.extend(sparse.iter().copied());
        component_types.sort_by_key(|id| id.index());
        let resources: Vec<ResourceReflection> = self
            .reflected_resources
            .iter()
            .copied()
            .filter(|r| (r.get)(self).is_some())
            .collect();
        let relations: Vec<(RelationReflection, crate::reflect::Pairs)> = self
            .components
            .relations
            .reflections()
            .map(|r| (r, (r.pairs)(self, &entities)))
            .filter(|(_, pairs)| !pairs.is_empty())
            .collect();
        let type_index = |id: ComponentId| {
            u32::try_from(
                component_types
                    .iter()
                    .position(|c| *c == id)
                    .expect("listed"),
            )
            .expect("under 2^32 types")
        };

        let mut out = Writer::new();
        for byte in MAGIC {
            out.u8(*byte);
        }
        out.u32(FORMAT);
        out.u64(self.change_tick());
        let (state, inc) = self.stable_rng.to_parts();
        out.u64(state);
        out.u64(inc);

        out.u32(
            u32::try_from(component_types.len() + resources.len() + relations.len())
                .expect("few types"),
        );
        for id in &component_types {
            let reflect = self.components.info(*id).reflect.expect("reflected");
            out.u8(COMPONENT);
            out.schema_as(&(reflect.schema)(), (reflect.stable_id)());
        }
        for resource in &resources {
            out.u8(RESOURCE);
            out.schema(&(resource.schema)());
        }
        for (relation, _) in &relations {
            out.u8(RELATION);
            out.str(relation.path);
            out.schema(&(relation.data_schema)());
        }

        out.u32(u32::try_from(entities.len()).expect("under 2^32 entities"));
        for e in &entities {
            out.u64(e.to_bits());
        }

        // Chunks with rows and reflected components, a column at a time.
        let mut sections = Writer::new();
        let mut section_count = 0u32;
        for archetype in &self.archetypes {
            let layout = archetype.layout();
            let reflected: Vec<ComponentId> = archetype
                .signature()
                .iter()
                .copied()
                .filter(|id| self.components.info(*id).reflect.is_some())
                .collect();
            if reflected.is_empty() {
                continue;
            }
            for chunk in archetype.chunks() {
                let rows = chunk.entities(layout);
                if rows.is_empty() {
                    continue;
                }
                section_count += 1;
                sections.u32(u32::try_from(rows.len()).expect("rows fit a chunk"));
                for e in rows {
                    sections.u32(index[&e.to_bits()]);
                }
                sections.u32(u32::try_from(reflected.len()).expect("few components"));
                for id in &reflected {
                    let reflect = self.components.info(*id).reflect.expect("reflected");
                    let schema = (reflect.schema)();
                    sections.u32(type_index(*id));
                    let values: Vec<Value> = rows
                        .iter()
                        .map(|e| (reflect.get)(self, *e).expect("in its archetype"))
                        .collect();
                    sections.column(&values, &schema.shape);
                    match layout.enable_of(*id) {
                        Some(mask) => {
                            sections.u8(1);
                            for row in 0..rows.len() {
                                let row = u32::try_from(row).expect("rows fit a chunk");
                                sections.u8(u8::from(chunk.is_enabled(layout, mask, row)));
                            }
                        }
                        None => sections.u8(0),
                    }
                }
            }
        }
        out.u32(section_count);
        let mut bytes = out.into_bytes();
        bytes.extend(sections.into_bytes());
        let mut out = Writer::new();

        out.u32(u32::try_from(sparse.len()).expect("few components"));
        for id in &sparse {
            let info = self.components.info(*id);
            let reflect = info.reflect.expect("reflected");
            let schema = (reflect.schema)();
            let holders: Vec<&Entity> = entities
                .iter()
                .filter(|e| self.sparse.contains_erased(info.type_id, **e))
                .collect();
            out.u32(type_index(*id));
            out.u32(u32::try_from(holders.len()).expect("under 2^32 entities"));
            for e in holders {
                out.u32(index[&e.to_bits()]);
                out.value(&(reflect.get)(self, *e).expect("held"), &schema.shape);
            }
        }

        out.u32(u32::try_from(relations.len()).expect("few relations"));
        for (i, (relation, pairs)) in relations.iter().enumerate() {
            let shape = (relation.data_schema)().shape;
            out.u32(u32::try_from(component_types.len() + resources.len() + i).expect("few types"));
            out.u32(u32::try_from(pairs.len()).expect("under 2^32 pairs"));
            for (source, target, data) in pairs {
                out.u32(index[&source.to_bits()]);
                out.u32(index[&target.to_bits()]);
                out.value(data, &shape);
            }
        }

        out.u32(u32::try_from(resources.len()).expect("few resources"));
        for (i, resource) in resources.iter().enumerate() {
            out.u32(u32::try_from(component_types.len() + i).expect("few types"));
            out.value(
                &(resource.get)(self).expect("present"),
                &(resource.schema)().shape,
            );
        }
        bytes.extend(out.into_bytes());
        Ok(bytes)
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
        let change_tick = input.u64()?;
        let rng = (input.u64()?, input.u64()?);

        // The engine's own reflected components, which a game never registers itself. Registered here,
        // not in every world, so worlds that don't load keep their component ids.
        self.components
            .register::<StableId>()
            .expect("StableId can be stored");
        self.components
            .register::<crate::relation::Prefab>()
            .expect("Prefab can be stored");
        self.register_relation::<crate::relation::ChildOf>();
        self.register_relation::<crate::relation::IsA>();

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
        let current = |value: Value, ty: &Resolved, schema: &Schema, migrations: &[Migration]| {
            let mut value = run_migrations(schema, migrations, value, ty.version)?;
            remap(&mut value, &map);
            Ok::<Value, LoadError>(value)
        };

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
                    let value = current(value, ty, &schema, &migrations)?;
                    (reflect.set)(self, *entity, &value)?;
                }
                if input.u8()? == 1 {
                    let id = self
                        .components
                        .by_stable_id(schema.stable_id())
                        .expect("resolved above");
                    for entity in &members {
                        let on = input.u8()? != 0;
                        if !on {
                            self.set_enabled_by_id(*entity, id, false);
                        }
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
                let value = current(input.value(&ty.shape)?, ty, &schema, &migrations)?;
                (reflect.set)(self, entity, &value)?;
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
                let value = current(input.value(&ty.shape)?, ty, &schema, &migrations)?;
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
            let value = current(input.value(&ty.shape)?, ty, &schema, &migrations)?;
            (reflect.set)(self, &value)?;
        }
        if !input.is_done() {
            return Err(LoadError::Decode(DecodeError {
                at: input.position(),
                message: "more after the save".into(),
            }));
        }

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
