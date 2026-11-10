//! The relation index (`docs/design/ecs.md`, "Relationships and hierarchies", G3; `DECISIONS.md`, "ECS
//! relation index, step 7").
//!
//! A relation is a type with `impl Relation for Likes { type Data = f32; }`. A pair (Likes, bob) on ada
//! carries one `f32`. Pairs live in an index, one per relation, holding each source's targets with their
//! data and each target's sources, in the order the pairs were made, so adding one never moves an entity
//! and a thousand targets make no archetypes. Relating a pair that exists replaces its data.
//!
//! In a typed query, the term [`Pairs<R>`] gives a row's targets with their data and skips rows with
//! none, and `With<Pairs<R>>` and `Without<Pairs<R>>` filter on (R, *). A specific target comes at run
//! time, from [`World::sources`] or [`crate::query::Query::with_target`]. The query language takes
//! `(Likes, *)`, `(*, 12v0)` and `(Likes, 12v0)`.

use crate::entity::Entity;
use crate::fast_hash::FastMap;
use crate::world::World;
use std::any::{Any, TypeId};
use std::marker::PhantomData;

/// A kind of pair, with the data each pair carries (`()` for none), and its traits (`DECISIONS.md`, "ECS
/// relation traits and cleanup, step 8").
pub trait Relation: Send + Sync + 'static {
    type Data: Send + Sync + 'static;

    /// At most one target per source: relating a new one removes the old pair.
    const EXCLUSIVE: bool = false;

    /// Relating (A, B) also relates (B, A), with a copy of the data from [`Relation::reverse`], and
    /// unrelating either removes both.
    const SYMMETRIC: bool = false;

    /// Lookups of a specific target follow chains: if A is in B and B in C, A is in C for `(R, C)`,
    /// `with_target` and [`World::reaches`]. `pair`, `targets` and `sources` stay direct.
    const TRANSITIVE: bool = false;

    /// A pair that would close a cycle is refused.
    const ACYCLIC: bool = false;

    /// What despawning a target does to the pairs pointing at it.
    const CLEANUP: Cleanup = Cleanup::RemovePair;

    /// Each pair also puts a zero-size mark for its target in the source's archetype signature, so the
    /// sources of one target share archetypes, and finding them is a plain archetype match. The data
    /// stays in the index. Each target makes an archetype, so it suits hot, stable relations such as a
    /// scene hierarchy.
    const FRAGMENTING: bool = false;

    /// How saves reach it, or `None` to leave it out of them (`DECISIONS.md`, "ECS saves, step 6"):
    /// `Some(RelationReflection::of::<Self>("game::Friends"))`, which needs its data to be reflected.
    const REFLECT: Option<crate::reflect::RelationReflection> = None;

    /// The other side's copy of a symmetric pair's data. A symmetric relation implements it, usually
    /// as `data.clone()`, since a constant can't require `Clone`.
    fn reverse(_data: &Self::Data) -> Self::Data {
        panic!(
            "`{}` is SYMMETRIC, so it needs `fn reverse` to copy its data for the other side, such \
             as `data.clone()`",
            std::any::type_name::<Self>()
        )
    }
}

/// A fragmenting pair's mark in its source's signature.
pub(crate) struct PairMark;
impl crate::component::Component for PairMark {}

/// The built-in hierarchy: a child points at its parent. Exclusive, acyclic and fragmenting, and
/// despawning a parent despawns its children (`DECISIONS.md`, "ECS Phase 2 plan" and step 9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChildOf;

impl Relation for ChildOf {
    type Data = ();
    const REFLECT: Option<crate::reflect::RelationReflection> = Some(
        crate::reflect::RelationReflection::of::<ChildOf>("engine_ecs::ChildOf"),
    );
    const EXCLUSIVE: bool = true;
    const ACYCLIC: bool = true;
    const FRAGMENTING: bool = true;
    const CLEANUP: Cleanup = Cleanup::DespawnSources;
}

/// Marks a prefab: a template every query skips unless it names `Prefab`, as `Asleep` is skipped
/// (`DECISIONS.md`, "ECS IsA prefabs, step 10"). Instances don't get it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Prefab;

impl crate::component::Component for Prefab {
    const INSTANCE: crate::component::Instance = crate::component::Instance::Skip;
    const REFLECT: Option<crate::reflect::Reflection> =
        Some(crate::reflect::Reflection::of::<Prefab>());
}

