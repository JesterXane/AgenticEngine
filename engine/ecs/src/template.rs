//! Traits and templates as JSON data (`DECISIONS.md`, "ECS templates, step 10").
//!
//! A trait gives components with whole default values, and names the systems that act on them. A
//! template lists traits, can inherit from a parent template, and overrides single fields by path
//! (`"Health.max": 80`). Both load from JSON documents, each a list of named entries; loading a name
//! that exists replaces it, and every template recompiles. A load that would leave anything invalid
//! changes nothing. Templates are data, separate from `IsA` prefabs: a template is not an entity.

use crate::component::{ComponentId, Components};
use crate::json::{Json, JsonError, parse, to_json, to_value, write_str};
use crate::reflect::{ReflectError, Shape, Value};
use crate::world::World;
use std::collections::BTreeMap;

/// What's wrong with a trait or template document, or a template that won't compile.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateError {
    /// The text isn't JSON.
    Json(JsonError),
    /// The document isn't a list of entries with known keys: the entry, if it named itself.
    Shape {
        entry: Option<String>,
        message: String,
    },
    /// A document names one entry twice.
    Repeated { name: String },
    /// A component or override in an entry doesn't fit, with its path.
    Value { entry: String, error: ReflectError },
    /// A component of a kind a template can't give: shared, const-shared or per-chunk.
    Kind { entry: String, component: String },
    /// A template lists a trait that isn't loaded.
    UnknownTrait { template: String, name: String },
    /// A template's parent isn't loaded.
    UnknownParent { template: String, parent: String },
    /// Templates that are each other's ancestors, by name.
    Cycle { templates: Vec<String> },
    /// Two traits of one template give the same component.
    Conflict {
        template: String,
        component: String,
        traits: (String, String),
    },
    /// A template overrides a component none of its traits gives.
    NotGiven { template: String, path: String },
    /// No template has this name.
    UnknownTemplate { name: String },
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TemplateError::Json(error) => write!(f, "{error}"),
            TemplateError::Shape {
                entry: Some(entry),
                message,
            } => write!(f, "`{entry}`: {message}"),
            TemplateError::Shape {
                entry: None,
                message,
            } => write!(f, "{message}"),
            TemplateError::Repeated { name } => write!(f, "`{name}` is given twice"),
            TemplateError::Value { entry, error } => write!(f, "`{entry}`: {error}"),
            TemplateError::Kind { entry, component } => write!(
                f,
                "`{entry}`: a template can't give `{component}`, a shared, const-shared or per-chunk component"
            ),
            TemplateError::UnknownTrait { template, name } => {
                write!(
                    f,
                    "template `{template}` lists `{name}`, which isn't a loaded trait"
                )
            }
            TemplateError::UnknownParent { template, parent } => {
                write!(f, "template `{template}`'s parent `{parent}` isn't loaded")
            }
            TemplateError::Cycle { templates } => {
                write!(
                    f,
                    "templates {} are each other's ancestors",
                    templates.join(", ")
                )
            }
            TemplateError::Conflict {
                template,
                component,
                traits: (a, b),
            } => write!(
                f,
                "template `{template}`: traits `{a}` and `{b}` both give `{component}`"
            ),
            TemplateError::UnknownTemplate { name } => write!(f, "no template is named `{name}`"),
            TemplateError::NotGiven { template, path } => write!(
                f,
                "template `{template}` overrides `{path}`, but none of its traits gives that component"
            ),
        }
    }
}

impl std::error::Error for TemplateError {}

/// One step of an override's path below its component.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Field(String),
    Index(usize),
}

/// A loaded trait: its components' defaults, in the order given, and its systems' names.
#[derive(Clone, Debug)]
struct TraitDef {
    components: Vec<(ComponentId, Value)>,
    systems: Vec<String>,
}

/// One field a template overrides: its key as written, its component, the path below it, and the
/// value with the field's shape.
#[derive(Clone, Debug)]
struct Override {
    key: String,
    component: ComponentId,
    steps: Vec<Step>,
    value: Value,
    shape: Shape,
}

/// A loaded template, as written.
#[derive(Clone, Debug)]
struct TemplateDef {
    parent: Option<String>,
    traits: Vec<String>,
    overrides: Vec<Override>,
}

