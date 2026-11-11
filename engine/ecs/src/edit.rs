//! Edits as JSON, for agents' transactions (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase
//! 4 steps 5 and 6").
//!
//! A transaction is a list of edits applied in order:
//! `{"op": "set" | "insert", "entity", "component", "value"}`, `{"op": "set_field", "entity", "path",
//! "value"}`, `{"op": "remove", "entity", "component"}`, `{"op": "spawn", "components": {...}}`,
//! `{"op": "spawn_template", "template", "count"}`, `{"op": "despawn", "entity"}`, `{"op": "relate",
//! "relation", "source", "target", "data"}`, `{"op": "unrelate", "relation", "source", "target"}` and
//! `{"op": "set_resource", "resource", "value"}`. Entities are named by handle, by stable id, or as
//! `$0`, `$1` for those this transaction spawned, in order.
//!
//! Applying one keeps a record: each component, resource and pair it touched, with its value before and
//! after; the entities it spawned; and those it despawned, with their components and pairs. If an edit
//! fails, those before it are rolled back. Undoing a record first checks nothing it touched has changed
//! since, then puts every value back.

use crate::entity::Entity;
use crate::json::{Json, to_value};
use crate::reflect::{Reflection, RelationReflection, Value};
use crate::snapshot::{SnapshotConfig, Snapshots};
use crate::template::{set_at, shape_at, split_key};
use crate::world::World;

/// Why a transaction wasn't applied or undone.
#[derive(Clone, Debug, PartialEq)]
pub enum EditError {
    /// The edits aren't a list of known edits with the right fields: which, and why.
    Bad { index: usize, message: String },
    /// An edit was refused by the world: which, and why. The ones before it were rolled back.
    Refused { index: usize, message: String },
    /// An undo found data the transaction touched changed since: what.
    Conflict { message: String },
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::Bad { index, message } => write!(f, "edit {index}: {message}"),
            EditError::Refused { index, message } => {
                write!(f, "edit {index} was refused, and none applied: {message}")
            }
            EditError::Conflict { message } => {
                write!(f, "can't undo: {message} changed since")
            }
        }
    }
}

impl std::error::Error for EditError {}

/// A value before and after a transaction; none for absent.
#[derive(Clone, Debug, PartialEq)]
struct Touched<K> {
    key: K,
    before: Option<Value>,
    after: Option<Value>,
}

/// An entity a transaction despawned, as it was.
#[derive(Clone, Debug, PartialEq)]
struct Despawned {
    entity: Entity,
    components: Vec<(String, Value)>,
    /// Its reflected pairs either way: relation path, source, target, data.
    pairs: Vec<(&'static str, Entity, Entity, Value)>,
}

/// What a transaction did, to undo it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditRecord {
    components: Vec<Touched<(Entity, String)>>,
    resources: Vec<Touched<String>>,
    pairs: Vec<Touched<(&'static str, Entity, Entity)>>,
    spawned: Vec<Entity>,
    despawned: Vec<Despawned>,
}

impl EditRecord {
    /// The entities the transaction spawned, in order: what `$0`, `$1` named.
    pub fn spawned(&self) -> &[Entity] {
        &self.spawned
    }

    /// The entities it despawned.
    pub fn despawned(&self) -> Vec<Entity> {
        self.despawned.iter().map(|d| d.entity).collect()
    }

    /// How many components, resources and pairs it changed.
    pub fn touched(&self) -> usize {
        self.components.len() + self.resources.len() + self.pairs.len()
    }
}

fn text<'a>(edit: &'a Json, key: &str, index: usize) -> Result<&'a str, EditError> {
    edit.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| EditError::Bad {
            index,
            message: format!("`{key}` is a required string"),
        })
}

fn field<'a>(edit: &'a Json, key: &str, index: usize) -> Result<&'a Json, EditError> {
    edit.get(key).ok_or_else(|| EditError::Bad {
        index,
        message: format!("`{key}` is required"),
    })
}

impl World {
    /// A reflected component by name, for an edit.
    fn edit_component(&self, name: &str, index: usize) -> Result<Reflection, EditError> {
        self.reflected_component(name)
            .map(|(_, r)| r)
            .map_err(|e| EditError::Bad {
                index,
                message: e.to_string(),
            })
    }

    /// A reflected relation by path, for an edit.
    fn edit_relation(&self, path: &str, index: usize) -> Result<RelationReflection, EditError> {
        self.components
            .relations
            .reflections()
            .find(|r| r.path == path)
            .ok_or_else(|| EditError::Bad {
                index,
                message: format!("no reflected relation `{path}`"),
            })
    }