/// A marker, so saves keep which entities are prefabs.
impl crate::reflect::Reflect for Prefab {
    fn schema() -> crate::reflect::Schema {
        crate::reflect::Schema {
            name: "Prefab",
            path: "engine_ecs::Prefab",
            docs: "Marks a prefab: a template every query skips unless it names `Prefab`.",
            version: 1,
            shape: crate::reflect::Shape::Struct {
                name: "Prefab",
                fields: Vec::new(),
            },
        }
    }
    fn to_value(&self) -> crate::reflect::Value {
        crate::reflect::Value::Struct(Vec::new())
    }
    fn from_value(value: &crate::reflect::Value) -> Result<Prefab, crate::reflect::ReflectError> {
        match value {
            crate::reflect::Value::Struct(_) => Ok(Prefab),
            other => Err(crate::reflect::ReflectError::Mismatch {
                path: String::new(),
                expected: "a struct",
                found: other.kind(),
            }),
        }
    }
}

/// An instance points at its prefab. Exclusive and acyclic, so a prefab can be an instance of another
/// and values layer through the chain; transitive, so `(IsA, base)` finds instances of instances; and a
/// prefab with instances can't be despawned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IsA;

impl Relation for IsA {
    type Data = ();
    const REFLECT: Option<crate::reflect::RelationReflection> = Some(
        crate::reflect::RelationReflection::of::<IsA>("engine_ecs::IsA"),
    );
    const EXCLUSIVE: bool = true;
    const ACYCLIC: bool = true;
    const TRANSITIVE: bool = true;
    const CLEANUP: Cleanup = Cleanup::Refuse;
}

/// What despawning a target does to the pairs pointing at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cleanup {
    /// The pairs go; their sources stay.
    RemovePair,
    /// The sources are despawned after the target, each with its own cleanup.
    DespawnSources,
    /// The despawn is refused while any pair points at the target.
    Refuse,
}

/// Why the world refused a relation change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelationError {
    /// A handle is stale.
    Stale { entity: Entity },
    /// The relation is acyclic, and the pair would close this cycle, which starts and ends at the
    /// pair's source.
    Cycle {
        relation: String,
        chain: Vec<Entity>,
    },
    /// The relation refuses to let the target go while these sources point at it.
    Refused {
        relation: String,
        target: Entity,
        sources: Vec<Entity>,
    },
}

