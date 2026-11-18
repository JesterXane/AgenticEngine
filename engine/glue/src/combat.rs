//! The combat kit in the ECS (track H step 2; `DECISIONS.md`, 2026-11-18, "Track H step 2, the
//! glue"). The game fills each fighter's [`Combatant`] every step (where it stands and its posed
//! shapes, from `engine_combat::CombatShapes::pose` or its own code); a target also has a
//! [`Health`]. [`resolve_hits`] tries each hitter-target pair once a step, hitters then targets in
//! `Key` order: a hitter's first hit shape (in its shapes' order) that meets one of the target's
//! hurt shapes lands, through the target's `Vitals`, and a target's safe time after damage stops
//! later hits that step. Landed hits go to [`CombatEvents`]; [`hit_stops`] queues their hit-stops
//! on the game's `ScaledClock`; [`step_health`] counts down by `ScaledDt` and records the push. The
//! game sets its own velocity from an event's impulse and moves by [`Health::moved`].
//!
//! The builder's own (not asked): `Health` wraps the combat crate's `Vitals` (a foreign type can't
//! be a component here); neither component is saved (private-field state, and rewritten each
//! step); each landed hit queues its own hit-stop, back to back as `ScaledClock` runs them;
//! `hit_stops` is its own system so a game without a clock needn't add it.

use engine_combat::{Outcome, Posed, Role, Vitals, meets};
use engine_core::scaled_clock::ScaledClock;
use engine_ecs::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};

use crate::flipbooks::ScaledDt;
use crate::keys::Key;

/// Where a fighter stands this step and its shapes, posed in the world (the game fills it).
#[derive(Component, Clone, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct Combatant {
    pub at: (f64, f64),
    pub shapes: Vec<Posed>,
}

/// A target's `Vitals`, and how far its push moved it along x this step.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct Health {
    pub vitals: Vitals,
    pub moved: f64,
}

impl Health {
    pub fn new(vitals: Vitals) -> Health {
        Health { vitals, moved: 0.0 }
    }
}

/// A landed hit: who hit whom, with which hit shape, and what it did.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatEvent {
    pub hitter: Entity,
    pub target: Entity,
    pub hit: String,
    pub outcome: Outcome,
}

/// This step's landed hits, in the order they landed; cleared by [`resolve_hits`] each step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CombatEvents(pub Vec<CombatEvent>);

/// One fighter as `resolve_hits` sees it this step.
struct Fighter {
    key: Key,
    entity: Entity,
    at: (f64, f64),
    shapes: Vec<Posed>,
    target: bool,
}

/// After the game has filled this step's `Combatant`s: every hitter-target pair, hitters then
/// targets by `Key`, lands the hitter's first hit shape that meets a hurt shape of the target.
pub fn resolve_hits(
    mut events: ResMut<CombatEvents>,
    mut fighters: Query<(Entity, &Key, &Combatant, Option<&mut Health>)>,
) {
    events.0.clear();
    let mut all: Vec<Fighter> = Vec::new();
    fighters.for_each(|(entity, key, combatant, health)| {
        all.push(Fighter {
            key: *key,
            entity,
            at: combatant.at,
            shapes: combatant.shapes.clone(),
            target: health.is_some(),
        });
    });
    all.sort_by_key(|f| f.key);
    for hitter in &all {
        for target in all.iter().filter(|t| t.target && t.entity != hitter.entity) {
            let landed = hitter.shapes.iter().find(|h| {
                matches!(h.role, Role::Hit { .. })
                    && target.shapes.iter().any(|hurt| meets(h, hurt))
            });
            let Some(shape) = landed else {
                continue;
            };
            let effect = shape.effect.unwrap_or_default();
            let Some((_, _, _, Some(health))) = fighters.get_mut(target.entity) else {
                continue;
            };
            if let Some(outcome) = health.vitals.take(&effect, hitter.at.0, target.at.0) {
                events.0.push(CombatEvent {
                    hitter: hitter.entity,
                    target: target.entity,
                    hit: shape.name.clone(),
                    outcome,
                });
            }
        }
    }
}

/// After [`resolve_hits`]: each landed hit's hit-stop, queued on the game's `ScaledClock`.
pub fn hit_stops(events: Res<CombatEvents>, mut clock: ResMut<ScaledClock>) {
    for event in &events.0 {
        let (seconds, scale) = event.outcome.hitstop;
        if seconds > 0.0 {
            clock.hit_stop(seconds, scale);
        }
    }
}

/// Each step, by `ScaledDt`: every target's safe time and stun count down, and its push's move
/// along x is recorded in [`Health::moved`].
pub fn step_health(dt: Res<ScaledDt>, mut healths: Query<&mut Health>) {
    healths.for_each(|health| {
        health.moved = health.vitals.step(dt.0);
    });
}
