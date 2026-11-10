//! The world as agents read it (`DECISIONS.md`, "ECS Phase 4 plan" step 2 and "ECS agent service, Phase
//! 4 steps 1 and 2"): every type's schema, a query's rows a page at a time with fields picked by path,
//! and one entity with its relationships. Each is JSON text, as `entity_json` is.

use crate::dsl::{DslQuery, short_name};
use crate::entity::Entity;
use crate::json::{quote, schema, to_json};
use crate::reflect::{ReflectError, StableId, Value};
use crate::template::{Step, shape_at, split_key};
use crate::world::World;

/// Why a query's rows couldn't be read.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectError {
    /// The query's text didn't parse or run.
    Query { message: String },
    /// A field path names no field, or a component no one has registered.
    Field { path: String, error: ReflectError },
}

impl std::fmt::Display for InspectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InspectError::Query { message } => write!(f, "the query: {message}"),
            InspectError::Field { path, error } => write!(f, "field `{path}`: {error}"),
        }
    }
}

impl std::error::Error for InspectError {}

/// The value at `steps` below `value`, if it's there.
fn value_at<'a>(value: &'a Value, steps: &[Step]) -> Option<&'a Value> {
    let Some((first, rest)) = steps.split_first() else {
        return Some(value);
    };
    let inner = match (value, first) {
        (Value::Struct(fields), Step::Field(name)) => {
            fields.iter().find(|(n, _)| n == name).map(|(_, v)| v)?
        }
        (Value::List(items), Step::Index(i)) => items.get(*i)?,
        _ => return None,
    };
    value_at(inner, rest)
}

/// A field asked for: its component's name, the path below it as written, the steps, and the shape
/// there.
struct Picked {
    component: String,
    below: String,
    steps: Vec<Step>,
    shape: crate::reflect::Shape,
}

impl World {
    /// Every component, resource and relation a game registered (not the engine's own), by name, with
    /// whether it's reflected: `{"components": [{"name", "reflected", "kind", "sparse"}], "resources":
    /// [{"name", "reflected"}], "relations": [{"name", "reflected"}]}`.
    pub fn schema_list_json(&self) -> String {
        let components: Vec<String> = self
            .components
            .ids()
            .map(|id| self.components.info(id))
            .filter(|info| info.kind != Some("Pair") && !info.name.starts_with("engine_ecs::"))
            .map(|info| {
                format!(
                    "{{\"name\":{},\"reflected\":{},\"kind\":{},\"sparse\":{}}}",
                    quote(&info.short_name()),
                    info.reflect.is_some(),
                    info.kind.map_or("null".to_owned(), quote),
                    info.sparse
                )
            })
            .collect();
        let mut resources: Vec<String> = Vec::new();
        for (type_id, name) in self.resources.names() {
            if name.starts_with("engine_ecs::") {
                continue;
            }
            let reflected = self
                .reflected_resources
                .iter()
                .find(|r| r.type_id == *type_id);
            let shown =
                reflected.map_or_else(|| short_name(name), |r| (r.schema)().name.to_owned());
            resources.push(format!(
                "{{\"name\":{},\"reflected\":{}}}",
                quote(&shown),
                reflected.is_some()
            ));
        }
        let mut relations: Vec<String> = self
            .components
            .relations
            .reflections()
            .map(|r| format!("{{\"name\":{},\"reflected\":true}}", quote(r.path)))
            .collect();
        relations.extend(
            self.components
                .relations
                .unreflected_names()
                .into_iter()
                .map(|name| {
                    format!(
                        "{{\"name\":{},\"reflected\":false}}",
                        quote(&short_name(name))
                    )
                }),
        );
        format!(
            "{{\"components\":[{}],\"resources\":[{}],\"relations\":[{}]}}",
            components.join(","),
            resources.join(","),
            relations.join(",")
        )
    }