impl std::fmt::Display for RelationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let list = |entities: &[Entity]| {
            entities
                .iter()
                .map(Entity::to_string)
                .collect::<Vec<_>>()
                .join(" -> ")
        };
        match self {
            RelationError::Stale { entity } => write!(f, "entity {entity} is no longer alive"),
            RelationError::Cycle { relation, chain } => write!(
                f,
                "`{relation}` is acyclic, and this pair would close a cycle: {}",
                list(chain)
            ),
            RelationError::Refused {
                relation,
                target,
                sources,
            } => write!(
                f,
                "`{relation}` refuses to let {target} be despawned while these point at it: {}",
                sources
                    .iter()
                    .map(Entity::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl std::error::Error for RelationError {}

/// A relation's traits, kept by id for the parts of the world that see relations type-erased.
#[derive(Clone, Copy, Debug)]
struct Traits {
    transitive: bool,
    cleanup: Cleanup,
    fragmenting: bool,
}

/// A relation's number in one world, in registration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelationId(u32);

/// One term of a query about pairs: a relation or any, and a target or any.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PairTerm {
    pub(crate) relation: Option<RelationId>,
    pub(crate) target: Option<Entity>,
}

/// One relation's pairs. Public only as a query term's fetch type; nothing in it is reachable outside the
/// crate.
pub struct RelationStore<D> {
    /// Each source's targets with their data, in the order made, found by entity index in one arena, so
    /// a visit reads them without hashing (`DECISIONS.md`, "ECS relation gate miss, step 11").
    forward: crate::storage::Lists<(Entity, D)>,
    /// Each target's sources, in the order made.
    backward: FastMap<Entity, Vec<Entity>>,
    /// Its structural mark: a fresh one whenever a pair is made, removed or handed out to change
    /// (`DECISIONS.md`, "ECS snapshots, step 7").
    version: u64,
}

impl<D> RelationStore<D> {
    fn new() -> RelationStore<D> {
        RelationStore {
            forward: crate::storage::Lists::new(),
            backward: FastMap::default(),
            version: 0,
        }
    }

    /// Makes a pair, or replaces its data, returning the old data.
    fn relate(&mut self, source: Entity, target: Entity, data: D) -> Option<D> {
        self.version = crate::storage::next_version();
        if let Some(pair) = self
            .forward
            .get_mut(source)
            .iter_mut()
            .find(|(t, _)| *t == target)
        {
            return Some(std::mem::replace(&mut pair.1, data));
        }
        self.forward.push(source, (target, data));
        self.backward.entry(target).or_default().push(source);
        None
    }

    fn unrelate(&mut self, source: Entity, target: Entity) -> Option<D> {
        self.version = crate::storage::next_version();
        let at = self
            .forward
            .get(source)
            .iter()
            .position(|(t, _)| *t == target)?;
        let (_, data) = self.forward.remove(source, at);
        if let Some(sources) = self.backward.get_mut(&target) {
            sources.retain(|s| *s != source);
            if sources.is_empty() {
                self.backward.remove(&target);
            }
        }
        Some(data)
    }

    /// A source's targets with their data, in the order made.
    pub(crate) fn targets(&self, source: Entity) -> &[(Entity, D)] {
        self.forward.get(source)
    }

    /// A target's sources, in the order made.
    pub(crate) fn sources(&self, target: Entity) -> &[Entity] {
        self.backward.get(&target).map_or(&[], Vec::as_slice)
    }

    /// A chain of pairs from `from` to `to`, both included, breadth first in the order pairs were made.
    fn path(&self, from: Entity, to: Entity) -> Option<Vec<Entity>> {
        let mut came_from: FastMap<Entity, Entity> = FastMap::default();
        let mut queue = std::collections::VecDeque::from([from]);
        while let Some(at) = queue.pop_front() {
            if at == to {
                let mut chain = vec![to];
                let mut back = to;
                while back != from {
                    back = came_from[&back];
                    chain.push(back);
                }
                chain.reverse();
                return Some(chain);
            }
            for (next, _) in self.targets(at) {
                if *next != from && !came_from.contains_key(next) {
                    came_from.insert(*next, at);
                    queue.push_back(*next);
                }
            }
        }
        None
    }

    /// Every entity with a chain of pairs to `target`, breadth first: its sources, then theirs.
    pub(crate) fn sources_reaching(&self, target: Entity) -> Vec<Entity> {
        let mut found: Vec<Entity> = Vec::new();
        let mut at = 0;
        let mut frontier = vec![target];
        while let Some(next) = frontier.pop() {
            for source in self.sources(next) {
                if *source != target && !found.contains(source) {
                    found.push(*source);
                }
            }
            if at < found.len() {
                frontier.push(found[at]);
                at += 1;
            }
        }
        found
    }

    fn pair_mut(&mut self, source: Entity, target: Entity) -> Option<&mut D> {
        self.version = crate::storage::next_version();
        self.forward
            .get_mut(source)
            .iter_mut()
            .find(|(t, _)| *t == target)
            .map(|(_, data)| data)
    }
}

/// A relation's pairs with the data type erased, for despawns and the query language.
trait AnyRelation: Send + Sync {
    /// An empty store of the same relation, for a world copying this one's registries.
    fn empty(&self) -> Box<dyn AnyRelation>;

    /// Removes every pair the entity is in, either side.
    fn forget(&mut self, entity: Entity);
    fn has_targets(&self, source: Entity) -> bool;
    fn has_pair(&self, source: Entity, target: Entity) -> bool;
    fn reaches(&self, source: Entity, target: Entity) -> bool;
    fn sources_of(&self, target: Entity) -> Vec<Entity>;
    fn targets_of(&self, source: Entity) -> Vec<Entity>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    /// Its structural mark.
    fn version(&self) -> u64;
}

impl<D: Send + Sync + 'static> AnyRelation for RelationStore<D> {
    fn empty(&self) -> Box<dyn AnyRelation> {
        Box::new(RelationStore::<D>::new())
    }

    fn version(&self) -> u64 {
        self.version
    }

    fn forget(&mut self, entity: Entity) {
        self.version = crate::storage::next_version();
        for (target, _) in self.forward.take(entity) {
            if let Some(sources) = self.backward.get_mut(&target) {
                sources.retain(|s| *s != entity);
                if sources.is_empty() {
                    self.backward.remove(&target);
                }
            }
        }
        if let Some(sources) = self.backward.remove(&entity) {
            for source in sources {
                if let Some(at) = self
                    .forward
                    .get(source)
                    .iter()
                    .position(|(t, _)| *t == entity)
                {
                    self.forward.remove(source, at);
                }
            }
        }
    }

    fn has_targets(&self, source: Entity) -> bool {
        !self.targets(source).is_empty()
    }

    fn has_pair(&self, source: Entity, target: Entity) -> bool {
        self.targets(source).iter().any(|(t, _)| *t == target)
    }

    fn reaches(&self, source: Entity, target: Entity) -> bool {
        self.path(source, target)
            .is_some_and(|chain| chain.len() > 1)
    }

    fn sources_of(&self, target: Entity) -> Vec<Entity> {
        self.sources(target).to_vec()
    }

    fn targets_of(&self, source: Entity) -> Vec<Entity> {
        self.targets(source).iter().map(|(t, _)| *t).collect()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Every relation of one world, by id.
#[derive(Default)]
pub struct Relations {
    stores: Vec<Box<dyn AnyRelation>>,
    /// Each relation's reflection, if saves hold it.
    reflections: Vec<Option<crate::reflect::RelationReflection>>,
    traits: Vec<Traits>,
    names: Vec<&'static str>,
    /// Looked up, never iterated.
    by_type: FastMap<TypeId, RelationId>,
}

impl std::fmt::Debug for Relations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relations")
            .field("names", &self.names)
            .finish()
    }
}

impl Relations {
    /// A relation's id, adding it on first sight.
    pub fn register<R: Relation>(&mut self) -> RelationId {
        if let Some(id) = self.by_type.get(&TypeId::of::<R>()) {
            return *id;
        }
        let id = RelationId(u32::try_from(self.stores.len()).expect("under 2^32 relations"));
        self.stores.push(Box::new(RelationStore::<R::Data>::new()));
        self.reflections.push(R::REFLECT);
        self.traits.push(Traits {
            transitive: R::TRANSITIVE,
            cleanup: R::CLEANUP,
            fragmenting: R::FRAGMENTING,
        });
        self.names.push(std::any::type_name::<R>());
        self.by_type.insert(TypeId::of::<R>(), id);
        id
    }

    /// The same relations with no pairs, for a world copying this one's registries.
    pub(crate) fn empty_copy(&self) -> Relations {
        Relations {
            stores: self.stores.iter().map(|s| s.empty()).collect(),
            reflections: self.reflections.clone(),
            traits: self.traits.clone(),
            names: self.names.clone(),
            by_type: self.by_type.clone(),
        }
    }

    pub(crate) fn store<R: Relation>(&self) -> Option<&RelationStore<R::Data>> {
        let id = self.by_type.get(&TypeId::of::<R>())?;
        self.stores[id.0 as usize].as_any().downcast_ref()
    }

    fn store_mut<R: Relation>(&mut self) -> &mut RelationStore<R::Data> {
        let id = self.register::<R>();
        self.stores[id.0 as usize]
            .as_any_mut()
            .downcast_mut()
            .expect("stores are keyed by their relation")
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.stores.is_empty()
    }

    /// The reflected relations, in registration order.
    pub(crate) fn reflections(
        &self,
    ) -> impl Iterator<Item = crate::reflect::RelationReflection> + '_ {
        self.reflections.iter().filter_map(|r| *r)
    }

    /// The relations a game registered with no reflection, by type name, in registration order.
    pub(crate) fn unreflected_names(&self) -> Vec<&'static str> {
        self.names
            .iter()
            .zip(&self.reflections)
            .filter(|(name, r)| r.is_none() && !name.starts_with("engine_ecs::"))
            .map(|(name, _)| *name)
            .collect()
    }

    /// The reflected relations with their structural marks, in registration order.
    pub(crate) fn reflections_with_versions(
        &self,
    ) -> impl Iterator<Item = (crate::reflect::RelationReflection, u64)> + '_ {
        self.reflections
            .iter()
            .zip(&self.stores)
            .filter_map(|(r, store)| r.map(|r| (r, store.version())))
    }

    /// Removes every pair the entity is in, in every relation.
    pub(crate) fn forget(&mut self, entity: Entity) {
        for store in &mut self.stores {
            store.forget(entity);
        }
    }

    /// The relations named this, by short name or full path.
    pub(crate) fn by_name(&self, name: &str) -> Vec<RelationId> {
        let short = crate::dsl::short_name;
        let full: Vec<RelationId> = (0..self.names.len())
            .filter(|at| self.names[*at] == name)
            .map(|at| RelationId(at as u32))
            .collect();
        if !full.is_empty() {
            return full;
        }
        (0..self.names.len())
            .filter(|at| short(self.names[*at]) == name)
            .map(|at| RelationId(at as u32))
            .collect()
    }

    /// A relation's full path.
    pub(crate) fn full_name(&self, id: RelationId) -> &'static str {
        self.names[id.0 as usize]
    }

    /// A relation's short name.
    pub(crate) fn name(&self, id: RelationId) -> String {
        crate::dsl::short_name(self.names[id.0 as usize])
    }

    /// Whether an entity satisfies one pair term. A transitive relation's specific target counts through
    /// chains.
    pub(crate) fn matches(&self, term: PairTerm, source: Entity) -> bool {
        let one = |at: usize| {
            let store = self.stores[at].as_ref();
            match term.target {
                Some(target) if self.traits[at].transitive => store.reaches(source, target),
                Some(target) => store.has_pair(source, target),
                None => store.has_targets(source),
            }
        };
        match term.relation {
            Some(id) => one(id.0 as usize),
            None => (0..self.stores.len()).any(one),
        }
    }

    /// The first relation that refuses to let `target` go, with its sources.
    fn refusing(&self, target: Entity) -> Option<RelationError> {
        (0..self.stores.len()).find_map(|at| {
            let sources = self.stores[at].sources_of(target);
            (self.traits[at].cleanup == Cleanup::Refuse && !sources.is_empty()).then(|| {
                RelationError::Refused {
                    relation: crate::dsl::short_name(self.names[at]),
                    target,
                    sources,
                }
            })
        })
    }

    /// Whether a relation's specific target is matched by its mark alone: fragmenting, and not
    /// transitive, whose chains a mark can't show.
    pub(crate) fn marks_match(&self, id: RelationId) -> bool {
        let traits = self.traits[id.0 as usize];
        traits.fragmenting && !traits.transitive
    }

    /// A source's direct targets through one relation, or through any for `None`, in relation then
    /// pair order.
    pub(crate) fn direct_targets(
        &self,
        relation: Option<RelationId>,
        source: Entity,
    ) -> Vec<Entity> {
        match relation {
            Some(id) => self.stores[id.0 as usize].targets_of(source),
            None => self
                .stores
                .iter()
                .flat_map(|store| store.targets_of(source))
                .collect(),
        }
    }

    /// The sources of `target` in fragmenting relations that just remove the pair, by relation: their
    /// marks go when the target does.
    fn fragmenting_sources(&self, target: Entity) -> Vec<(RelationId, Vec<Entity>)> {
        (0..self.stores.len())
            .filter(|at| {
                self.traits[*at].fragmenting && self.traits[*at].cleanup == Cleanup::RemovePair
            })
            .map(|at| (RelationId(at as u32), self.stores[at].sources_of(target)))
            .filter(|(_, sources)| !sources.is_empty())
            .collect()
    }

    /// The sources despawning `target` despawns, by relation, each in the order the pairs were made.
    fn cascade(&self, target: Entity) -> Vec<Entity> {
        (0..self.stores.len())
            .filter(|at| self.traits[*at].cleanup == Cleanup::DespawnSources)
            .flat_map(|at| self.stores[at].sources_of(target))
            .collect()
    }
}

