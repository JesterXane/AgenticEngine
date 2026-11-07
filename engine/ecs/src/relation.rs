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

/// A kind of pair, with the data each pair carries (`()` for none).
pub trait Relation: Send + Sync + 'static {
    type Data: Send + Sync + 'static;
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

    /// Whether an entity satisfies one pair term.
    pub(crate) fn matches(&self, term: PairTerm, source: Entity) -> bool {
        let one = |store: &dyn AnyRelation| match term.target {
            Some(target) => store.has_pair(source, target),
            None => store.has_targets(source),
        };
        match term.relation {
            Some(id) => one(self.stores[id.0 as usize].as_ref()),
            None => self.stores.iter().any(|store| one(store.as_ref())),
        }
    }
}

/// A row's pairs of one relation, as a query term: its targets with their data, in the order made. A row
/// with none doesn't qualify; `Option<Pairs<R>>` keeps it.
pub struct Pairs<R>(PhantomData<fn() -> R>);

impl World {
    /// Makes the pair (R, target) on `source` with this data, or replaces its data. Never moves either
    /// entity. Returns false, dropping `data`, if either handle is stale.
    pub fn relate<R: Relation>(&mut self, source: Entity, target: Entity, data: R::Data) -> bool {
        if !self.contains(source) || !self.contains(target) {
            return false;
        }
        self.components
            .relations
            .store_mut::<R>()
            .relate(source, target, data);
        true
    }

    /// Removes the pair (R, target) from `source`, returning its data, if it was there.
    pub fn unrelate<R: Relation>(&mut self, source: Entity, target: Entity) -> Option<R::Data> {
        self.components
            .relations
            .store_mut::<R>()
            .unrelate(source, target)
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
