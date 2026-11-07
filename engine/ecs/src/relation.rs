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
    /// Each source's targets with their data, in the order made. Looked up, never iterated.
    forward: FastMap<Entity, Vec<(Entity, D)>>,
    /// Each target's sources, in the order made.
    backward: FastMap<Entity, Vec<Entity>>,
}

impl<D> RelationStore<D> {
    fn new() -> RelationStore<D> {
        RelationStore {
            forward: FastMap::default(),
            backward: FastMap::default(),
        }
    }

    /// Makes a pair, or replaces its data, returning the old data.
    fn relate(&mut self, source: Entity, target: Entity, data: D) -> Option<D> {
        let targets = self.forward.entry(source).or_default();
        if let Some(pair) = targets.iter_mut().find(|(t, _)| *t == target) {
            return Some(std::mem::replace(&mut pair.1, data));
        }
        targets.push((target, data));
        self.backward.entry(target).or_default().push(source);
        None
    }

    fn unrelate(&mut self, source: Entity, target: Entity) -> Option<D> {
        let targets = self.forward.get_mut(&source)?;
        let at = targets.iter().position(|(t, _)| *t == target)?;
        let (_, data) = targets.remove(at);
        if targets.is_empty() {
            self.forward.remove(&source);
        }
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
        self.forward.get(&source).map_or(&[], Vec::as_slice)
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
        self.forward
            .get_mut(&source)?
            .iter_mut()
            .find(|(t, _)| *t == target)
            .map(|(_, data)| data)
    }
}

/// A relation's pairs with the data type erased, for despawns and the query language.
trait AnyRelation: Send + Sync {
    /// Removes every pair the entity is in, either side.
    fn forget(&mut self, entity: Entity);
    fn has_targets(&self, source: Entity) -> bool;
    fn has_pair(&self, source: Entity, target: Entity) -> bool;
    fn reaches(&self, source: Entity, target: Entity) -> bool;
    fn sources_of(&self, target: Entity) -> Vec<Entity>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

impl<D: Send + Sync + 'static> AnyRelation for RelationStore<D> {
    fn forget(&mut self, entity: Entity) {
        if let Some(targets) = self.forward.remove(&entity) {
            for (target, _) in targets {
                if let Some(sources) = self.backward.get_mut(&target) {
                    sources.retain(|s| *s != entity);
                    if sources.is_empty() {
                        self.backward.remove(&target);
                    }
                }
            }
        }
        if let Some(sources) = self.backward.remove(&entity) {
            for source in sources {
                if let Some(targets) = self.forward.get_mut(&source) {
                    targets.retain(|(t, _)| *t != entity);
                    if targets.is_empty() {
                        self.forward.remove(&source);
                    }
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
        self.traits.push(Traits {
            transitive: R::TRANSITIVE,
            cleanup: R::CLEANUP,
        });
        self.names.push(std::any::type_name::<R>());
        self.by_type.insert(TypeId::of::<R>(), id);
        id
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

    /// The sources despawning `target` despawns, by relation, each in the order the pairs were made.
    fn cascade(&self, target: Entity) -> Vec<Entity> {
        (0..self.stores.len())
            .filter(|at| self.traits[*at].cleanup == Cleanup::DespawnSources)
            .flat_map(|at| self.stores[at].sources_of(target))
            .collect()
    }
}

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
        if R::EXCLUSIVE {
            let old: Vec<Entity> = store
                .targets(source)
                .iter()
                .map(|(t, _)| *t)
                .filter(|t| *t != target)
                .collect();
            for other in old {
                store.unrelate(source, other);
                if R::SYMMETRIC {
                    store.unrelate(other, source);
                }
            }
        }
        store.relate(source, target, data);
        if let Some(copy) = mirrored {
            store.relate(target, source, copy);
        }
        Ok(())
    }

    /// Removes the pair (R, target) from `source`, returning its data, if it was there. A symmetric
    /// relation's other side goes too.
    pub fn unrelate<R: Relation>(&mut self, source: Entity, target: Entity) -> Option<R::Data> {
        let store = self.components.relations.store_mut::<R>();
        if R::SYMMETRIC {
            store.unrelate(target, source);
        }
        store.unrelate(source, target)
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
