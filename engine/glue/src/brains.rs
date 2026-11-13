//! M11 behavior as components (`docs/design/g-ecs-glue.md`, section 5, "M11 behavior"): each
//! entity's brain and intent, and a tree per kind. There is no ready-made tick system: a tree's
//! `Context` is built from the game's own data, so the game writes its own small `think`
//! system, rolling its dice with [`crate::dice`] (`DECISIONS.md`, 2026-11-13, "Track G, the ECS
//! glue crate", Q2).

use engine_behavior::{BrainState, Tree};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::Component;
use engine_ecs::component::Component;

use crate::keys::Kind;

/// An entity's memory of its tree. Its fields are private to M11, so it isn't saved (Q4). Its
/// hash is the brain's.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
#[component(opaque)]
pub struct Brain(pub BrainState);

impl StateHash for Brain {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// What an entity's tree asks it to do, in the game's own action type `A`, for the game's
/// systems to carry out. Its hash is the option's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Intent<A>(pub Option<A>);

/// Not reflected: `A` is the game's type. Marked opaque on purpose, so the reflection lint lists
/// it apart.
impl<A: Send + Sync + 'static> Component for Intent<A> {
    const OPAQUE_ON_PURPOSE: bool = true;
}

impl<A: StateHash> StateHash for Intent<A> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.is_some().hash_state(hasher);
        if let Some(a) = &self.0 {
            a.hash_state(hasher);
        }
    }
}

/// The trees, one per [`Kind`]: the game's, built at start and not saved.
pub struct Trees<A, C, K>(pub Vec<Tree<A, C, K>>);

impl<A, C, K> Trees<A, C, K> {
    /// `kind`'s tree. Panics, naming it, if there is none.
    pub fn get(&self, kind: Kind) -> &Tree<A, C, K> {
        self.0.get(kind.0 as usize).unwrap_or_else(|| {
            panic!(
                "{kind:?} has no tree in Trees, which has {} trees",
                self.0.len()
            )
        })
    }
}