/// A component read from the row itself if it has one, else from the nearest ancestor through R that
/// does, as a query term: `Up<ChildOf, &Color>` (`DECISIONS.md`, "ECS fragmenting relations, ChildOf
/// and traversal, step 9"). A row with none up its chain doesn't qualify; `Option<Up<..>>` keeps it.
/// It follows a source's first target, and counts as a read of the component everywhere, since an
/// ancestor can be in any archetype.
pub struct Up<R, D>(PhantomData<fn() -> (R, D)>);

/// A row's pairs of one relation, as a query term: its targets with their data, in the order made. A row
/// with none doesn't qualify; `Option<Pairs<R>>` keeps it.
pub struct Pairs<R>(PhantomData<fn() -> R>);

impl World {
    /// Makes the pair (R, target) on `source` with this data, or replaces its data, by R's traits. Never
    /// moves either entity. Returns false, dropping `data`, if either handle is stale. Panics where
    /// [`World::try_relate`] would refuse: a pair that closes an acyclic relation's cycle.
    pub fn relate<R: Relation>(&mut self, source: Entity, target: Entity, data: R::Data) -> bool {
        match self.try_relate::<R>(source, target, data) {
            Ok(()) => true,
            Err(RelationError::Stale { .. }) => false,
            Err(error) => self.refused(&error),
        }
    }

