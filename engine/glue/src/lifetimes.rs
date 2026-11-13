//! M7's one-shot effects (`docs/design/g-ecs-glue.md`, section 5, "M7 particles and juice"): a
//! continuous emitter rides in extraction's `Drawn` as it is, so it needs no wrapper; an effect
//! that should go after a while, such as a hit puff, carries a [`Lifetime`].

use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::{Component, Reflect};

/// Steps left. [`lifetimes`] counts it down and despawns the entity on the step it reaches 0.
/// Saved, with the fixed id `engine_glue::Lifetime`; its hash writes the bytes of a `u32`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq, Eq)]
#[component(id = "engine_glue::Lifetime")]
pub struct Lifetime(pub u32);

impl StateHash for Lifetime {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// For `Phase::PostPhysics`: every [`Lifetime`] loses a step, and an entity whose lifetime is
/// then 0 is despawned. So `Lifetime(n)` lives through `n` steps (one at least).
pub fn lifetimes(mut commands: Commands, mut lives: Query<(Entity, &mut Lifetime)>) {
    lives.for_each(|(e, life)| {
        life.0 = life.0.saturating_sub(1);
        if life.0 == 0 {
            commands.despawn(e);
        }
    });
}