    /// One type's JSON Schema, by name: a component (short or full), a reflected resource (its schema
    /// name) or a reflected relation's data (its path).
    pub fn schema_json(&self, name: &str) -> Option<String> {
        if let Some(found) = self.json_schema(name) {
            return Some(found);
        }
        if let Some(resource) = self
            .reflected_resources
            .iter()
            .map(|r| (r.schema)())
            .find(|s| s.name == name || s.path == name)
        {
            return Some(schema(&resource));
        }
        self.components
            .relations
            .reflections()
            .find(|r| r.path == name)
            .map(|r| schema(&(r.data_schema)()))
    }

    /// Text naming an entity, as `12v0` or a 32-digit stable id, read back to the live entity it names.
    pub fn parse_entity(&self, text: &str) -> Option<Entity> {
        if text.len() == 32 && text.chars().all(|c| c.is_ascii_hexdigit()) {
            return self.find_stable(StableId(u128::from_str_radix(text, 16).ok()?));
        }
        let (index, generation) = text.split_once('v')?;
        let entity = Entity::from_bits(
            u64::from(index.parse::<u32>().ok()?)
                | (u64::from(generation.parse::<u32>().ok()?) << 32),
        );
        self.contains(entity).then_some(entity)
    }

    /// Every live entity, in storage order.
    pub(crate) fn every_entity(&self) -> Vec<Entity> {
        self.archetypes
            .iter()
            .flat_map(|a| {
                a.chunks()
                    .iter()
                    .flat_map(|c| c.entities(a.layout()).to_vec())
            })
            .collect()
    }

    /// One entity as `entity_json` gives it, with its reflected relationships both ways:
    /// `"relations": {"out": [{"relation", "target", "data"}], "in": [{"relation", "source", "data"}]}`.
    pub fn entity_get_json(&self, entity: Entity) -> Option<String> {
        let base = self.entity_json(entity)?;
        let everyone = self.every_entity();
        let mut out = Vec::new();
        let mut into = Vec::new();
        for reflect in self.components.relations.reflections() {
            let shape = (reflect.data_schema)().shape;
            for (source, target, data) in (reflect.pairs)(self, &everyone) {
                if source == entity {
                    out.push(format!(
                        "{{\"relation\":{},\"target\":{},\"data\":{}}}",
                        quote(reflect.path),
                        quote(&target.to_string()),
                        to_json(&data, &shape)
                    ));
                }
                if target == entity {
                    into.push(format!(
                        "{{\"relation\":{},\"source\":{},\"data\":{}}}",
                        quote(reflect.path),
                        quote(&source.to_string()),
                        to_json(&data, &shape)
                    ));
                }
            }
        }
        let open = base.strip_suffix('}').expect("entity JSON is an object");
        Some(format!(
            "{open},\"relations\":{{\"out\":[{}],\"in\":[{}]}}}}",
            out.join(","),
            into.join(",")
        ))
    }

    /// A page of a query's rows: `{"total", "next", "rows": [{"entity", "stable_id"?, "components"}]}`.
    /// `next` is the offset of the following page, as text, or null after the last. With no `fields`,
    /// each row has every reflected component the entity has; with them, only those fields, by path
    /// (`Pos.x`, `Bag.items[2]`, or a whole component), under their components.
    pub fn query_json(
        &self,
        query: &str,
        fields: &[String],
        offset: usize,
        limit: usize,
    ) -> Result<String, InspectError> {
        let parsed = DslQuery::parse(self, query).map_err(|e| InspectError::Query {
            message: e.to_string(),
        })?;
        let entities = parsed.try_entities(self).map_err(|e| InspectError::Query {
            message: e.to_string(),
        })?;
        let picked = self.pick(fields)?;
        let total = entities.len();
        let start = offset.min(total);
        let end = (offset + limit).min(total);
        let rows: Vec<String> = entities[start..end]
            .iter()
            .map(|e| self.row_json(*e, &picked))
            .collect();
        let next = if end < total {
            quote(&end.to_string())
        } else {
            "null".to_owned()
        };
        Ok(format!(
            "{{\"total\":{total},\"next\":{next},\"rows\":[{}]}}",
            rows.join(",")
        ))
    }