    /// One pair's data, if the pair is there.
    fn pair_value(
        &self,
        relation: &RelationReflection,
        source: Entity,
        target: Entity,
    ) -> Option<Value> {
        (relation.pairs)(self, &[source])
            .into_iter()
            .find(|(_, t, _)| *t == target)
            .map(|(_, _, v)| v)
    }

    /// A component's value by name, if the entity has it.
    fn component_value(&self, entity: Entity, name: &str) -> Option<Value> {
        let (_, reflect) = self.reflected_component(name).ok()?;
        (reflect.get)(self, entity)
    }

    /// A reflected resource's value by schema name, if it's set.
    fn resource_value(&self, name: &str) -> Option<Value> {
        let reflect = self
            .reflected_resources
            .iter()
            .find(|r| (r.schema)().name == name)?;
        (reflect.get)(self)
    }

    /// Applies a transaction's edits in order, resolving entity names with `resolve` (live names:
    /// [`World::parse_entity`]). On a refusal, the edits before it are rolled back.
    pub fn apply_edits(
        &mut self,
        edits: &Json,
        resolve: &dyn Fn(&World, &str) -> Option<Entity>,
    ) -> Result<EditRecord, EditError> {
        let list = edits.as_array().ok_or_else(|| EditError::Bad {
            index: 0,
            message: "a transaction is a list of edits".to_owned(),
        })?;
        let mut record = EditRecord::default();
        for (index, edit) in list.iter().enumerate() {
            if let Err(error) = self.apply_one(edit, index, resolve, &mut record) {
                self.revert(&record);
                return Err(error);
            }
        }
        self.close(&mut record);
        Ok(record)
    }

    /// An entity named in an edit.
    fn named(
        &self,
        edit: &Json,
        key: &str,
        index: usize,
        resolve: &dyn Fn(&World, &str) -> Option<Entity>,
        record: &EditRecord,
    ) -> Result<Entity, EditError> {
        let name = text(edit, key, index)?;
        let found = match name.strip_prefix('$') {
            Some(n) => n
                .parse::<usize>()
                .ok()
                .and_then(|n| record.spawned.get(n).copied()),
            None => resolve(self, name),
        };
        found
            .filter(|e| self.contains(*e))
            .ok_or_else(|| EditError::Refused {
                index,
                message: format!("no live entity `{name}`"),
            })
    }

    /// Notes a component's value before its first touch.
    fn touch_component(&self, record: &mut EditRecord, entity: Entity, name: &str) {
        if !record
            .components
            .iter()
            .any(|t| t.key.0 == entity && t.key.1 == name)
        {
            record.components.push(Touched {
                key: (entity, name.to_owned()),
                before: self.component_value(entity, name),
                after: None,
            });
        }
    }

