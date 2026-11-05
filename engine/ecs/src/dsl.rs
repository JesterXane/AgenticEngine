//! The query DSL (`docs/design/ecs.md`, G7; `DECISIONS.md`, "ECS query DSL in Phase 1"): text an agent
//! writes, compiling to the same [`QueryPlan`] a typed query does.
//!
//! Terms are separated by commas, and a term is a component's name with an optional marker (the
//! markers are my judgment; the plan fixes only `!`):
//!
//! | Text | Means | Typed equivalent |
//! | --- | --- | --- |
//! | `Position` | reads it | `&Position` |
//! | `mut Position` | writes it | `&mut Position` |
//! | `?Position` | reads it if there | `Option<&Position>` |
//! | `?mut Position` | writes it if there | `Option<&mut Position>` |
//! | `with Frozen` | must have it | `With<Frozen>` |
//! | `!Frozen` | must lack it | `Without<Frozen>` |
//! | `off Stunned` | must have it off | `Disabled<Stunned>` |
//!
//! A name is a component's short name, such as `Position`, or its full path if two share one. The
//! other kinds are `Shared<Team>`, `ConstShared<Team>` and `PerChunk<Bounds>`. A query returns
//! matching entities and counts. Field values come with Phase 3's reflection, and relation, added and
//! changed terms with Phase 2.

use crate::component::{ComponentId, Components};
use crate::entity::Entity;
use crate::query::QueryPlan;
use crate::world::World;
use std::fmt;

/// Why a query's text was refused. Columns count characters from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DslError {
    /// No terms at all.
    Empty,
    /// Nothing where a term or a name should be.
    EmptyTerm { column: usize },
    /// Words that don't form a term.
    BadTerm { text: String, column: usize },
    /// No registered component has this name.
    UnknownComponent { name: String, column: usize },
    /// Several registered components have this short name.
    AmbiguousName {
        name: String,
        paths: Vec<String>,
        column: usize,
    },
    /// A term from a later phase.
    NotYet { what: String, column: usize },
    /// A write beside another use of its component.
    Aliased { name: String },
    /// Terms no row could ever satisfy together.
    Contradiction { name: String },
    /// `off` on a component not marked `ENABLEABLE`.
    NotEnableable { name: String, column: usize },
    /// A query parsed against one world used on another, whose component ids differ.
    AnotherWorld,
}

impl fmt::Display for DslError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DslError::Empty => write!(f, "a query needs at least one term"),
            DslError::EmptyTerm { column } => {
                write!(
                    f,
                    "column {column}: expected a term here, and found nothing"
                )
            }
            DslError::BadTerm { text, column } => write!(
                f,
                "column {column}: `{text}` isn't a term; use a component name, optionally after \
                 `mut`, `?`, `?mut`, `with`, `!` or `off`, and separate terms with commas"
            ),
            DslError::UnknownComponent { name, column } => write!(
                f,
                "column {column}: no registered component is named `{name}`; the shared kinds are \
                 named `Shared<{name}>`, `ConstShared<{name}>` and `PerChunk<{name}>`"
            ),
            DslError::AmbiguousName {
                name,
                paths,
                column,
            } => write!(
                f,
                "column {column}: `{name}` could be any of {}; use the full path",
                paths.join(", ")
            ),
            DslError::NotYet { what, column } => write!(
                f,
                "column {column}: {what} terms arrive in Phase 2, with change detection and \
                 relationships"
            ),
            DslError::Aliased { name } => write!(
                f,
                "`{name}` is written here along with another use of it, which would alias it"
            ),
            DslError::Contradiction { name } => {
                write!(f, "no row could satisfy these terms for `{name}` together")
            }
            DslError::NotEnableable { name, column } => write!(
                f,
                "column {column}: `off {name}` needs a component marked ENABLEABLE, and `{name}` isn't"
            ),
            DslError::AnotherWorld => write!(
                f,
                "this query was parsed against another world, whose component ids differ"
            ),
        }
    }
}