    /// Each field path read against the registry: its component, the path below it and its shape.
    fn pick(&self, fields: &[String]) -> Result<Vec<Picked>, InspectError> {
        let mut picked = Vec::new();
        for path in fields {
            let field = |error| InspectError::Field {
                path: path.clone(),
                error,
            };
            let (component, steps) = split_key(path).map_err(field)?;
            let (_, reflect) = self.reflected_component(component).map_err(field)?;
            let shape = shape_at(&(reflect.schema)().shape, &steps, component).map_err(field)?;
            picked.push(Picked {
                component: component.to_owned(),
                below: path[component.len()..].trim_start_matches('.').to_owned(),
                steps,
                shape,
            });
        }
        Ok(picked)
    }

    /// The rows of these entities as a JSON list, each as a query's page gives it, fields picked by
    /// path as there. A dead entity is left out.
    pub fn rows_json(
        &self,
        entities: &[Entity],
        fields: &[String],
    ) -> Result<String, InspectError> {
        let picked = self.pick(fields)?;
        let rows: Vec<String> = entities
            .iter()
            .filter(|e| self.contains(**e))
            .map(|e| self.row_json(*e, &picked))
            .collect();
        Ok(format!("[{}]", rows.join(",")))
    }

    /// The rows of these entities, one JSON object each, fields picked once for them all. A dead
    /// entity is left out.
    pub fn rows_each(
        &self,
        entities: &[Entity],
        fields: &[String],
    ) -> Result<Vec<(Entity, String)>, InspectError> {
        let picked = self.pick(fields)?;
        Ok(entities
            .iter()
            .filter(|e| self.contains(**e))
            .map(|e| (*e, self.row_json(*e, &picked)))
            .collect())
    }

    /// One row of a query's page.
    fn row_json(&self, entity: Entity, picked: &[Picked]) -> String {
        let mut out = format!("{{\"entity\":{}", quote(&entity.to_string()));
        if let Some(id) = self.stable_id(entity) {
            out.push_str(&format!(
                ",\"stable_id\":{}",
                quote(&format!("{:032x}", id.0))
            ));
        }
        // Each component's whole value, or the fields picked below it.
        let mut components: Vec<(String, Option<String>, Vec<String>)> = Vec::new();
        if picked.is_empty() {
            for id in self.listed_components(entity) {
                let info = self.components.info(id);
                let Some(reflect) = info.reflect else {
                    continue;
                };
                if let Some(value) = (reflect.get)(self, entity) {
                    let whole = to_json(&value, &(reflect.schema)().shape);
                    components.push((info.short_name(), Some(whole), Vec::new()));
                }
            }
        } else {
            for p in picked {
                let Ok(value) = self.value(entity, &p.component) else {
                    continue;
                };
                let Some(at) = value_at(&value, &p.steps) else {
                    continue;
                };
                let text = to_json(at, &p.shape);
                let slot = match components.iter().position(|(c, _, _)| *c == p.component) {
                    Some(i) => i,
                    None => {
                        components.push((p.component.clone(), None, Vec::new()));
                        components.len() - 1
                    }
                };
                if p.below.is_empty() {
                    components[slot].1 = Some(text);
                } else {
                    components[slot]
                        .2
                        .push(format!("{}:{text}", quote(&p.below)));
                }
            }
        }
        let members: Vec<String> = components
            .into_iter()
            .map(|(name, whole, fields)| {
                // A whole value wins over fields of the same component.
                let body = whole.unwrap_or_else(|| format!("{{{}}}", fields.join(",")));
                format!("{}:{body}", quote(&name))
            })
            .collect();
        out.push_str(&format!(",\"components\":{{{}}}}}", members.join(",")));
        out
    }
}