    fn apply_one(
        &mut self,
        edit: &Json,
        index: usize,
        resolve: &dyn Fn(&World, &str) -> Option<Entity>,
        record: &mut EditRecord,
    ) -> Result<(), EditError> {
        let refused = |message: String| EditError::Refused { index, message };
        let op = text(edit, "op", index)?;
        match op {
            "set" | "insert" => {
                let entity = self.named(edit, "entity", index, resolve, record)?;
                let name = text(edit, "component", index)?;
                let reflect = self.edit_component(name, index)?;
                if op == "set" && (reflect.get)(self, entity).is_none() {
                    return Err(refused(format!(
                        "{entity} has no `{name}` to set; `insert` adds one"
                    )));
                }
                let value = to_value(field(edit, "value", index)?, &(reflect.schema)().shape)
                    .and_then(|v| (reflect.check)(&v).map(|()| v))
                    .map_err(|e| refused(e.within(name).to_string()))?;
                self.touch_component(record, entity, name);
                (reflect.set)(self, entity, &value).map_err(|e| refused(e.to_string()))
            }
            "set_field" => {
                let entity = self.named(edit, "entity", index, resolve, record)?;
                let path = text(edit, "path", index)?;
                let (name, steps) = split_key(path).map_err(|e| EditError::Bad {
                    index,
                    message: e.to_string(),
                })?;
                let reflect = self.edit_component(name, index)?;
                let Some(mut value) = (reflect.get)(self, entity) else {
                    return Err(refused(format!("{entity} has no `{name}`")));
                };
                let shape = shape_at(&(reflect.schema)().shape, &steps, name)
                    .map_err(|e| refused(e.to_string()))?;
                let new = to_value(field(edit, "value", index)?, &shape)
                    .map_err(|e| refused(e.within(path).to_string()))?;
                if !set_at(&mut value, &steps, new) {
                    return Err(refused(format!("`{path}` isn't there on {entity}")));
                }
                (reflect.check)(&value).map_err(|e| refused(e.to_string()))?;
                self.touch_component(record, entity, name);
                (reflect.set)(self, entity, &value).map_err(|e| refused(e.to_string()))
            }
            "remove" => {
                let entity = self.named(edit, "entity", index, resolve, record)?;
                let name = text(edit, "component", index)?;
                let reflect = self.edit_component(name, index)?;
                let Some(remove) = reflect.remove else {
                    return Err(refused(format!("`{name}` can't be removed by an edit")));
                };
                if (reflect.get)(self, entity).is_none() {
                    return Err(refused(format!("{entity} has no `{name}` to remove")));
                }
                self.touch_component(record, entity, name);
                remove(self, entity);
                Ok(())
            }
            "spawn" => {
                let entity = self.spawn(());
                record.spawned.push(entity);
                let components = match edit.get("components") {
                    None => &[][..],
                    Some(c) => c.as_object().ok_or_else(|| EditError::Bad {
                        index,
                        message: "`components` is an object".to_owned(),
                    })?,
                };
                for (name, json) in components {
                    let reflect = self.edit_component(name, index)?;
                    let value = to_value(json, &(reflect.schema)().shape)
                        .and_then(|v| (reflect.check)(&v).map(|()| v))
                        .map_err(|e| refused(e.within(name).to_string()))?;
                    (reflect.set)(self, entity, &value).map_err(|e| refused(e.to_string()))?;
                }
                Ok(())
            }
            "spawn_template" => {
                let template = text(edit, "template", index)?;
                let count = edit
                    .get("count")
                    .map_or(Some(1), Json::as_u64)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| EditError::Bad {
                        index,
                        message: "`count` is a whole number".to_owned(),
                    })?;
                let made = self
                    .spawn_template(template, count)
                    .map_err(|e| refused(e.to_string()))?;
                record.spawned.extend(made);
                Ok(())
            }
            "despawn" => {
                let entity = self.named(edit, "entity", index, resolve, record)?;
                let mut components = Vec::new();
                for id in self.listed_components(entity) {
                    let info = self.components.info(id);
                    if let Some(reflect) = info.reflect
                        && let Some(value) = (reflect.get)(self, entity)
                    {
                        components.push((info.short_name(), value));
                    }
                }
                let everyone: Vec<Entity> = self.every_entity();
                let mut pairs = Vec::new();
                for relation in self.components.relations.reflections() {
                    for (source, target, data) in (relation.pairs)(self, &everyone) {
                        if source == entity || target == entity {
                            pairs.push((relation.path, source, target, data));
                        }
                    }
                }
                if !self.despawn(entity) {
                    return Err(refused(format!("{entity} wasn't despawned")));
                }
                record.despawned.push(Despawned {
                    entity,
                    components,
                    pairs,
                });
                Ok(())
            }
            "relate" | "unrelate" => {
                let path = text(edit, "relation", index)?;
                let relation = self.edit_relation(path, index)?;
                let source = self.named(edit, "source", index, resolve, record)?;
                let target = self.named(edit, "target", index, resolve, record)?;
                if !record
                    .pairs
                    .iter()
                    .any(|t| t.key == (relation.path, source, target))
                {
                    record.pairs.push(Touched {
                        key: (relation.path, source, target),
                        before: self.pair_value(&relation, source, target),
                        after: None,
                    });
                }
                if op == "relate" {
                    let data =
                        to_value(field(edit, "data", index)?, &(relation.data_schema)().shape)
                            .map_err(|e| refused(e.to_string()))?;
                    (relation.set_pair)(self, source, target, &data)
                        .map_err(|e| refused(e.to_string()))
                } else if (relation.unset_pair)(self, source, target) {
                    Ok(())
                } else {
                    Err(refused(format!(
                        "there's no ({path}, {target}) on {source}"
                    )))
                }
            }
            "set_resource" => {
                let name = text(edit, "resource", index)?;
                let reflect = self
                    .reflected_resources
                    .iter()
                    .find(|r| (r.schema)().name == name)
                    .copied()
                    .ok_or_else(|| EditError::Bad {
                        index,
                        message: format!("no reflected resource `{name}`"),
                    })?;
                let value = to_value(field(edit, "value", index)?, &(reflect.schema)().shape)
                    .map_err(|e| refused(e.within(name).to_string()))?;
                if !record.resources.iter().any(|t| t.key == name) {
                    record.resources.push(Touched {
                        key: name.to_owned(),
                        before: (reflect.get)(self),
                        after: None,
                    });
                }
                (reflect.set)(self, &value).map_err(|e| refused(e.to_string()))
            }
            other => Err(EditError::Bad {
                index,
                message: format!(
                    "no edit `{other}`; there are set, set_field, insert, remove, spawn, spawn_template, despawn, relate, unrelate and set_resource"
                ),
            }),
        }
    }

    /// Notes every touched value as it stands after the transaction.
    fn close(&self, record: &mut EditRecord) {
        for t in &mut record.components {
            t.after = self.component_value(t.key.0, &t.key.1);
        }
        for t in &mut record.resources {
            t.after = self.resource_value(&t.key);
        }
        for t in &mut record.pairs {
            t.after = self
                .components
                .relations
                .reflections()
                .find(|r| r.path == t.key.0)
                .and_then(|r| self.pair_value(&r, t.key.1, t.key.2));
        }
    }

    /// Puts back every value a record touched, newest first, with no checks. Returns the handles
    /// despawned entities came back as.
    fn revert(&mut self, record: &EditRecord) -> Vec<(Entity, Entity)> {
        // Despawned entities come back first, under new handles, so pairs can name them.
        let mut back: Vec<(Entity, Entity)> = Vec::new();
        for gone in record.despawned.iter().rev() {
            let entity = self.spawn(());
            for (name, value) in &gone.components {
                if let Ok((_, reflect)) = self.reflected_component(name) {
                    let _ = (reflect.set)(self, entity, value);
                }
            }
            back.push((gone.entity, entity));
        }
        let now = |e: Entity| {
            back.iter()
                .find(|(old, _)| *old == e)
                .map_or(e, |(_, new)| *new)
        };
        for gone in &record.despawned {
            for (path, source, target, data) in &gone.pairs {
                let found = self
                    .components
                    .relations
                    .reflections()
                    .find(|r| r.path == *path);
                if let Some(relation) = found {
                    let _ = (relation.set_pair)(self, now(*source), now(*target), data);
                }
            }
        }
        for t in record.pairs.iter().rev() {
            let Some(relation) = self
                .components
                .relations
                .reflections()
                .find(|r| r.path == t.key.0)
            else {
                continue;
            };
            let (source, target) = (now(t.key.1), now(t.key.2));
            match &t.before {
                Some(data) => {
                    let _ = (relation.set_pair)(self, source, target, data);
                }
                None => {
                    (relation.unset_pair)(self, source, target);
                }
            }
        }
        for t in record.components.iter().rev() {
            let entity = now(t.key.0);
            let Ok((_, reflect)) = self.reflected_component(&t.key.1) else {
                continue;
            };
            match &t.before {
                Some(value) => {
                    let _ = (reflect.set)(self, entity, value);
                }
                None => {
                    if let Some(remove) = reflect.remove {
                        remove(self, entity);
                    }
                }
            }
        }
        for t in record.resources.iter().rev() {
            if let (Some(value), Some(reflect)) = (
                &t.before,
                self.reflected_resources
                    .iter()
                    .find(|r| (r.schema)().name == t.key)
                    .copied(),
            ) {
                let _ = (reflect.set)(self, value);
            }
        }
        for entity in record.spawned.iter().rev() {
            self.despawn(*entity);
        }
        back
    }

    /// Undoes a transaction: refused, naming the first conflict, if anything it touched has changed
    /// since. Returns the handles despawned entities came back as, (old, new).
    pub fn undo_edits(&mut self, record: &EditRecord) -> Result<Vec<(Entity, Entity)>, EditError> {
        for e in &record.spawned {
            if !self.contains(*e) {
                return Err(EditError::Conflict {
                    message: format!("{e}, which it spawned, was despawned and"),
                });
            }
        }
        for t in &record.components {
            if record.spawned.contains(&t.key.0) {
                continue;
            }
            if self.component_value(t.key.0, &t.key.1) != t.after {
                return Err(EditError::Conflict {
                    message: format!("`{}` on {}", t.key.1, t.key.0),
                });
            }
        }
        for t in &record.resources {
            if self.resource_value(&t.key) != t.after {
                return Err(EditError::Conflict {
                    message: format!("resource `{}`", t.key),
                });
            }
        }
        for t in &record.pairs {
            let now = self
                .components
                .relations
                .reflections()
                .find(|r| r.path == t.key.0)
                .and_then(|r| self.pair_value(&r, t.key.1, t.key.2));
            if now != t.after {
                return Err(EditError::Conflict {
                    message: format!("pair ({}, {}) on {}", t.key.0, t.key.2, t.key.1),
                });
            }
        }
        Ok(self.revert(record))
    }

    /// A transaction's dry run: the live world copied into a scratch world, the edits applied there,
    /// and the diff of before and after, the live world untouched. Live entities keep their names in
    /// the diff; ones the edits spawned are named `new <handle>`. A [`PreviewJob`] run to the end.
    pub fn preview_edits(&self, edits: &Json) -> Result<String, EditError> {
        let mut job = self.start_preview(edits)?;
        loop {
            if let Some(done) = job.advance(&mut || true) {
                return done;
            }
        }
    }

    /// Starts a dry run to be built over several calls (`DECISIONS.md`, "ECS Phases 3 to 7 gate
    /// answers"): the world is captured now, so the preview answers for it as it is now, however it
    /// changes before the job is done.
    pub fn start_preview(&self, edits: &Json) -> Result<PreviewJob, EditError> {
        let mut copy = Snapshots::new(SnapshotConfig::default());
        copy.take(self);
        let mut scratch = self.empty_copy();
        let loader = copy
            .begin_restore(0, &mut scratch)
            .map_err(|e| scratch_failed(&e))?;
        // A restore spawns the live entities in storage order, into a fresh world, so the nth live
        // entity is the scratch world's index n.
        let live = self.every_entity();
        let index_of = live
            .iter()
            .enumerate()
            .map(|(i, e)| (e.to_bits(), u32::try_from(i).expect("under 2^32 entities")))
            .collect();
        Ok(PreviewJob {
            edits: edits.clone(),
            live,
            index_of,
            scratch,
            loader,
            done: false,
        })
    }
}