impl std::error::Error for DslError {}

/// Reduces a type's full name to its short name: `a::b::Foo<c::Bar>` becomes `Foo<Bar>`.
pub(crate) fn short_name(full: &str) -> String {
    let mut short = String::with_capacity(full.len());
    let mut segment = String::new();
    let mut chars = full.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ':' && chars.peek() == Some(&':') {
            chars.next();
            segment.clear();
        } else if c.is_alphanumeric() || c == '_' {
            segment.push(c);
        } else {
            short.push_str(&segment);
            segment.clear();
            short.push(c);
        }
    }
    short.push_str(&segment);
    short
}

/// A term's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    Read,
    Write,
    Optional,
    OptionalWrite,
    With,
    Without,
    Off,
}

/// Finds a component by short name or full path.
fn find(components: &Components, name: &str, column: usize) -> Result<ComponentId, DslError> {
    let matches = components.by_name(name);
    match matches.as_slice() {
        [] => Err(DslError::UnknownComponent {
            name: name.to_owned(),
            column,
        }),
        [id] => Ok(*id),
        several => Err(DslError::AmbiguousName {
            name: name.to_owned(),
            paths: several
                .iter()
                .map(|id| components.info(*id).full_name())
                .collect(),
            column,
        }),
    }
}

/// Splits a term into its marker and where its name starts, or refuses it.
fn parse_marker(term: &str, column: usize) -> Result<(Marker, &str, usize), DslError> {
    let trimmed = term.trim_start();
    let offset = term.len() - trimmed.len();
    let word = |prefix: &str| {
        trimmed
            .strip_prefix(prefix)
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    };
    let not_yet = |what: &str| {
        Err(DslError::NotYet {
            what: what.to_owned(),
            column: column + offset,
        })
    };
    if trimmed.starts_with('(') || trimmed.starts_with('$') {
        return not_yet("relation");
    }
    if word("added").is_some() {
        return not_yet("added");
    }
    if word("changed").is_some() {
        return not_yet("changed");
    }
    let (marker, rest) = if let Some(rest) = trimmed.strip_prefix("?mut") {
        (Marker::OptionalWrite, rest)
    } else if let Some(rest) = trimmed.strip_prefix('?') {
        (Marker::Optional, rest)
    } else if let Some(rest) = trimmed.strip_prefix('!') {
        (Marker::Without, rest)
    } else if let Some(rest) = word("mut") {
        (Marker::Write, rest)
    } else if let Some(rest) = word("with") {
        (Marker::With, rest)
    } else if let Some(rest) = word("off") {
        (Marker::Off, rest)
    } else {
        (Marker::Read, trimmed)
    };
    let consumed = trimmed.len() - rest.len();
    let name = rest.trim_start();
    let name_at = column + offset + consumed + (rest.len() - name.len());
    let name = name.trim_end();
    if name.is_empty() {
        return Err(DslError::EmptyTerm { column: name_at });
    }
    if name.contains(char::is_whitespace) {
        return Err(DslError::BadTerm {
            text: term.trim().to_owned(),
            column: column + offset,
        });
    }
    Ok((marker, name, name_at))
}

/// A parsed query, answered with entities and counts. It is an uncached query, as the plan has for an
/// agent's one-off question: it tests every archetype on each call, so it finds archetypes made after
/// it and needs only read access to the world.
#[derive(Clone, Debug)]
pub struct DslQuery {
    world: u64,
    plan: QueryPlan,
}

