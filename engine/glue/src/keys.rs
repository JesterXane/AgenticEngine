//! The per-entity key the module types are keyed by (`DECISIONS.md`, 2026-11-13, "Track G, the ECS
//! glue crate", Q3), and the per-kind settings row (Q5).

use std::collections::BTreeMap;

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::entity::Entity;
use engine_ecs::hook::HookWorld;
use engine_ecs::query::QueryState;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

/// An entity's key: saved, handed out by [`Keys`] and never reused, so dice, staggering and
/// tie-breaks keyed by it carry on unchanged after a load, where every [`Entity`] handle changes.
/// Its hash writes the same bytes as a `u32`, as the module replays' keys do.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[component(id = "engine_glue::Key", on_insert = file_key, on_replace = unfile_key)]
pub struct Key(pub u32);

impl StateHash for Key {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Which row of each per-kind settings table an entity uses (Q5). The tables are resources the
/// game fills at start, and aren't saved, so tuning changes reach old saves. Its hash writes the
/// same bytes as a `u16`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[component(id = "engine_glue::Kind")]
pub struct Kind(pub u16);

impl StateHash for Kind {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Which flock or herd an entity calls with: alarm calls are held to one per group in its gap
/// (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue steps 3 and 4: call groups and movement"). The
/// game sets it, a flock id; without one, an entity's [`Kind`] is its group. Groups and kinds
/// share one number space there. Its hash writes the bytes of a `u16`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[component(id = "engine_glue::Group")]
pub struct Group(pub u16);

impl StateHash for Group {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// The world's keys: the counter [`Keys::next_key`] hands them out from, and which entity holds
/// each. Insert it before the first [`Key`] is spawned.
///
/// [`Key`]'s hooks keep the map. Hooks don't fire during a load, and the map isn't saved, so call
/// [`rebuild_keys`] after one. The counter is saved.
///
/// A key can also be given explicitly, for tests or a game's fixed ids (the hunt's hunter is
/// `u32::MAX`). One another entity holds is refused with a panic. An explicit key at or past the
/// counter is remembered, so the counter skips it even after its holder goes.
#[derive(Reflect, Clone, Debug, Default, PartialEq)]
#[component(id = "engine_glue::Keys")]
pub struct Keys {
    /// The next number the counter tries.
    next: u32,
    /// Explicit keys at or past `next`, sorted, which the counter must skip.
    ahead: Vec<u32>,
    #[reflect(skip)]
    map: BTreeMap<u32, Entity>,
}

impl Keys {
    /// A key nobody has been handed: the counter's next number, skipping explicit keys ahead of
    /// it. Panics once every `u32` has been used.
    pub fn next_key(&mut self) -> Key {
        loop {
            let n = self.next;
            self.next = n.checked_add(1).expect("every u32 key has been handed out");
            match self.ahead.binary_search(&n) {
                Ok(i) => {
                    self.ahead.remove(i);
                }
                Err(_) => return Key(n),
            }
        }
    }

    /// The entity holding `key`, if any.
    pub fn entity(&self, key: Key) -> Option<Entity> {
        self.map.get(&key.0).copied()
    }

    /// How many keys are held.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    fn file(&mut self, key: Key, entity: Entity) {
        if let Some(&other) = self.map.get(&key.0)
            && other != entity
        {
            panic!("{key:?} is already held by {other:?}, so {entity:?} can't have it");
        }
        self.map.insert(key.0, entity);
        if key.0 >= self.next
            && let Err(i) = self.ahead.binary_search(&key.0)
        {
            self.ahead.insert(i, key.0);
        }
    }

    fn unfile(&mut self, key: Key, entity: Entity) {
        if self.map.get(&key.0) == Some(&entity) {
            self.map.remove(&key.0);
        }
    }
}

const NO_KEYS: &str = "a `Key` needs the `Keys` resource: insert `Keys::default()` first";

fn file_key(world: &mut HookWorld<'_>, entity: Entity) {
    let key = *world.get::<Key>(entity).expect("the hook's own component");
    world
        .resource_mut::<Keys>()
        .expect(NO_KEYS)
        .file(key, entity);
}

fn unfile_key(world: &mut HookWorld<'_>, entity: Entity) {
    let key = *world.get::<Key>(entity).expect("the hook's own component");
    world
        .resource_mut::<Keys>()
        .expect(NO_KEYS)
        .unfile(key, entity);
}

/// Files every [`Key`] in `world` again, from scratch. Hooks don't fire during a load, so call it
/// after one. Panics if `world` has no [`Keys`], or if two entities hold one key.
pub fn rebuild_keys(world: &mut World) {
    let mut held: Vec<(Key, Entity)> = Vec::new();
    QueryState::<(Entity, &Key)>::new(world).for_each(world, |(e, &k)| held.push((k, e)));
    let keys = world.resource_mut::<Keys>().expect(NO_KEYS);
    keys.map.clear();
    for (key, entity) in held {
        keys.file(key, entity);
    }
}