/// A template compiled: every trait it gets, its parent's first, and each component's value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Compiled {
    pub(crate) traits: Vec<String>,
    pub(crate) components: Vec<(ComponentId, Value)>,
}

/// A world's loaded traits and templates, and each template compiled.
#[derive(Clone, Debug, Default)]
pub(crate) struct Templates {
    traits: BTreeMap<String, TraitDef>,
    templates: BTreeMap<String, TemplateDef>,
    pub(crate) compiled: BTreeMap<String, Compiled>,
}

impl Templates {
    /// Each loaded trait's systems, as (trait, system), traits in name order.
    pub(crate) fn listed_systems(&self) -> Vec<(&str, &str)> {
        self.traits
            .iter()
            .flat_map(|(name, t)| t.systems.iter().map(move |s| (name.as_str(), s.as_str())))
            .collect()
    }

    /// Every template compiled, in name order, or the first that won't.
    fn compile_all(
        &self,
        components: &Components,
    ) -> Result<BTreeMap<String, Compiled>, TemplateError> {
        self.templates
            .keys()
            .map(|name| Ok((name.clone(), self.compile(name, components)?)))
            .collect()
    }

    fn compile(&self, name: &str, components: &Components) -> Result<Compiled, TemplateError> {
        // The chain from this template up to its root.
        let mut chain: Vec<&str> = vec![name];
        loop {
            let last = *chain.last().expect("starts with one");
            let Some(parent) = self.templates[last].parent.as_deref() else {
                break;
            };
            if let Some(at) = chain.iter().position(|n| *n == parent) {
                let mut templates: Vec<String> =
                    chain[at..].iter().map(|n| (*n).to_owned()).collect();
                templates.sort();
                return Err(TemplateError::Cycle { templates });
            }
            if !self.templates.contains_key(parent) {
                return Err(TemplateError::UnknownParent {
                    template: last.to_owned(),
                    parent: parent.to_owned(),
                });
            }
            chain.push(parent);
        }
        chain.reverse();

        let mut traits: Vec<String> = Vec::new();
        for template in &chain {
            for t in &self.templates[*template].traits {
                if !self.traits.contains_key(t) {
                    return Err(TemplateError::UnknownTrait {
                        template: (*template).to_owned(),
                        name: t.clone(),
                    });
                }
                if !traits.contains(t) {
                    traits.push(t.clone());
                }
            }
        }

        let mut given: Vec<(ComponentId, Value, String)> = Vec::new();
        for t in &traits {
            for (id, value) in &self.traits[t].components {
                if let Some((_, _, first)) = given.iter().find(|(g, _, _)| g == id) {
                    return Err(TemplateError::Conflict {
                        template: name.to_owned(),
                        component: components.info(*id).short_name(),
                        traits: (first.clone(), t.clone()),
                    });
                }
                given.push((*id, value.clone(), t.clone()));
            }
        }

        for template in &chain {
            for o in &self.templates[*template].overrides {
                let Some((_, value, _)) = given.iter_mut().find(|(g, _, _)| *g == o.component)
                else {
                    return Err(TemplateError::NotGiven {
                        template: (*template).to_owned(),
                        path: o.key.clone(),
                    });
                };
                if !set_at(value, &o.steps, o.value.clone()) {
                    return Err(TemplateError::Value {
                        entry: (*template).to_owned(),
                        error: ReflectError::Missing {
                            path: o.key.clone(),
                        },
                    });
                }
            }
        }

        Ok(Compiled {
            traits,
            components: given.into_iter().map(|(id, v, _)| (id, v)).collect(),
        })
    }
}

/// Sets the value at `steps` below `value`; false if a list is too short to hold the index.
pub(crate) fn set_at(value: &mut Value, steps: &[Step], new: Value) -> bool {
    let Some((first, rest)) = steps.split_first() else {
        *value = new;
        return true;
    };
    match (value, first) {
        (Value::Struct(fields), Step::Field(name)) => {
            match fields.iter_mut().find(|(n, _)| n == name) {
                Some((_, inner)) => set_at(inner, rest, new),
                None => false,
            }
        }
        (Value::List(items), Step::Index(i)) => match items.get_mut(*i) {
            Some(inner) => set_at(inner, rest, new),
            None => false,
        },
        _ => false,
    }
}

