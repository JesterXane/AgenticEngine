//! M8 collision as components and systems (`docs/design/g-ecs-glue.md`, section 5, "M8
//! collision"): bodies moved through the level's solids, and the crowd grid they find each other
//! by. What a bump does is the game's, read from [`Moved`].

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::Component;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_physics::{Actor, ActorGrid, Hit, Solids, Touch};

use crate::clock::FixedDt;
use crate::keys::Key;

/// A moving box: M8's [`Actor`]. Its hash is the actor's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body(pub Actor);

impl Body {
    /// The middle of its box on the plane, with the part of a unit it has yet to move: where its
    /// senses are, and where others sense it.
    pub fn middle(&self) -> Vec2 {
        self.0.pos.as_vec2() + self.0.remainder + self.0.size.as_vec2() * 0.5
    }
}

impl StateHash for Body {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// A body's velocity in units a second, on M8's plane. Its hash is the vector's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Velocity(pub Vec2);

impl StateHash for Velocity {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// This step's move: where the body stood at its start, and what stopped it on each axis.
/// [`move_bodies`] writes it. Not saved: it's rewritten every step.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct Moved {
    pub before: IVec2,
    pub hit_x: Option<Hit>,
    pub hit_y: Option<Hit>,
}

/// The level's solids: the game's, and not saved.
#[derive(Clone, Debug)]
pub struct Scenery(pub Solids);

/// The crowd grid, keyed by [`Key`]: every keyed body as it stood at the step's start. The game
/// makes it with the level's bounds and a cell size. Rebuilt each step by [`crowd`]; not saved.
#[derive(Clone, Debug)]
pub struct Crowd(pub ActorGrid<Key>);

/// For the start of `Phase::PrePhysics`: clears the crowd grid and fills it from every body with
/// a key, on its layers, so neighbours are found where everyone stood at the step's start. The
/// grid's queries come back sorted by key, so row order never shows.
pub fn crowd(mut grid: ResMut<Crowd>, mut bodies: Query<(&Key, &Body)>) {
    grid.0.clear();
    bodies.for_each(|(&key, body)| grid.0.insert(key, body.0.aabb(), body.0.layer));
}

/// For `Phase::Physics`: moves every body with a velocity by `velocity × dt` through the scenery,
/// along x and then y, and records the step's start and hits in its [`Moved`] if it has one.
/// Bodies don't block each other, so the order they're moved in changes nothing.
pub fn move_bodies(
    dt: Res<FixedDt>,
    scenery: Res<Scenery>,
    mut bodies: Query<(&mut Body, &Velocity, Option<&mut Moved>)>,
) {
    move_all(dt.0, &scenery.0, &mut bodies, Touch::Ignored);
}

/// For `Phase::Physics`, in place of [`move_bodies`]: the same moves, with M8's
/// [`Touch::Hits`], so a body pressing into a solid it touches by part of a unit a step is
/// stopped by it (in its [`Moved`]) on every side, every step. With [`move_bodies`] it is stopped
/// only on the steps its remainder rolls over a whole unit, now and then on a right or far side
/// and every step on a left or near one (`DECISIONS.md`, 2026-11-15, "Track G, the animals'
/// jitter"). A game whose other systems order themselves after `"move_bodies"` schedules this
/// with `.named("move_bodies")`.
pub fn move_bodies_touching(
    dt: Res<FixedDt>,
    scenery: Res<Scenery>,
    mut bodies: Query<(&mut Body, &Velocity, Option<&mut Moved>)>,
) {
    move_all(dt.0, &scenery.0, &mut bodies, Touch::Hits);
}

fn move_all(
    dt: f64,
    solids: &Solids,
    bodies: &mut Query<(&mut Body, &Velocity, Option<&mut Moved>)>,
    touch: Touch,
) {
    bodies.for_each(|(body, vel, moved)| {
        let before = body.0.pos;
        let hit_x = body.0.move_x_with(vel.0.x * dt, solids, touch);
        let hit_y = body.0.move_y_with(vel.0.y * dt, solids, touch);
        if let Some(moved) = moved {
            *moved = Moved {
                before,
                hit_x,
                hit_y,
            };
        }
    });
}
