//! The relation index's query terms: [`Pairs<R>`] and the pair filters (`DECISIONS.md`, "ECS relation
//! index, step 7"). Kept with the other terms, which are `unsafe` traits; the index itself is in
//! [`crate::relation`].

use super::chunk::ChunkLayout;
use super::fetch::{FetchContext, QueryData, QueryFilter, ReadOnlyQueryData, Terms, With, Without};
use crate::component::Component;
use crate::component::{ComponentId, Components};
use crate::entity::Entity;
use crate::relation::{PairTerm, Pairs, Relation, RelationId, RelationStore, Up};
use crate::world::World;

// SAFETY: `declare` names the pair this reads, and it reads only the relation index, which changes only
// while the world is held mutably, so no query term can write it.
unsafe impl<R: Relation> QueryData for Pairs<R> {
    type Row<'a> = &'a [(Entity, R::Data)];
    type Ids = RelationId;
    type Cached = ();
    type Fetch<'a> = Option<&'a RelationStore<R::Data>>;

    fn ids(components: &mut Components) -> RelationId {
        components.relations.register::<R>()
    }

    fn declare(id: RelationId, terms: &mut Terms) {
        terms.pairs.push(PairTerm {
            relation: Some(id),
            target: None,
        });
    }

    fn matches(_: RelationId, _: &dyn Fn(ComponentId) -> bool) -> bool {
        true
    }

    fn cache(_: RelationId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(context: &FetchContext<'a>, (): &()) -> Option<&'a RelationStore<R::Data>> {
        context.relations().store::<R>()
    }

    #[inline]
    unsafe fn row<'a>(fetch: &Self::Fetch<'a>, _: usize, entity: Entity) -> Option<Self::Row<'a>> {
        let targets = (*fetch)?.targets(entity);
        (!targets.is_empty()).then_some(targets)
    }
}

// SAFETY: `Pairs<R>` writes nothing.
unsafe impl<R: Relation> ReadOnlyQueryData for Pairs<R> {}

// SAFETY: `passes` reads only the relation index.
unsafe impl<R: Relation> QueryFilter for With<Pairs<R>> {
    type Ids = RelationId;
    type Cached = ();
    type Fetch<'a> = Option<&'a RelationStore<R::Data>>;

    fn ids(components: &mut Components) -> RelationId {
        components.relations.register::<R>()
    }

    fn declare(id: RelationId, terms: &mut Terms) {
        terms.pairs.push(PairTerm {
            relation: Some(id),
            target: None,
        });
    }

    fn cache(_: RelationId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(context: &FetchContext<'a>, (): &()) -> Option<&'a RelationStore<R::Data>> {
        context.relations().store::<R>()
    }

    #[inline]
    unsafe fn passes(fetch: &Self::Fetch<'_>, _: usize, entity: Entity) -> bool {
        fetch.is_some_and(|store| !store.targets(entity).is_empty())
    }
}

// SAFETY: `passes` reads only the relation index.
unsafe impl<R: Relation> QueryFilter for Without<Pairs<R>> {
    type Ids = RelationId;
    type Cached = ();
    type Fetch<'a> = Option<&'a RelationStore<R::Data>>;

    fn ids(components: &mut Components) -> RelationId {
        components.relations.register::<R>()
    }

    fn declare(id: RelationId, terms: &mut Terms) {
        terms.no_pairs.push(PairTerm {
            relation: Some(id),
            target: None,
        });
    }

    fn cache(_: RelationId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(context: &FetchContext<'a>, (): &()) -> Option<&'a RelationStore<R::Data>> {
        context.relations().store::<R>()
    }

    #[inline]
    unsafe fn passes(fetch: &Self::Fetch<'_>, _: usize, entity: Entity) -> bool {
        !fetch.is_some_and(|store| !store.targets(entity).is_empty())
    }
}

// SAFETY: `declare` names `T` as a read, and as a read beyond the matched archetypes, since `row` reads
// it from ancestors anywhere; the aliasing check and the scheduler then keep every writer of `T` away
// for the visit. It reads the relation index, which changes only while the world is held mutably.
unsafe impl<R: Relation, T: Component> QueryData for Up<R, &T> {
    type Row<'a> = &'a T;
    type Ids = ComponentId;
    type Cached = ();
    type Fetch<'a> = &'a World;

    fn ids(components: &mut Components) -> ComponentId {
        components.relations.register::<R>();
        <&T as QueryData>::ids(components)
    }

    fn declare(id: ComponentId, terms: &mut Terms) {
        terms.reads.push(id);
        terms.reads_beyond.push(id);
    }

    fn matches(_: ComponentId, _: &dyn Fn(ComponentId) -> bool) -> bool {
        true
    }

    fn cache(_: ComponentId, _: &ChunkLayout, _: &dyn Fn(ComponentId) -> bool) {}

    unsafe fn fetch<'a>(context: &FetchContext<'a>, (): &()) -> &'a World {
        context.world()
    }

    #[inline]
    unsafe fn row<'a>(world: &Self::Fetch<'a>, _: usize, entity: Entity) -> Option<Self::Row<'a>> {
        world.up::<R, T>(entity)
    }
}

// SAFETY: `Up` writes nothing.
unsafe impl<R: Relation, T: Component> ReadOnlyQueryData for Up<R, &T> {}
