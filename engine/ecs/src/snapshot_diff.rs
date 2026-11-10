//! The JSON diff between two snapshots, for agents (`DECISIONS.md`, "ECS snapshot diff, step 8").
//!
//! `{"from", "to", "spawned", "despawned", "changed", "relations": {"added", "removed", "changed"},
//! "resources", "signals": {"sent", "delivered"}}`. A changed component lists only the fields that
//! differ, each by its path (`current`, `stats.max`, `tags[1]`) with both values; a component added or
//! removed is given whole. An entity is named by its stable id when it has one, else by its handle.
//! Every list is sorted, so the same diff is the same text.

use crate::json::{to_json, write_str};
use crate::reflect::{Reflect, Shape, StableId, StableTypeId, Value};
use crate::save::LoadError;
use crate::snapshot::{
    ChunkRecord, RelationRecord, ResourceRecord, SignalRecord, Snapshots, SparseRecord,
};
use crate::world::World;
use std::collections::BTreeMap;

/// One snapshot's world, as the diff reads it.
struct State {
    /// Each entity's reflected components, by the registry's component order.
    entities: BTreeMap<u64, BTreeMap<u32, Value>>,
    /// Entities' stable ids, as their hex text.
    stable: BTreeMap<u64, String>,
    relations: BTreeMap<&'static str, BTreeMap<(u64, u64), Value>>,
    resources: BTreeMap<StableTypeId, Value>,
    signals: Vec<SignalRecord>,
}

/// A snapshot as the diff reads it: the base before it with every delta up to it laid over, by
/// reference, so nothing is copied and a record both sides took from the same snapshot is the same
/// record.
struct Merged<'a> {
    chunks: BTreeMap<(u32, u32), &'a ChunkRecord>,
    sparse: BTreeMap<StableTypeId, &'a SparseRecord>,
    relations: BTreeMap<&'static str, &'a RelationRecord>,
    resources: BTreeMap<StableTypeId, &'a ResourceRecord>,
    signals: &'a [SignalRecord],
}

impl Snapshots {
    fn merged_view(&self, index: usize) -> Merged<'_> {
        let base = (0..=index)
            .rev()
            .find(|i| self.get(*i).expect("in the list").is_base())
            .expect("the first snapshot is a base");
        let mut view = Merged {
            chunks: BTreeMap::new(),
            sparse: BTreeMap::new(),
            relations: BTreeMap::new(),
            resources: BTreeMap::new(),
            signals: &self.get(index).expect("in the list").signals,
        };
        for i in base..=index {
            let snapshot = self.get(i).expect("in the list");
            for c in &snapshot.chunks {
                view.chunks.insert((c.archetype, c.chunk), c);
            }
            for r in &snapshot.sparse {
                view.sparse.insert(r.stable_id, r);
            }
            for r in &snapshot.relations {
                view.relations.insert(r.path, r);
            }
            for r in &snapshot.resources {
                view.resources.insert(r.stable_id, r);
            }
        }
        view
    }
}

/// Whether two chunk records differ: the same record taken by both sides can't.
fn differs(a: &ChunkRecord, b: Option<&&ChunkRecord>) -> bool {
    b.is_none_or(|b| !std::ptr::eq(a, *b) && a != *b)
}