/// An override's key split into its component's name and the steps below it: `Health.max` is
/// `Health` and `max`, `Bag.items[2]` is `Bag`, `items` and 2.
pub(crate) fn split_key(key: &str) -> Result<(&str, Vec<Step>), ReflectError> {
    let end = key.find(['.', '[']).unwrap_or(key.len());
    let (name, mut rest) = key.split_at(end);
    let bad = || ReflectError::Mismatch {
        path: key.to_owned(),
        expected: "a path such as `Health.max` or `Bag.items[2]`",
        found: "something else",
    };
    if name.is_empty() {
        return Err(bad());
    }
    let mut steps = Vec::new();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('.') {
            let end = after.find(['.', '[']).unwrap_or(after.len());
            if end == 0 {
                return Err(bad());
            }
            steps.push(Step::Field(after[..end].to_owned()));
            rest = &after[end..];
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']').ok_or_else(bad)?;
            steps.push(Step::Index(after[..end].parse().map_err(|_| bad())?));
            rest = &after[end + 1..];
        } else {
            return Err(bad());
        }
    }
    Ok((name, steps))
}

/// The shape at `steps` below `shape`, the path so far named in an error.
pub(crate) fn shape_at(shape: &Shape, steps: &[Step], path: &str) -> Result<Shape, ReflectError> {
    let Some((first, rest)) = steps.split_first() else {
        return Ok(shape.clone());
    };
    let (inner, next) = match (shape, first) {
        (Shape::Struct { fields, .. }, Step::Field(name)) => {
            let field = fields.iter().find(|f| f.name == name).ok_or_else(|| {
                ReflectError::UnknownField {
                    path: path.to_owned(),
                    name: name.clone(),
                }
            })?;
            (field.shape.clone(), format!("{path}.{name}"))
        }
        (Shape::List(inner) | Shape::Array(inner, _), Step::Index(i)) => {
            ((**inner).clone(), format!("{path}[{i}]"))
        }
        (Shape::Tuple(shapes), Step::Index(i)) => {
            let inner = shapes.get(*i).ok_or_else(|| ReflectError::Missing {
                path: format!("{path}[{i}]"),
            })?;
            (inner.clone(), format!("{path}[{i}]"))
        }
        (_, Step::Field(name)) => {
            return Err(ReflectError::UnknownField {
                path: path.to_owned(),
                name: name.clone(),
            });
        }
        (_, Step::Index(_)) => {
            return Err(ReflectError::Mismatch {
                path: path.to_owned(),
                expected: "a list, array or tuple",
                found: "a value without elements",
            });
        }
    };
    shape_at(&inner, rest, &next)
}

/// A document's entries: it must be a list of objects.
fn entries(text: &str) -> Result<Vec<Vec<(String, Json)>>, TemplateError> {
    let json = parse(text).map_err(TemplateError::Json)?;
    let Json::Array(items) = json else {
        return Err(TemplateError::Shape {
            entry: None,
            message: "a document is a list of entries".to_owned(),
        });
    };
    items
        .into_iter()
        .map(|item| match item {
            Json::Object(fields) => Ok(fields),
            _ => Err(TemplateError::Shape {
                entry: None,
                message: "each entry is an object".to_owned(),
            }),
        })
        .collect()
}

/// An entry's name, under `key`, after checking it has only `allowed` keys, each once.
fn entry_name(
    fields: &[(String, Json)],
    key: &str,
    allowed: &[&str],
) -> Result<String, TemplateError> {
    let name = match fields.iter().find(|(k, _)| k == key) {
        Some((_, Json::Str(name))) => name.clone(),
        _ => {
            return Err(TemplateError::Shape {
                entry: None,
                message: format!("each entry names itself with `{key}`"),
            });
        }
    };
    for (i, (k, _)) in fields.iter().enumerate() {
        let message = if !allowed.contains(&k.as_str()) {
            format!("unknown key `{k}`")
        } else if fields[..i].iter().any(|(earlier, _)| earlier == k) {
            format!("key `{k}` given twice")
        } else {
            continue;
        };
        return Err(TemplateError::Shape {
            entry: Some(name),
            message,
        });
    }
    Ok(name)
}