    /// Panics with a refusal, naming the system whose command it was, if it was one.
    pub(crate) fn refused(&self, error: &RelationError) -> ! {
        match &self.recorder {
            Some(system) => panic!("{error} (a command from system `{system}`)"),
            None => panic!("{error}"),
        }
    }

    /// Makes the pair (R, target) on `source`, or replaces its data, by R's traits: an exclusive
    /// relation's new target replaces the old pair, and a symmetric one also makes (target, source).
    /// Refuses a stale handle, and a pair that would close an acyclic relation's cycle.
    pub fn try_relate<R: Relation>(
        &mut self,
        source: Entity,
        target: Entity,
        data: R::Data,
    ) -> Result<(), RelationError> {
        for entity in [source, target] {
            if !self.contains(entity) {
                return Err(RelationError::Stale { entity });
            }
        }
        let store = self.components.relations.store_mut::<R>();
        if R::ACYCLIC {
            let cycle = if source == target {
                Some(vec![source])
            } else {
                store.path(target, source)
            };
            if let Some(path) = cycle {
                let mut chain = vec![source];
                chain.extend(path);
                return Err(RelationError::Cycle {
                    relation: crate::dsl::short_name(std::any::type_name::<R>()),
                    chain,
                });
            }
        }
        let mirrored = (R::SYMMETRIC && source != target).then(|| R::reverse(&data));
        // Pairs gone and made, for a fragmenting relation's marks.
        let mut gone = Vec::new();
        if R::EXCLUSIVE {
            let old: Vec<Entity> = store
                .targets(source)
                .iter()
                .map(|(t, _)| *t)
                .filter(|t| *t != target)
                .collect();
            for other in old {
                store.unrelate(source, other);
                gone.push((source, other));
                if R::SYMMETRIC {
                    store.unrelate(other, source);
                    gone.push((other, source));
                }
            }
        }
        store.relate(source, target, data);
        let mut made = vec![(source, target)];
        if let Some(copy) = mirrored {
            store.relate(target, source, copy);
            made.push((target, source));
        }
        if R::FRAGMENTING {
            let relation = self.components.relations.register::<R>();
            for (from, to) in gone {
                if let Some(mark) = self.components.existing_pair_mark(relation, to) {
                    self.remove_mark(from, mark);
                }
            }
            for (from, to) in made {
                let mark = self.components.pair_mark(relation, to);
                self.add_mark(from, mark);
            }
        }
        Ok(())
    }