impl State {
    /// The state a snapshot holds, reading only the chunks `keep` passes: those the other snapshot
    /// holds differently, since a chunk held the same in both can't differ.
    fn of(
        snapshot: &Merged<'_>,
        registry: &World,
        keep: &dyn Fn(&ChunkRecord) -> bool,
    ) -> Result<State, LoadError> {
        let stable_id = <StableId as Reflect>::schema().stable_id();
        let order = |id: StableTypeId| {
            registry
                .components
                .by_stable_id(id)
                .map(|c| c.index())
                .ok_or_else(|| LoadError::UnknownType {
                    path: format!("stable id {:016x}", id.0),
                })
        };
        let mut state = State {
            entities: BTreeMap::new(),
            stable: BTreeMap::new(),
            relations: BTreeMap::new(),
            resources: BTreeMap::new(),
            signals: snapshot.signals.to_vec(),
        };
        for chunk in snapshot.chunks.values().filter(|c| keep(c)) {
            for (row, entity) in chunk.entities.iter().enumerate() {
                let components = state.entities.entry(*entity).or_default();
                for column in &chunk.columns {
                    components.insert(order(column.stable_id)?, column.values[row].clone());
                }
            }
        }
        for sparse in snapshot.sparse.values() {
            for (entity, value, _) in &sparse.holders {
                if sparse.stable_id == stable_id {
                    if let Value::Str(hex) = value {
                        state.stable.insert(*entity, hex.clone());
                    }
                    continue;
                }
                state
                    .entities
                    .entry(*entity)
                    .or_default()
                    .insert(order(sparse.stable_id)?, value.clone());
            }
        }
        for relation in snapshot.relations.values() {
            let pairs = state.relations.entry(relation.path).or_default();
            for (source, target, data) in &relation.pairs {
                pairs.insert((*source, *target), data.clone());
            }
        }
        for resource in snapshot.resources.values() {
            state
                .resources
                .insert(resource.stable_id, resource.value.clone());
        }
        Ok(state)
    }
}

/// An entity's name: its stable id if either state gives one, else what `rename` calls it, else its
/// handle.
fn name(entity: u64, a: &State, b: &State, rename: Option<&dyn Fn(u64) -> String>) -> String {
    b.stable
        .get(&entity)
        .or_else(|| a.stable.get(&entity))
        .cloned()
        .unwrap_or_else(|| match rename {
            Some(rename) => rename(entity),
            None => crate::entity::Entity::from_bits(entity).to_string(),
        })
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    write_str(&mut out, text);
    out
}

/// The fields that differ between two values of one shape, by path, each with both values as JSON.
fn field_changes(path: &str, a: &Value, b: &Value, shape: &Shape, out: &mut Vec<String>) {
    if a == b {
        return;
    }
    let join = |name: &str| {
        if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}.{name}")
        }
    };
    match (a, b, shape) {
        (Value::Struct(fa), Value::Struct(fb), Shape::Struct { fields, .. })
            if !fields.is_empty() && fa.len() == fb.len() =>
        {
            for field in fields {
                let find = |values: &[(String, Value)]| {
                    values
                        .iter()
                        .find(|(n, _)| n == field.name)
                        .map(|(_, v)| v.clone())
                };
                if let (Some(va), Some(vb)) = (find(fa), find(fb)) {
                    field_changes(&join(field.name), &va, &vb, &field.shape, out);
                }
            }
        }
        (Value::List(la), Value::List(lb), Shape::List(inner) | Shape::Array(inner, _))
            if la.len() == lb.len() =>
        {
            for (i, (va, vb)) in la.iter().zip(lb).enumerate() {
                field_changes(&format!("{path}[{i}]"), va, vb, inner, out);
            }
        }
        (Value::List(la), Value::List(lb), Shape::Tuple(shapes)) if la.len() == lb.len() => {
            for (i, ((va, vb), s)) in la.iter().zip(lb).zip(shapes).enumerate() {
                field_changes(&format!("{path}[{i}]"), va, vb, s, out);
            }
        }
        _ => out.push(format!(
            "{{\"path\":{},\"from\":{},\"to\":{}}}",
            quoted(path),
            to_json(a, shape),
            to_json(b, shape)
        )),
    }
}

impl Snapshots {
    /// What changed from snapshot `from` to snapshot `to`, as JSON for agents. `registry` gives each
    /// type's name and schema: the world the snapshots came from, or one that registers its types.
    pub fn diff(&self, from: usize, to: usize, registry: &World) -> Result<String, LoadError> {
        self.diff_with(from, to, registry, None)
    }

    /// As [`Snapshots::diff`], naming entities with no stable id by `rename`, for a dry run in a
    /// scratch copy whose handles stand for another world's.
    pub(crate) fn diff_renamed(
        &self,
        from: usize,
        to: usize,
        registry: &World,
        rename: &dyn Fn(u64) -> String,
    ) -> Result<String, LoadError> {
        self.diff_with(from, to, registry, Some(rename))
    }