fn field<'a>(fields: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// A list of names under `key`, or none if it's left out.
fn names(fields: &[(String, Json)], key: &str, entry: &str) -> Result<Vec<String>, TemplateError> {
    match field(fields, key) {
        None => Ok(Vec::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| match item {
                Json::Str(name) => Ok(name.clone()),
                _ => Err(TemplateError::Shape {
                    entry: Some(entry.to_owned()),
                    message: format!("`{key}` is a list of names"),
                }),
            })
            .collect(),
        Some(_) => Err(TemplateError::Shape {
            entry: Some(entry.to_owned()),
            message: format!("`{key}` is a list of names"),
        }),
    }
}

/// An object under `key`, or an empty one if it's left out.
fn object<'a>(
    fields: &'a [(String, Json)],
    key: &str,
    entry: &str,
) -> Result<&'a [(String, Json)], TemplateError> {
    match field(fields, key) {
        None => Ok(&[]),
        Some(Json::Object(items)) => {
            for (i, (k, _)) in items.iter().enumerate() {
                if items[..i].iter().any(|(earlier, _)| earlier == k) {
                    return Err(TemplateError::Shape {
                        entry: Some(entry.to_owned()),
                        message: format!("`{k}` given twice in `{key}`"),
                    });
                }
            }
            Ok(items)
        }
        Some(_) => Err(TemplateError::Shape {
            entry: Some(entry.to_owned()),
            message: format!("`{key}` is an object"),
        }),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    write_str(&mut out, text);
    out
}

impl World {
    /// A component a trait or override names: a plain reflected component, row or sparse.
    fn template_component(
        &self,
        entry: &str,
        name: &str,
    ) -> Result<(ComponentId, crate::reflect::Reflection), TemplateError> {
        let value_error = |error| TemplateError::Value {
            entry: entry.to_owned(),
            error,
        };
        let id = match self.components.by_name(name).as_slice() {
            [] => {
                return Err(value_error(ReflectError::UnknownComponent {
                    name: name.to_owned(),
                }));
            }
            [id] => *id,
            _ => {
                return Err(value_error(ReflectError::Ambiguous {
                    name: name.to_owned(),
                }));
            }
        };
        let info = self.components.info(id);
        if info.kind.is_some() || info.per_chunk || info.const_shared {
            return Err(TemplateError::Kind {
                entry: entry.to_owned(),
                component: name.to_owned(),
            });
        }
        let reflect = info.reflect.ok_or_else(|| {
            value_error(ReflectError::Opaque {
                name: name.to_owned(),
            })
        })?;
        Ok((id, reflect))
    }

    /// Loads traits from a JSON list of `{"trait", "components", "systems"}` entries, replacing any
    /// with the same name. Each component's default is whole. Every template recompiles; if anything
    /// would be invalid, nothing changes.
    pub fn load_traits_json(&mut self, text: &str) -> Result<(), TemplateError> {
        let mut next = self.templates.clone();
        let mut seen: Vec<String> = Vec::new();
        for fields in entries(text)? {
            let name = entry_name(&fields, "trait", &["trait", "components", "systems"])?;
            if seen.contains(&name) {
                return Err(TemplateError::Repeated { name });
            }
            let mut components = Vec::new();
            for (component, json) in object(&fields, "components", &name)? {
                let (id, reflect) = self.template_component(&name, component)?;
                let value = to_value(json, &(reflect.schema)().shape)
                    .and_then(|v| (reflect.check)(&v).map(|()| v))
                    .map_err(|error| TemplateError::Value {
                        entry: name.clone(),
                        error: error.within(component),
                    })?;
                components.push((id, value));
            }
            let systems = names(&fields, "systems", &name)?;
            next.traits.insert(
                name.clone(),
                TraitDef {
                    components,
                    systems,
                },
            );
            seen.push(name);
        }
        next.compiled = next.compile_all(&self.components)?;
        self.templates = next;
        self.clear_template_plans();
        Ok(())
    }