    /// Removes the pair (R, target) from `source`, returning its data, if it was there. A symmetric
    /// relation's other side goes too.
    pub fn unrelate<R: Relation>(&mut self, source: Entity, target: Entity) -> Option<R::Data> {
        let store = self.components.relations.store_mut::<R>();
        let mirrored = R::SYMMETRIC && store.unrelate(target, source).is_some();
        let data = store.unrelate(source, target);
        if R::FRAGMENTING {
            let relation = self.components.relations.register::<R>();
            if data.is_some()
                && let Some(mark) = self.components.existing_pair_mark(relation, target)
            {
                self.remove_mark(source, mark);
            }
            if mirrored && let Some(mark) = self.components.existing_pair_mark(relation, source) {
                self.remove_mark(target, mark);
            }
        }
        data
    }

    /// The first target through R, step by step from `entity`, for at most as many steps as there are
    /// live entities, so a relation that allows cycles still ends.
    fn ancestors<R: Relation>(&self, entity: Entity) -> impl Iterator<Item = Entity> + '_ {
        let store = self.components.relations.store::<R>();
        let mut at = entity;
        std::iter::from_fn(move || {
            let (next, _) = store?.targets(at).first()?;
            at = *next;
            Some(at)
        })
        .take(self.len() as usize)
    }

    /// How many first targets through R lead up from `entity` to a root: 0 for a root.
    pub(crate) fn depth<R: Relation>(&self, entity: Entity) -> u32 {
        self.ancestors::<R>(entity).count() as u32
    }

    /// `T` from `entity` itself, else from the nearest ancestor through R that has it.
    pub(crate) fn up<R: Relation, T: crate::component::Component>(
        &self,
        entity: Entity,
    ) -> Option<&T> {
        self.get::<T>(entity)
            .or_else(|| self.ancestors::<R>(entity).find_map(|at| self.get::<T>(at)))
    }

    /// The nearest prefab up `entity`'s IsA chain that owns a component, not counting `entity`.
    fn nearest_owner(&self, id: crate::component::ComponentId, entity: Entity) -> Option<Entity> {
        self.ancestors::<IsA>(entity)
            .find(|at| self.owns_erased(id, *at).is_some())
    }

    /// `T` from the nearest prefab up the IsA chain that owns it, on or off, as `get` reads.
    pub(crate) fn inherited_value<T: crate::component::Component>(
        &self,
        entity: Entity,
    ) -> Option<&T> {
        let id = self.components.id_of(std::any::TypeId::of::<T>())?;
        self.get_owned::<T>(self.nearest_owner(id, entity)?)
    }

    /// `T` from the nearest prefab up the IsA chain that owns it, if it's on there, as a query reads.
    pub(crate) fn inherited<T: crate::component::Component>(&self, entity: Entity) -> Option<&T> {
        let id = self.components.id_of(std::any::TypeId::of::<T>())?;
        let owner = self.nearest_owner(id, entity)?;
        if self.owns_erased(id, owner) != Some(true) {
            return None;
        }
        self.get_owned::<T>(owner)
    }

    /// Whether an entity has a component on, owned or else from the nearest prefab that owns it, for an
    /// inheriting component.
    pub(crate) fn has_on_erased(&self, id: crate::component::ComponentId, entity: Entity) -> bool {
        if let Some(on) = self.owns_erased(id, entity) {
            return on;
        }
        self.components.info(id).instance == crate::component::Instance::Inherit
            && self
                .nearest_owner(id, entity)
                .is_some_and(|owner| self.owns_erased(id, owner) == Some(true))
    }

    /// Whether an entity inherits `T`, on, from a prefab, owning none itself.
    pub(crate) fn inherits_on<T: crate::component::Component>(&self, entity: Entity) -> bool {
        self.components
            .id_of(std::any::TypeId::of::<T>())
            .is_some_and(|id| {
                self.nearest_owner(id, entity)
                    .is_some_and(|owner| self.owns_erased(id, owner) == Some(true))
            })
    }

    /// Makes an instance of a prefab: a new entity with (IsA, prefab), its own copy of each `Copy`
    /// component found up the prefab's IsA chain (the nearest wins), and an instance of each of the
    /// prefab's `ChildOf` children as its own children, in the order they were made children. `Inherit`
    /// components are read through, and `Skip` ones, `Prefab` among them, are left behind. Returns
    /// `None` if the handle is stale. Panics if a copied component has no `fn instance_copy`.
    pub fn instantiate(&mut self, prefab: Entity) -> Option<Entity> {
        if !self.contains(prefab) {
            return None;
        }
        let instance = self.spawn(());
        let mut chain = vec![prefab];
        chain.extend(self.ancestors::<IsA>(prefab));
        let mut seen = Vec::new();
        for owner in chain {
            for (id, copy) in self.copied_components(owner) {
                if !seen.contains(&id) {
                    seen.push(id);
                    copy(self, owner, instance);
                }
            }
        }
        self.relate::<IsA>(instance, prefab, ());
        for child in self.children(prefab) {
            if let Some(copy) = self.instantiate(child) {
                self.relate::<ChildOf>(copy, instance, ());
            }
        }
        Some(instance)
    }

    /// The components an entity owns, with how to copy each that's copied: its archetype's in signature
    /// order, then its sparse ones in registration order.
    fn copied_components(
        &self,
        entity: Entity,
    ) -> Vec<(crate::component::ComponentId, crate::component::CopyFn)> {
        let Some(at) = self.location(entity) else {
            return Vec::new();
        };
        let components = &self.components;
        let dense = self.archetypes[at.archetype() as usize]
            .signature()
            .iter()
            .copied();
        let sparse = components.sparse_ids().filter(|id| {
            let info = components.info(*id);
            self.sparse.contains_erased(info.type_id, entity)
        });
        dense
            .chain(sparse)
            .filter_map(|id| components.info(id).copy.map(|copy| (id, copy)))
            .collect()
    }

    /// Gives an instance its own copy of a component it inherits, so `&mut T` reaches it. Returns
    /// whether it owns one now; false if there was nothing to copy. Panics if `T` has no
    /// `fn instance_copy`.
    pub fn override_component<T: crate::component::Component>(&mut self, entity: Entity) -> bool {
        if self.get_owned::<T>(entity).is_some() {
            return true;
        }
        let Some(id) = self.components.id_of(std::any::TypeId::of::<T>()) else {
            return false;
        };
        let Some(owner) = self.nearest_owner(id, entity) else {
            return false;
        };
        let Some(value) = self.get_owned::<T>(owner).map(T::instance_copy) else {
            return false;
        };
        let off = self.is_enabled::<T>(owner) == Some(false);
        self.insert(entity, value);
        if off {
            self.set_enabled::<T>(entity, false);
        }
        true
    }

    /// A child's parent, through `ChildOf`.
    pub fn parent(&self, child: Entity) -> Option<Entity> {
        self.targets::<ChildOf>(child)
            .next()
            .map(|(parent, _)| parent)
    }

    /// A parent's children, through `ChildOf`, in the order they were made children.
    pub fn children(&self, parent: Entity) -> Vec<Entity> {
        self.sources::<ChildOf>(parent).collect()
    }

    /// Whether a chain of R's pairs leads from `source` to `target`, one pair or more.
    pub fn reaches<R: Relation>(&self, source: Entity, target: Entity) -> bool {
        self.components
            .relations
            .store::<R>()
            .is_some_and(|store| store.reaches(source, target))
    }

    /// The sources a specific-target lookup of R finds: direct ones, or every chain's for a transitive
    /// relation, breadth first.
    pub(crate) fn sources_for_lookup<R: Relation>(&self, target: Entity) -> Vec<Entity> {
        let Some(store) = self.components.relations.store::<R>() else {
            return Vec::new();
        };
        if R::TRANSITIVE {
            store.sources_reaching(target)
        } else {
            store.sources(target).to_vec()
        }
    }

    /// Removes an entity, by every relation's cleanup policy: refused while a relation that refuses
    /// has pairs pointing at it; otherwise it goes, its pairs go, and a relation that despawns sources
    /// despawns them after it. Returns `Ok(false)` if the handle is stale.
    pub fn try_despawn(&mut self, entity: Entity) -> Result<bool, RelationError> {
        if !self.contains(entity) {
            return Ok(false);
        }
        if let Some(refusal) = self.components.relations.refusing(entity) {
            return Err(refusal);
        }
        let cascade = self.components.relations.cascade(entity);
        // A fragmenting relation that only removes the pair takes its mark off each source.
        for (relation, sources) in self.components.relations.fragmenting_sources(entity) {
            if let Some(mark) = self.components.existing_pair_mark(relation, entity) {
                for source in sources {
                    self.remove_mark(source, mark);
                }
            }
        }
        self.despawn_one(entity);
        for source in cascade {
            if self.contains(source) {
                self.try_despawn(source)?;
            }
        }
        Ok(true)
    }

    /// Removes an entity, dropping its components, by every relation's cleanup policy. Returns false,
    /// doing nothing, if the handle is stale. Panics where [`World::try_despawn`] would refuse.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        match self.try_despawn(entity) {
            Ok(despawned) => despawned,
            Err(error) => self.refused(&error),
        }
    }

    /// Whether `source` has the pair (R, target).
    pub fn has_pair<R: Relation>(&self, source: Entity, target: Entity) -> bool {
        self.pair::<R>(source, target).is_some()
    }

    /// The data of the pair (R, target) on `source`, if it has one.
    pub fn pair<R: Relation>(&self, source: Entity, target: Entity) -> Option<&R::Data> {
        self.components
            .relations
            .store::<R>()?
            .targets(source)
            .iter()
            .find(|(t, _)| *t == target)
            .map(|(_, data)| data)
    }

    /// The data of the pair (R, target) on `source` to change, if it has one.
    pub fn pair_mut<R: Relation>(
        &mut self,
        source: Entity,
        target: Entity,
    ) -> Option<&mut R::Data> {
        self.components
            .relations
            .store_mut::<R>()
            .pair_mut(source, target)
    }

    /// `source`'s targets in R with their data, in the order the pairs were made.
    pub fn targets<R: Relation>(&self, source: Entity) -> impl Iterator<Item = (Entity, &R::Data)> {
        self.components
            .relations
            .store::<R>()
            .map_or(&[][..], |store| store.targets(source))
            .iter()
            .map(|(target, data)| (*target, data))
    }

    /// The entities with the pair (R, target), in the order the pairs were made.
    pub fn sources<R: Relation>(&self, target: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.components
            .relations
            .store::<R>()
            .map_or(&[][..], |store| store.sources(target))
            .iter()
            .copied()
    }
}
