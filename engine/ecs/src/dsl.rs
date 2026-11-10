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
//! | `changed Position` | changed since a tick | `Changed<Position>` |
//! | `added Velocity` | added since a tick | `Added<Velocity>` |
//!
//! A name is a component's short name, such as `Position`, or its full path if two share one. The
//! other kinds are `Shared<Team>`, `ConstShared<Team>` and `PerChunk<Bounds>`. A query returns
//! matching entities and counts. A text query keeps no state, so one with `changed` or `added` is
//! answered against a tick its caller passes, such as a `world.change_tick()` it kept (`DECISIONS.md`,
//! "ECS change ticks, step 1"). Field values come with Phase 3's reflection.
//!
//! A pair is `(Likes, 12v0)`, with `*` for any relation or target, and `!` before it to forbid it. A
//! pair's target can be a variable, `(ChildOf, $p)`, with conditions on it as terms of their own,
//! `$p: Ship`, `$p: !Sunk` or `$p: off Docked`: a row qualifies if one target satisfies every pair that
//! names the variable and every condition on it (`DECISIONS.md`, "ECS fragmenting relations, ChildOf
//! and traversal, step 9"). A variable finds direct targets, even for a transitive relation.

use crate::component::{ComponentId, Components};
use crate::entity::Entity;
use crate::query::QueryPlan;
use crate::relation::PairTerm;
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
    /// A `changed` or `added` term answered with no tick to compare against.
    NeedsTick { name: String },
    /// No registered relation has this name.
    UnknownRelation { name: String, column: usize },
    /// A pair's target that isn't `*` or an entity written as `12v0`.
    BadEntity { text: String, column: usize },
    /// A condition on a variable no pair names as its target.
    UnboundVariable { name: String, column: usize },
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
            DslError::NotYet { what, column } => {
                write!(f, "column {column}: {what} terms arrive in a later phase")
            }
            DslError::UnboundVariable { name, column } => write!(
                f,
                "column {column}: no pair names `${name}` as its target; bind it first, as in \
                 `(ChildOf, ${name}), ${name}: Ship`"
            ),
            DslError::UnknownRelation { name, column } => write!(
                f,
                "column {column}: no registered relation is named `{name}`; a pair is written \
                 `(Relation, target)`, with `*` for any"
            ),
            DslError::BadEntity { text, column } => write!(
                f,
                "column {column}: `{text}` isn't a pair's target; write `*` for any, or an entity as \
                 it prints, such as `12v0`"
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
            DslError::NeedsTick { name } => write!(
                f,
                "this query asks whether `{name}` changed or was added, which needs a tick to compare \
                 against: use `entities_since` or `count_since` with a `world.change_tick()` you kept"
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
    Changed,
    Added,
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
    let (marker, rest) = if let Some(rest) = word("added") {
        (Marker::Added, rest)
    } else if let Some(rest) = word("changed") {
        (Marker::Changed, rest)
    } else if let Some(rest) = trimmed.strip_prefix("?mut") {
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

/// Splits a query's text at the commas between terms: those outside parentheses, since a pair's
/// `(Likes, *)` has one inside.
fn split_terms(text: &str) -> Vec<&str> {
    let mut terms = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                terms.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    terms.push(&text[start..]);
    terms
}

/// An entity as it prints: `12v0`, index then generation.
pub(crate) fn parse_entity(text: &str) -> Option<Entity> {
    let (index, generation) = text.split_once('v')?;
    let index: u32 = index.parse().ok()?;
    let generation: u32 = generation.parse().ok()?;
    Some(Entity::from_bits(
        u64::from(index) | (u64::from(generation) << 32),
    ))
}

/// A parsed pair term: whether it's negated, the term, and its target's variable if it has one.
type ParsedPair = (bool, PairTerm, Option<String>);

/// A pair term, `(Likes, *)`, `!(Likes, 12v0)` or `(ChildOf, $p)`; `None` if the term isn't a pair.
fn parse_pair(world: &World, term: &str, column: usize) -> Result<Option<ParsedPair>, DslError> {
    let trimmed = term.trim_start();
    let offset = term.len() - trimmed.len();
    let (negated, rest, at) = match trimmed.strip_prefix('!') {
        Some(after) if after.trim_start().starts_with('(') => {
            let inner = after.trim_start();
            (true, inner, offset + 1 + (after.len() - inner.len()))
        }
        _ => (false, trimmed, offset),
    };
    if !rest.starts_with('(') {
        return Ok(None);
    }
    let bad = || DslError::BadTerm {
        text: term.trim().to_owned(),
        column: column + offset,
    };
    let inside = rest
        .trim_end()
        .strip_prefix('(')
        .and_then(|r| r.strip_suffix(')'))
        .ok_or_else(bad)?;
    let (relation, target) = inside.split_once(',').ok_or_else(bad)?;
    let relation_at = column + at + 1 + (relation.len() - relation.trim_start().len());
    let target_at =
        column + at + 1 + relation.len() + 1 + (target.len() - target.trim_start().len());
    let (relation, target) = (relation.trim(), target.trim());
    let relations = &world.components.relations;
    let relation = if relation == "*" {
        None
    } else {
        match relations.by_name(relation).as_slice() {
            [] => {
                return Err(DslError::UnknownRelation {
                    name: relation.to_owned(),
                    column: relation_at,
                });
            }
            [id] => Some(*id),
            several => {
                return Err(DslError::AmbiguousName {
                    name: relation.to_owned(),
                    paths: several
                        .iter()
                        .map(|id| relations.full_name(*id).to_owned())
                        .collect(),
                    column: relation_at,
                });
            }
        }
    };
    if let Some(name) = target.strip_prefix('$') {
        if negated || !is_variable_name(name) {
            // A forbidden pair has no target to bind.
            return Err(bad());
        }
        let pair = PairTerm {
            relation,
            target: None,
        };
        return Ok(Some((false, pair, Some(name.to_owned()))));
    }
    let target = if target == "*" {
        None
    } else {
        Some(parse_entity(target).ok_or_else(|| DslError::BadEntity {
            text: target.to_owned(),
            column: target_at,
        })?)
    };
    Ok(Some((negated, PairTerm { relation, target }, None)))
}

/// Whether text after `$` names a variable: letters, digits and underscores, not starting with a digit.
fn is_variable_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A variable's condition, `$p: Ship`: the name, the condition's text, and where the text starts; `None`
/// if the term isn't one.
fn parse_condition(term: &str, column: usize) -> Result<Option<(&str, &str, usize)>, DslError> {
    let trimmed = term.trim_start();
    let offset = term.len() - trimmed.len();
    let Some(rest) = trimmed.strip_prefix('$') else {
        return Ok(None);
    };
    let bad = || DslError::BadTerm {
        text: term.trim().to_owned(),
        column: column + offset,
    };
    let (name, condition) = rest.split_once(':').ok_or_else(bad)?;
    let name = name.trim_end();
    if !is_variable_name(name) {
        return Err(bad());
    }
    let condition_at =
        column + offset + 1 + name.len() + (rest.len() - name.len() - condition.len());
    Ok(Some((name, condition, condition_at)))
}

/// A variable: the relations whose pairs name it as their target, and the conditions it must meet, as a
/// plan tested on the target's row.
#[derive(Clone, Debug)]
struct Variable {
    name: String,
    bindings: Vec<Option<crate::relation::RelationId>>,
    conditions: QueryPlan,
    /// Where its first condition was, for an unbound one's error.
    first_condition: Option<usize>,
    texts: Vec<String>,
}

impl Variable {
    /// Whether one of `source`'s targets satisfies every pair naming this variable and every condition.
    fn holds(&self, world: &World, source: Entity) -> bool {
        let relations = &world.components.relations;
        let Some(first) = self.bindings.first() else {
            return true;
        };
        relations
            .direct_targets(*first, source)
            .into_iter()
            .any(|target| {
                self.bindings[1..].iter().all(|relation| {
                    relations
                        .direct_targets(*relation, source)
                        .contains(&target)
                }) && self.meets(world, target)
            })
    }

    /// Whether a target meets every condition.
    fn meets(&self, world: &World, target: Entity) -> bool {
        let Some(at) = world.location(target) else {
            return false;
        };
        let archetype = &world.archetypes[at.archetype() as usize];
        let layout = archetype.layout();
        self.conditions.matches(archetype)
            && self.conditions.row_passes(
                world,
                archetype.chunk(at.chunk()),
                layout,
                at.row(),
                target,
                0,
            )
    }
}

/// A parsed query, answered with entities and counts. It is an uncached query, as the plan has for an
/// agent's one-off question: it tests every archetype on each call, so it finds archetypes made after
/// it and needs only read access to the world.
#[derive(Clone, Debug)]
pub struct DslQuery {
    world: u64,
    plan: QueryPlan,
    /// Fragmenting pairs' marks an archetype must have, for pairs with a specific target: a quicker test
    /// beside the pair term, which still decides.
    marks: Vec<ComponentId>,
    variables: Vec<Variable>,
}

impl DslQuery {
    /// Parses a query against a world's registered components, changing nothing in the world.
    pub fn parse(world: &World, text: &str) -> Result<DslQuery, DslError> {
        if text.trim().is_empty() {
            return Err(DslError::Empty);
        }
        let components = &world.components;
        let mut plan = QueryPlan::default();
        let mut marks = Vec::new();
        let mut variables: Vec<Variable> = Vec::new();
        let variable = |variables: &mut Vec<Variable>, name: &str| -> usize {
            if let Some(at) = variables.iter().position(|v| v.name == name) {
                return at;
            }
            variables.push(Variable {
                name: name.to_owned(),
                bindings: Vec::new(),
                conditions: QueryPlan::default(),
                first_condition: None,
                texts: Vec::new(),
            });
            variables.len() - 1
        };
        let mut column = 1;
        for term in split_terms(text) {
            let length = term.chars().count();
            if term.trim().is_empty() {
                // Point at the first character after the comma, or past the end.
                return Err(DslError::EmptyTerm { column });
            }
            if let Some((negated, pair, bound)) = parse_pair(world, term, column)? {
                if let Some(name) = bound {
                    let at = variable(&mut variables, &name);
                    variables[at].bindings.push(pair.relation);
                } else if let (Some(relation), Some(target)) = (pair.relation, pair.target)
                    && !negated
                    && components.relations.marks_match(relation)
                    && let Some(mark) = components.existing_pair_mark(relation, target)
                {
                    marks.push(mark);
                }
                if negated {
                    plan.no_pairs.push(pair);
                } else {
                    plan.pairs.push(pair);
                }
                column += length + 1;
                continue;
            }
            if let Some((name, condition, condition_at)) = parse_condition(term, column)? {
                let (marker, component, name_at) = parse_marker(condition, condition_at)?;
                let id = find(components, component, name_at)?;
                let at = variable(&mut variables, name);
                let target = &mut variables[at];
                target
                    .first_condition
                    .get_or_insert(column + term.len() - term.trim_start().len());
                target.texts.push(condition.trim().to_owned());
                add_term(
                    components,
                    &mut target.conditions,
                    marker,
                    id,
                    component,
                    name_at,
                )
                .and_then(|()| match marker {
                    Marker::Read | Marker::With | Marker::Without | Marker::Off => Ok(()),
                    _ => Err(DslError::BadTerm {
                        text: term.trim().to_owned(),
                        column,
                    }),
                })?;
                column += length + 1;
                continue;
            }
            let (marker, name, name_at) = parse_marker(term, column)?;
            if name.contains('!') || name.contains('?') {
                return Err(DslError::BadTerm {
                    text: term.trim().to_owned(),
                    column,
                });
            }
            let id = find(components, name, name_at)?;
            add_term(components, &mut plan, marker, id, name, name_at)?;
            column += length + 1;
        }
        if let Some(unbound) = variables.iter().find(|v| v.bindings.is_empty()) {
            return Err(DslError::UnboundVariable {
                name: unbound.name.clone(),
                column: unbound.first_condition.unwrap_or(1),
            });
        }
        for variable in &mut variables {
            variable.conditions.canonicalize();
        }
        plan.check_writes().map_err(|id| DslError::Aliased {
            name: components.info(id).short_name(),
        })?;
        plan.check_satisfiable()
            .map_err(|id| DslError::Contradiction {
                name: components.info(id).short_name(),
            })?;
        plan.canonicalize();
        marks.sort_unstable();
        marks.dedup();
        Ok(DslQuery {
            world: world.id,
            plan,
            marks,
            variables,
        })
    }
}

/// Adds one component term to a plan.
fn add_term(
    components: &Components,
    plan: &mut QueryPlan,
    marker: Marker,
    id: ComponentId,
    name: &str,
    name_at: usize,
) -> Result<(), DslError> {
    let info = components.info(id);
    // A component told apart row by row: sparse, or with enable bits.
    let per_row = info.sparse || info.enableable;
    // As the typed terms: an inheriting component's reads see prefabs' values (`DECISIONS.md`, "ECS
    // IsA prefabs, step 10").
    if info.instance == crate::component::Instance::Inherit {
        match marker {
            Marker::Read => {
                plan.reads.push(id);
                plan.reads_beyond.push(id);
                plan.row_inherit.push(id);
                return Ok(());
            }
            Marker::Optional => {
                plan.reads.push(id);
                plan.reads_beyond.push(id);
                return Ok(());
            }
            Marker::With => {
                plan.row_inherit.push(id);
                if per_row {
                    plan.reads.push(id);
                    plan.reads_beyond.push(id);
                }
                return Ok(());
            }
            Marker::Without => {
                plan.row_no_inherit.push(id);
                if per_row {
                    plan.reads.push(id);
                    plan.reads_beyond.push(id);
                } else {
                    plan.excluded.push(id);
                }
                return Ok(());
            }
            _ => {}
        }
    }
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
        // As the typed filters: ticks, not values, so no read for the aliasing check.
        Marker::Changed | Marker::Added => {
            if !info.sparse {
                plan.required.push(id);
            }
            if per_row {
                plan.row_on.push(id);
            }
            if marker == Marker::Changed {
                plan.changed.push(id);
            } else {
                plan.added.push(id);
            }
        }
    }
    Ok(())
}

impl DslQuery {
    /// The plan this text compiled to.
    pub fn plan(&self) -> &QueryPlan {
        &self.plan
    }

    /// The plan in words, for an agent to read back, with each variable's conditions.
    pub fn describe(&self, world: &World) -> String {
        let mut text = self.plan.describe(&world.components);
        for variable in &self.variables {
            if !variable.texts.is_empty() {
                text.push_str(&format!(
                    "; ${} is a target with {}",
                    variable.name,
                    variable.texts.join(", ")
                ));
            }
        }
        text
    }

    fn visit(&self, world: &World, since: u64, mut each: impl FnMut(Entity)) {
        let asleep = self.plan.skips_asleep(&world.components);
        let prefab = self.plan.skips_prefab(&world.components);
        for archetype in &world.archetypes {
            if !self.plan.matches(archetype)
                || !self.marks.iter().all(|mark| archetype.has(*mark))
                || prefab.is_some_and(|id| archetype.has(id))
            {
                continue;
            }
            let layout = archetype.layout();
            let sleeping = asleep.and_then(|id| layout.enable_of(id));
            for chunk in archetype.chunks() {
                for (row, entity) in chunk.entities(layout).iter().enumerate() {
                    if sleeping.is_some_and(|mask| chunk.is_enabled(layout, mask, row as u32)) {
                        continue;
                    }
                    if self
                        .plan
                        .row_passes(world, chunk, layout, row as u32, *entity, since)
                        && self.variables.iter().all(|v| v.holds(world, *entity))
                    {
                        each(*entity);
                    }
                }
            }
        }
    }

    /// Refuses a world this wasn't parsed against.
    fn check_world(&self, world: &World) -> Result<(), DslError> {
        if self.world != world.id {
            return Err(DslError::AnotherWorld);
        }
        Ok(())
    }

    /// Refuses a `changed` or `added` term with no tick to compare against.
    fn check_no_tick(&self, world: &World) -> Result<(), DslError> {
        match self.plan.changed.first().or(self.plan.added.first()) {
            Some(id) => Err(DslError::NeedsTick {
                name: world.components.info(*id).short_name(),
            }),
            None => Ok(()),
        }
    }

    /// The matching entities, in archetype, chunk and row order, or an error if this query was parsed
    /// against another world or needs a tick.
    pub fn try_entities(&self, world: &World) -> Result<Vec<Entity>, DslError> {
        self.check_no_tick(world)?;
        self.try_entities_since(world, 0)
    }

    /// How many entities match, or an error if this query was parsed against another world or needs a
    /// tick.
    pub fn try_count(&self, world: &World) -> Result<usize, DslError> {
        self.check_no_tick(world)?;
        self.try_count_since(world, 0)
    }

    /// The matching entities, counting changes and additions after `since`, in archetype, chunk and row
    /// order, or an error if this query was parsed against another world.
    pub fn try_entities_since(&self, world: &World, since: u64) -> Result<Vec<Entity>, DslError> {
        self.check_world(world)?;
        let mut found = Vec::new();
        self.visit(world, since, |entity| found.push(entity));
        Ok(found)
    }

    /// How many entities match, counting changes and additions after `since`, or an error if this query
    /// was parsed against another world.
    pub fn try_count_since(&self, world: &World, since: u64) -> Result<usize, DslError> {
        self.check_world(world)?;
        let mut count = 0;
        self.visit(world, since, |_| count += 1);
        Ok(count)
    }

    /// The matching entities, counting changes and additions after `since`. Panics if this query was
    /// parsed against another world.
    pub fn entities_since(&self, world: &World, since: u64) -> Vec<Entity> {
        self.try_entities_since(world, since)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// How many entities match, counting changes and additions after `since`. Panics if this query was
    /// parsed against another world.
    pub fn count_since(&self, world: &World, since: u64) -> usize {
        self.try_count_since(world, since)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// The matching entities. Panics if this query was parsed against another world, or has a `changed`
    /// or `added` term, which needs [`DslQuery::entities_since`].
    pub fn entities(&self, world: &World) -> Vec<Entity> {
        self.try_entities(world)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// How many entities match. Panics if this query was parsed against another world, or has a
    /// `changed` or `added` term, which needs [`DslQuery::count_since`].
    pub fn count(&self, world: &World) -> usize {
        self.try_count(world)
            .unwrap_or_else(|error| panic!("{error}"))
    }
}