    /// Loads templates from a JSON list of `{"template", "parent", "traits", "overrides"}` entries,
    /// replacing any with the same name. Every template recompiles; if anything would be invalid,
    /// nothing changes.
    pub fn load_templates_json(&mut self, text: &str) -> Result<(), TemplateError> {
        let mut next = self.templates.clone();
        let mut seen: Vec<String> = Vec::new();
        for fields in entries(text)? {
            let name = entry_name(
                &fields,
                "template",
                &["template", "parent", "traits", "overrides"],
            )?;
            if seen.contains(&name) {
                return Err(TemplateError::Repeated { name });
            }
            let parent = match field(&fields, "parent") {
                None | Some(Json::Null) => None,
                Some(Json::Str(parent)) => Some(parent.clone()),
                Some(_) => {
                    return Err(TemplateError::Shape {
                        entry: Some(name),
                        message: "`parent` is a template's name".to_owned(),
                    });
                }
            };
            let traits = names(&fields, "traits", &name)?;
            let mut overrides = Vec::new();
            for (key, json) in object(&fields, "overrides", &name)? {
                let value_error = |error| TemplateError::Value {
                    entry: name.clone(),
                    error,
                };
                let (component, steps) = split_key(key).map_err(value_error)?;
                let (id, reflect) = self.template_component(&name, component)?;
                let shape =
                    shape_at(&(reflect.schema)().shape, &steps, component).map_err(value_error)?;
                let value = to_value(json, &shape).map_err(|e| value_error(e.within(key)))?;
                overrides.push(Override {
                    key: key.clone(),
                    component: id,
                    steps,
                    value,
                    shape,
                });
            }
            next.templates.insert(
                name.clone(),
                TemplateDef {
                    parent,
                    traits,
                    overrides,
                },
            );
            seen.push(name);
        }
        next.compiled = next.compile_all(&self.components)?;
        self.templates = next;
        self.clear_template_plans();
        Ok(())
    }

    /// A component's default or compiled value as a JSON object member.
    fn component_member(&self, id: ComponentId, value: &Value) -> String {
        let info = self.components.info(id);
        let reflect = info.reflect.expect("a template's components are reflected");
        format!(
            "{}:{}",
            quoted(&info.short_name()),
            to_json(value, &(reflect.schema)().shape)
        )
    }

    /// Every loaded trait as JSON, in name order, in the form it loads from.
    pub fn traits_json(&self) -> String {
        let entries: Vec<String> = self
            .templates
            .traits
            .iter()
            .map(|(name, t)| {
                let components: Vec<String> = t
                    .components
                    .iter()
                    .map(|(id, v)| self.component_member(*id, v))
                    .collect();
                let systems: Vec<String> = t.systems.iter().map(|s| quoted(s)).collect();
                format!(
                    "{{\"trait\":{},\"components\":{{{}}},\"systems\":[{}]}}",
                    quoted(name),
                    components.join(","),
                    systems.join(",")
                )
            })
            .collect();
        format!("[{}]", entries.join(","))
    }

    /// Every loaded template as JSON, in name order, in the form it loads from.
    pub fn templates_json(&self) -> String {
        let entries: Vec<String> = self
            .templates
            .templates
            .iter()
            .map(|(name, t)| {
                let parent = t
                    .parent
                    .as_ref()
                    .map(|p| format!(",\"parent\":{}", quoted(p)))
                    .unwrap_or_default();
                let traits: Vec<String> = t.traits.iter().map(|s| quoted(s)).collect();
                let overrides: Vec<String> = t
                    .overrides
                    .iter()
                    .map(|o| format!("{}:{}", quoted(&o.key), to_json(&o.value, &o.shape)))
                    .collect();
                format!(
                    "{{\"template\":{}{parent},\"traits\":[{}],\"overrides\":{{{}}}}}",
                    quoted(name),
                    traits.join(","),
                    overrides.join(",")
                )
            })
            .collect();
        format!("[{}]", entries.join(","))
    }

    /// A template compiled, as JSON: every trait it gets, its parent's first, and what a spawn from it
    /// gets. None if no template has this name.
    pub fn template_json(&self, name: &str) -> Option<String> {
        let compiled = self.templates.compiled.get(name)?;
        let traits: Vec<String> = compiled.traits.iter().map(|s| quoted(s)).collect();
        let components: Vec<String> = compiled
            .components
            .iter()
            .map(|(id, v)| self.component_member(*id, v))
            .collect();
        Some(format!(
            "{{\"template\":{},\"traits\":[{}],\"components\":{{{}}}}}",
            quoted(name),
            traits.join(","),
            components.join(",")
        ))
    }