impl DslQuery {
    /// Parses a query against a world's registered components, changing nothing in the world.
    pub fn parse(world: &World, text: &str) -> Result<DslQuery, DslError> {
        if text.trim().is_empty() {
            return Err(DslError::Empty);
        }
        let components = &world.components;
        let mut plan = QueryPlan::default();
        let mut column = 1;
        for term in text.split(',') {
            let length = term.chars().count();
            if term.trim().is_empty() {
                // Point at the first character after the comma, or past the end.
                return Err(DslError::EmptyTerm { column });
            }
            let (marker, name, name_at) = parse_marker(term, column)?;
            if name.contains('!') || name.contains('?') {
                return Err(DslError::BadTerm {
                    text: term.trim().to_owned(),
                    column,
                });
            }
            let id = find(components, name, name_at)?;
            let info = components.info(id);
            // A component told apart row by row: sparse, or with enable bits.
            let per_row = info.sparse || info.enableable;
            match marker {
                Marker::Read | Marker::Write => {
                    if marker == Marker::Read {
                        plan.reads.push(id);
                    } else {
                        plan.writes.push(id);
                    }
                    if !info.sparse {
                        plan.required.push(id);
                    }
                    if per_row {
                        plan.row_on.push(id);
                    }
                }
                Marker::Optional => plan.reads.push(id),
                Marker::OptionalWrite => plan.writes.push(id),
                Marker::With => {
                    if !info.sparse {
                        plan.required.push(id);
                    }
                    if per_row {
                        plan.reads.push(id);
                        plan.row_on.push(id);
                    }
                }
                Marker::Without => {
                    if per_row {
                        plan.reads.push(id);
                        plan.row_off.push(id);
                    } else {
                        plan.excluded.push(id);
                    }
                }
                Marker::Off => {
                    if !info.enableable {
                        return Err(DslError::NotEnableable {
                            name: name.to_owned(),
                            column: name_at,
                        });
                    }
                    plan.required.push(id);
                    plan.reads.push(id);
                    plan.row_disabled.push(id);
                }
            }
            column += length + 1;
        }
        plan.check_writes().map_err(|id| DslError::Aliased {
            name: components.info(id).short_name(),
        })?;
        plan.check_satisfiable()
            .map_err(|id| DslError::Contradiction {
                name: components.info(id).short_name(),
            })?;
        plan.canonicalize();
        Ok(DslQuery {
            world: world.id,
            plan,
        })
    }

    /// The plan this text compiled to.
    pub fn plan(&self) -> &QueryPlan {
        &self.plan
    }

    /// The plan in words, for an agent to read back.
    pub fn describe(&self, world: &World) -> String {
        self.plan.describe(&world.components)
    }

    fn visit(&self, world: &World, mut each: impl FnMut(Entity)) {
        for archetype in &world.archetypes {
            if !self.plan.matches(archetype) {
                continue;
            }
            let layout = archetype.layout();
            for chunk in archetype.chunks() {
                for (row, entity) in chunk.entities(layout).iter().enumerate() {
                    if self
                        .plan
                        .row_passes(world, chunk, layout, row as u32, *entity)
                    {
                        each(*entity);
                    }
                }
            }
        }
    }

    /// The matching entities, in archetype, chunk and row order, or an error if this query was parsed
    /// against another world.
    pub fn try_entities(&self, world: &World) -> Result<Vec<Entity>, DslError> {
        if self.world != world.id {
            return Err(DslError::AnotherWorld);
        }
        let mut found = Vec::new();
        self.visit(world, |entity| found.push(entity));
        Ok(found)
    }

    /// How many entities match, or an error if this query was parsed against another world.
    pub fn try_count(&self, world: &World) -> Result<usize, DslError> {
        if self.world != world.id {
            return Err(DslError::AnotherWorld);
        }
        let mut count = 0;
        self.visit(world, |_| count += 1);
        Ok(count)
    }

    /// The matching entities. Panics if this query was parsed against another world.
    pub fn entities(&self, world: &World) -> Vec<Entity> {
        self.try_entities(world)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// How many entities match. Panics if this query was parsed against another world.
    pub fn count(&self, world: &World) -> usize {
        self.try_count(world)
            .unwrap_or_else(|error| panic!("{error}"))
    }
}