    fn diff_with(
        &self,
        from: usize,
        to: usize,
        registry: &World,
        rename: Option<&dyn Fn(u64) -> String>,
    ) -> Result<String, LoadError> {
        for index in [from, to] {
            if index >= self.len() {
                return Err(LoadError::NoSnapshot { index });
            }
        }
        let (before, after) = (self.merged_view(from), self.merged_view(to));
        let a = State::of(&before, registry, &|c| {
            differs(c, after.chunks.get(&(c.archetype, c.chunk)))
        })?;
        let b = State::of(&after, registry, &|c| {
            differs(c, before.chunks.get(&(c.archetype, c.chunk)))
        })?;
        let info = |index: u32| {
            let info = registry
                .components
                .info(crate::component::ComponentId::from_index(index));
            let reflect = info.reflect.expect("found by its stable id");
            (info.short_name(), (reflect.schema)().shape)
        };

        let mut spawned: Vec<(String, String)> = Vec::new();
        let mut despawned: Vec<String> = Vec::new();
        let mut changed: Vec<(String, u32, String)> = Vec::new();
        for (entity, components) in &b.entities {
            let named = name(*entity, &a, &b, rename);
            match a.entities.get(entity) {
                None => {
                    let parts: Vec<String> = components
                        .iter()
                        .map(|(index, value)| {
                            let (component, shape) = info(*index);
                            format!("{}:{}", quoted(&component), to_json(value, &shape))
                        })
                        .collect();
                    spawned.push((
                        named.clone(),
                        format!(
                            "{{\"entity\":{},\"components\":{{{}}}}}",
                            quoted(&named),
                            parts.join(",")
                        ),
                    ));
                }
                Some(before) => {
                    let indices: std::collections::BTreeSet<u32> =
                        before.keys().chain(components.keys()).copied().collect();
                    for index in indices {
                        let (component, shape) = info(index);
                        let head = format!(
                            "{{\"entity\":{},\"component\":{}",
                            quoted(&named),
                            quoted(&component)
                        );
                        let entry = match (before.get(&index), components.get(&index)) {
                            (Some(va), Some(vb)) => {
                                let mut fields = Vec::new();
                                field_changes("", va, vb, &shape, &mut fields);
                                if fields.is_empty() {
                                    continue;
                                }
                                format!("{head},\"fields\":[{}]}}", fields.join(","))
                            }
                            (None, Some(vb)) => {
                                format!("{head},\"added\":{}}}", to_json(vb, &shape))
                            }
                            (Some(va), None) => {
                                format!("{head},\"removed\":{}}}", to_json(va, &shape))
                            }
                            (None, None) => continue,
                        };
                        changed.push((named.clone(), index, entry));
                    }
                }
            }
        }
        for entity in a.entities.keys() {
            if !b.entities.contains_key(entity) {
                despawned.push(name(*entity, &a, &b, rename));
            }
        }
        spawned.sort();
        despawned.sort();
        changed.sort_by(|x, y| (&x.0, x.1).cmp(&(&y.0, y.1)));

        // Relations, by path, then pair names.
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut moved = Vec::new();
        let paths: std::collections::BTreeSet<&'static str> = a
            .relations
            .keys()
            .chain(b.relations.keys())
            .copied()
            .collect();
        let empty = BTreeMap::new();
        for path in paths {
            let shape = registry
                .components
                .relations
                .reflections()
                .find(|r| r.path == path)
                .map(|r| (r.data_schema)().shape)
                .ok_or_else(|| LoadError::UnknownType {
                    path: path.to_owned(),
                })?;
            let before = a.relations.get(path).unwrap_or(&empty);
            let after = b.relations.get(path).unwrap_or(&empty);
            let pair = |(source, target): (u64, u64)| {
                format!(
                    "{{\"relation\":{},\"source\":{},\"target\":{}",
                    quoted(path),
                    quoted(&name(source, &a, &b, rename)),
                    quoted(&name(target, &a, &b, rename))
                )
            };
            for (key, data) in after {
                match before.get(key) {
                    None => added.push(format!(
                        "{},\"data\":{}}}",
                        pair(*key),
                        to_json(data, &shape)
                    )),
                    Some(old) if old != data => moved.push(format!(
                        "{},\"from\":{},\"to\":{}}}",
                        pair(*key),
                        to_json(old, &shape),
                        to_json(data, &shape)
                    )),
                    Some(_) => {}
                }
            }
            for key in before.keys() {
                if !after.contains_key(key) {
                    removed.push(format!("{}}}", pair(*key)));
                }
            }
        }
        added.sort();
        removed.sort();
        moved.sort();

        // Resources, by name.
        let mut resources: Vec<(String, String)> = Vec::new();
        let ids: std::collections::BTreeSet<StableTypeId> = a
            .resources
            .keys()
            .chain(b.resources.keys())
            .copied()
            .collect();
        for id in ids {
            let schema = registry
                .reflected_resources
                .iter()
                .map(|r| (r.schema)())
                .find(|s| s.stable_id() == id)
                .ok_or_else(|| LoadError::UnknownType {
                    path: format!("stable id {:016x}", id.0),
                })?;
            let head = format!("{{\"resource\":{}", quoted(schema.name));
            let entry = match (a.resources.get(&id), b.resources.get(&id)) {
                (Some(va), Some(vb)) => {
                    let mut fields = Vec::new();
                    field_changes("", va, vb, &schema.shape, &mut fields);
                    if fields.is_empty() {
                        continue;
                    }
                    format!("{head},\"fields\":[{}]}}", fields.join(","))
                }
                (None, Some(vb)) => format!("{head},\"added\":{}}}", to_json(vb, &schema.shape)),
                (Some(va), None) => format!("{head},\"removed\":{}}}", to_json(va, &schema.shape)),
                (None, None) => continue,
            };
            resources.push((schema.name.to_owned(), entry));
        }
        resources.sort();

        // Signals: sent if only in the later snapshot, delivered if only in the earlier.
        let signal = |s: &SignalRecord| -> Result<(u64, String, String), LoadError> {
            let schema = registry
                .reflected_signals
                .iter()
                .map(|r| (r.schema)())
                .find(|schema| schema.stable_id() == s.stable_id)
                .ok_or_else(|| LoadError::UnknownType {
                    path: format!("stable id {:016x}", s.stable_id.0),
                })?;
            let entity = name(s.entity, &a, &b, rename);
            Ok((
                s.due,
                entity.clone(),
                format!(
                    "{{\"signal\":{},\"entity\":{},\"due\":{},\"payload\":{}}}",
                    quoted(schema.name),
                    quoted(&entity),
                    s.due,
                    to_json(&s.value, &schema.shape)
                ),
            ))
        };
        let mut sent = Vec::new();
        for s in &b.signals {
            if !a.signals.contains(s) {
                sent.push(signal(s)?);
            }
        }
        let mut delivered = Vec::new();
        for s in &a.signals {
            if !b.signals.contains(s) {
                delivered.push(signal(s)?);
            }
        }
        sent.sort();
        delivered.sort();

        let list = |items: Vec<String>| format!("[{}]", items.join(","));
        Ok(format!(
            "{{\"from\":{from},\"to\":{to},\"spawned\":{},\"despawned\":{},\"changed\":{},\"relations\":{{\"added\":{},\"removed\":{},\"changed\":{}}},\"resources\":{},\"signals\":{{\"sent\":{},\"delivered\":{}}}}}",
            list(spawned.into_iter().map(|(_, s)| s).collect()),
            list(despawned.iter().map(|d| quoted(d)).collect()),
            list(changed.into_iter().map(|(_, _, c)| c).collect()),
            list(added),
            list(removed),
            list(moved),
            list(resources.into_iter().map(|(_, r)| r).collect()),
            list(sent.into_iter().map(|(_, _, s)| s).collect()),
            list(delivered.into_iter().map(|(_, _, s)| s).collect()),
        ))
    }
}