    /// The loaded traits' names, in order.
    pub fn trait_names(&self) -> Vec<String> {
        self.templates.traits.keys().cloned().collect()
    }

    /// The loaded templates' names, in order.
    pub fn template_names(&self) -> Vec<String> {
        self.templates.templates.keys().cloned().collect()
    }
}

/// One row of a bulk spawn, as a per-entity edit sees it: set a typed value for any component the
/// template gives, and the rest take the template's values.
pub struct TemplateRow<'a> {
    template: &'a str,
    types: Vec<std::any::TypeId>,
    values: Vec<Option<Box<dyn std::any::Any + Send>>>,
}

impl TemplateRow<'_> {
    /// Gives this entity `value` in place of the template's. Panics if the template doesn't give
    /// `T`, since a spawn writes only the template's archetype.
    pub fn set<T: crate::component::Component>(&mut self, value: T) {
        let Some(at) = self
            .types
            .iter()
            .position(|t| *t == std::any::TypeId::of::<T>())
        else {
            panic!(
                "template `{}` doesn't give `{}`",
                self.template,
                std::any::type_name::<T>()
            );
        };
        self.values[at] = Some(Box::new(value));
    }
}

/// What a bulk spawn writes each row from.
pub(crate) trait RowSource {
    /// Before row `i` is begun: whatever may panic happens here, so no row is left half written.
    fn prepare(&mut self, i: usize);
    /// Writes the row's components in the template's order.
    fn write(&mut self, writer: &mut crate::bundle::BundleWriter<'_, '_>);
}

/// A template's values, with a per-entity edit laid over each row.
struct Edited<'a, F> {
    row: TemplateRow<'a>,
    writing: Vec<crate::reflect::RowWriting>,
    defaults: Vec<Value>,
    edit: F,
}

impl<F: FnMut(usize, &mut TemplateRow<'_>)> RowSource for Edited<'_, F> {
    fn prepare(&mut self, i: usize) {
        (self.edit)(i, &mut self.row);
    }

    fn write(&mut self, writer: &mut crate::bundle::BundleWriter<'_, '_>) {
        for (k, writing) in self.writing.iter().enumerate() {
            match self.row.values[k].take() {
                Some(value) => (writing.from_any)(value, writer),
                None => (writing.from_value)(&self.defaults[k], writer),
            }
        }
    }
}

impl World {
    /// Makes `count` entities from a template, its compiled values written straight into chunks of
    /// its one archetype. Hooks and observers see them as they see any spawn.
    pub fn spawn_template(
        &mut self,
        name: &str,
        count: usize,
    ) -> Result<Vec<crate::entity::Entity>, TemplateError> {
        self.spawn_template_with(name, count, |_, _| {})
    }

    /// As [`World::spawn_template`], with `edit` setting typed values on each entity as its row is
    /// written: `|i, row| row.set(Pos(i as f32, 0.0))`.
    pub fn spawn_template_with(
        &mut self,
        name: &str,
        count: usize,
        edit: impl FnMut(usize, &mut TemplateRow<'_>),
    ) -> Result<Vec<crate::entity::Entity>, TemplateError> {
        let compiled =
            self.templates
                .compiled
                .get(name)
                .ok_or_else(|| TemplateError::UnknownTemplate {
                    name: name.to_owned(),
                })?;
        let ids: Vec<ComponentId> = compiled.components.iter().map(|(id, _)| *id).collect();
        let defaults: Vec<Value> = compiled.components.iter().map(|(_, v)| v.clone()).collect();
        let writing: Vec<crate::reflect::RowWriting> = ids
            .iter()
            .map(|id| {
                self.components
                    .info(*id)
                    .reflect
                    .and_then(|r| r.row)
                    .expect("a template gives plain reflected components")
            })
            .collect();
        let mut source = Edited {
            row: TemplateRow {
                template: name,
                types: writing.iter().map(|w| (w.type_id)()).collect(),
                values: (0..ids.len()).map(|_| None).collect(),
            },
            writing,
            defaults,
            edit,
        };
        Ok(self.spawn_rows(name, &ids, count, &mut source))
    }
}