fn scratch_failed(error: &crate::save::LoadError) -> EditError {
    EditError::Refused {
        index: 0,
        message: format!("the scratch copy failed: {error}"),
    }
}

/// A transaction's dry run in progress ([`World::start_preview`]): its scratch copy is built a chunk
/// at a time, then the edits are applied there and diffed. It holds its own copy, so the live world
/// can change, or be borrowed, between calls.
pub struct PreviewJob {
    edits: Json,
    /// The live entities when the preview was asked, in storage order.
    live: Vec<Entity>,
    /// Each of them by its bits: where it sits in `live`, and so its scratch index.
    index_of: crate::fast_hash::FastMap<u64, u32>,
    scratch: World,
    loader: crate::save::Loader,
    done: bool,
}

impl std::fmt::Debug for PreviewJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewJob")
            .field("entities", &self.live.len())
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

impl PreviewJob {
    /// Builds more of the scratch copy, a chunk at least, while `keep_going` says to. Once it's
    /// whole, applies the edits and gives the diff. `None` until then, and once it has given it.
    pub fn advance(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<String, EditError>> {
        if self.done {
            return None;
        }
        match self.loader.advance(&mut self.scratch, keep_going) {
            Ok(false) => return None,
            Ok(true) => {}
            Err(e) => {
                self.done = true;
                return Some(Err(scratch_failed(&e)));
            }
        }
        self.done = true;
        Some(self.finish())
    }

    /// The edits applied to the whole scratch copy, and the diff. Names are read as the world was when
    /// the preview was asked: a handle by its place among the live entities then, a stable id by the
    /// copy, which holds the same ids.
    fn finish(&mut self) -> Result<String, EditError> {
        let index_of = &self.index_of;
        let to_scratch = |world: &World, name: &str| {
            let scratch = if name.len() == 32 && name.chars().all(|c| c.is_ascii_hexdigit()) {
                world.find_stable(crate::reflect::StableId(
                    u128::from_str_radix(name, 16).ok()?,
                ))?
            } else {
                let (index, generation) = name.split_once('v')?;
                let bits = u64::from(index.parse::<u32>().ok()?)
                    | (u64::from(generation.parse::<u32>().ok()?) << 32);
                Entity::from_bits(u64::from(*index_of.get(&bits)?))
            };
            world.contains(scratch).then_some(scratch)
        };
        let mut steps = Snapshots::new(SnapshotConfig::default());
        steps.take(&self.scratch);
        self.scratch.apply_edits(&self.edits, &to_scratch)?;
        steps.take(&self.scratch);
        let live = &self.live;
        let rename = |bits: u64| {
            let e = Entity::from_bits(bits);
            match usize::try_from(e.index()).ok().and_then(|i| live.get(i)) {
                Some(l) if e.generation() == 0 => l.to_string(),
                _ => format!("new {e}"),
            }
        };
        steps
            .diff_renamed(0, 1, &self.scratch, &rename)
            .map_err(|e| EditError::Refused {
                index: 0,
                message: e.to_string(),
            })
    }
}
