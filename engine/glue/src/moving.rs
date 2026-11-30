//! Track B3b, moving solids in the ECS (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the
//! plan"). A [`SolidBody`] entity with a [`MovingSolid`] goes to its target each step, by whole
//! units through `Solids::move_solid` (B3a): every [`Body`] is carried or pushed by it, and an
//! actor it can't push clear is listed in [`Squishes`] for the game to decide. A [`SolidPath`]
//! sets the target along waypoints. Neither component is saved yet.

use engine_core::math::sqrt;
use engine_core::vec::IVec2;
use engine_ecs::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_physics::Actor;

use crate::areas::{SolidBody, SolidLinks};
use crate::bodies::{Body, Scenery};
use crate::clock::FixedDt;

/// Where a moving solid's box goes: its top left corner, in world units. Each step the box moves
/// to the whole units below it (by `floor`), so a fraction carries over.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct MovingSolid {
    pub target: (f64, f64),
}

/// A path for a [`MovingSolid`]'s top left corner: waypoints, a speed in units a second, and
/// whether it goes back and forth (else it goes round, from the last point back to the first).
#[derive(Component, Clone, Debug, PartialEq)]
#[component(opaque)]
pub struct SolidPath {
    pub points: Vec<(f64, f64)>,
    pub speed: f64,
    pub ping_pong: bool,
    /// How far it has gone, in units.
    pub travelled: f64,
}

impl SolidPath {
    /// A path from its first point. Panics with no points.
    pub fn new(points: Vec<(f64, f64)>, speed: f64, ping_pong: bool) -> SolidPath {
        assert!(!points.is_empty(), "a path needs a point");
        SolidPath {
            points,
            speed,
            ping_pong,
            travelled: 0.0,
        }
    }

    /// The legs it goes along: each point to the next, and the last back to the first when it
    /// goes round.
    fn legs(&self) -> Vec<((f64, f64), (f64, f64))> {
        let p = &self.points;
        let mut legs: Vec<_> = p.windows(2).map(|w| (w[0], w[1])).collect();
        if !self.ping_pong && p.len() > 1 {
            legs.push((p[p.len() - 1], p[0]));
        }
        legs
    }

    /// Where it is after `travelled` units.
    pub fn at(&self) -> (f64, f64) {
        let legs = self.legs();
        let len = |(a, b): ((f64, f64), (f64, f64))| {
            sqrt((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1))
        };
        let total: f64 = legs.iter().map(|&l| len(l)).sum();
        if total <= 0.0 {
            return self.points[0];
        }
        let mut d = if self.ping_pong {
            let t = self.travelled.rem_euclid(2.0 * total);
            if t > total { 2.0 * total - t } else { t }
        } else {
            self.travelled.rem_euclid(total)
        };
        for &leg in &legs {
            let l = len(leg);
            if d <= l {
                let f = if l > 0.0 { d / l } else { 0.0 };
                let ((x0, y0), (x1, y1)) = leg;
                return (x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
            }
            d -= l;
        }
        legs.last().map_or(self.points[0], |&(_, b)| b)
    }
}

/// This step's squishes: each an actor's entity and the moving solid's that squeezed it. Cleared
/// by [`move_solids`] each step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Squishes(pub Vec<(Entity, Entity)>);

/// For `Phase::PrePhysics`, before [`move_solids`]: each path goes on by its speed and sets its
/// solid's target.
pub fn follow_solid_paths(dt: Res<FixedDt>, mut paths: Query<(&mut SolidPath, &mut MovingSolid)>) {
    let dt = dt.0;
    paths.for_each(|(path, moving)| {
        path.travelled += path.speed * dt;
        moving.target = path.at();
    });
}

/// For `Phase::PrePhysics`, after [`crate::sync_solids`] (which gives each box its handle) and
/// before the controllers: each moving solid, in entity order, goes to its target, carrying and
/// pushing every body in entity order; its [`SolidBody`] follows, so the next sync leaves it.
pub fn move_solids(
    mut scenery: ResMut<Scenery>,
    links: Res<SolidLinks>,
    mut squishes: ResMut<Squishes>,
    mut movers: Query<(Entity, &MovingSolid, &mut SolidBody)>,
    mut bodies: Query<(Entity, &mut Body)>,
) {
    squishes.0.clear();
    let mut wanted: Vec<(Entity, (f64, f64))> = Vec::new();
    movers.for_each(|(entity, moving, _)| wanted.push((entity, moving.target)));
    if wanted.is_empty() {
        return;
    }
    wanted.sort_by_key(|(e, _)| *e);
    let mut actors: Vec<(Entity, Actor)> = Vec::new();
    bodies.for_each(|(entity, body)| actors.push((entity, body.0)));
    actors.sort_by_key(|(e, _)| *e);
    let solids = &mut scenery.0;
    let mut moved: Vec<(Entity, engine_physics::Aabb)> = Vec::new();
    for (entity, (tx, ty)) in wanted {
        let Some(&handle) = links.0.get(&entity) else {
            continue;
        };
        let Some(from) = solids.box_of(handle).map(|b| b.aabb) else {
            continue;
        };
        let to = IVec2::new(tx.floor() as i32, ty.floor() as i32);
        let by = to - from.pos;
        let mut refs: Vec<&mut Actor> = actors.iter_mut().map(|(_, a)| a).collect();
        for squish in solids.move_solid(handle, by, &mut refs) {
            squishes.0.push((actors[squish.actor].0, entity));
        }
        if let Some(b) = solids.box_of(handle) {
            moved.push((entity, b.aabb));
        }
    }
    movers.for_each(|(entity, _, body)| {
        if let Some((_, aabb)) = moved.iter().find(|(e, _)| *e == entity) {
            body.aabb = *aabb;
        }
    });
    bodies.for_each(|(entity, body)| {
        if let Ok(i) = actors.binary_search_by_key(&entity, |(e, _)| *e) {
            body.0 = actors[i].1;
        }
    });
}
