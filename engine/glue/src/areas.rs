//! Track B4c, runtime solids and triggers as components (`DECISIONS.md`, 2026-11-17, "Track B4c,
//! triggers in the overlay and the ECS glue"): a [`SolidBody`] entity owns a box in the
//! [`Scenery`]'s solids, kept by [`sync_solids`]; a [`TriggerArea`] entity owns a trigger in the
//! [`TriggerSet`], stepped by [`step_triggers`] against every keyed [`Body`], its events naming
//! entities in [`TriggerEvents`]. Neither component is saved yet.

use std::collections::{BTreeMap, BTreeSet};

use engine_ecs::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::ResMut;
use engine_physics::{
    Aabb, SolidBox, SolidHandle, Trigger, TriggerActor, TriggerHandle, TriggerId, TriggerPhase,
    TriggerShape, Triggers,
};

use crate::bodies::{Body, Scenery};
use crate::keys::Key;

/// A solid box an entity owns: its box, its layers, and whether it blocks.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct SolidBody {
    pub aabb: Aabb,
    pub layer: u32,
    pub enabled: bool,
}

/// Which solid box each [`SolidBody`] entity owns. Kept by [`sync_solids`].
#[derive(Clone, Debug, Default)]
pub struct SolidLinks(pub BTreeMap<Entity, SolidHandle>);

/// For the start of `Phase::PrePhysics`: keeps the scenery's boxes as the [`SolidBody`]
/// entities say, by entity order (so slots come out the same each run): a box removed for each
/// entity gone, added for each new one, moved, enabled or disabled as its component changed, and
/// added again when its layers change.
pub fn sync_solids(
    mut scenery: ResMut<Scenery>,
    mut links: ResMut<SolidLinks>,
    mut bodies: Query<(Entity, &SolidBody)>,
) {
    let mut now: Vec<(Entity, SolidBody)> = Vec::new();
    bodies.for_each(|(entity, body)| now.push((entity, *body)));
    now.sort_by_key(|(entity, _)| *entity);
    let seen: BTreeSet<Entity> = now.iter().map(|(entity, _)| *entity).collect();
    let gone: Vec<Entity> = links
        .0
        .keys()
        .filter(|e| !seen.contains(e))
        .copied()
        .collect();
    let solids = &mut scenery.0;
    for entity in gone {
        if let Some(handle) = links.0.remove(&entity) {
            solids.remove_box(handle);
        }
    }
    for (entity, body) in now {
        let solid = SolidBox {
            aabb: body.aabb,
            layer: body.layer,
            height: None,
        };
        let current = links
            .0
            .get(&entity)
            .and_then(|&h| solids.box_of(h).map(|b| (h, *b)));
        let handle = match current {
            Some((h, b)) if b.layer == body.layer => {
                if b.aabb != body.aabb {
                    solids.move_box(h, body.aabb);
                }
                h
            }
            Some((h, _)) => {
                solids.remove_box(h);
                solids.add_box(solid)
            }
            None => solids.add_box(solid),
        };
        if solids.is_enabled(handle) != body.enabled {
            solids.set_enabled(handle, body.enabled);
        }
        links.0.insert(entity, handle);
    }
}

/// A trigger an entity owns: its area, and the actor layers it reports.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
#[component(opaque)]
pub struct TriggerArea {
    pub shape: TriggerShape,
    pub mask: u32,
}

/// The level's triggers, which trigger each [`TriggerArea`] entity owns, and who each slot and
/// actor key named at the last step (so exits name what was there). Kept by [`step_triggers`].
#[derive(Clone, Debug, Default)]
pub struct TriggerSet {
    pub triggers: Triggers,
    links: BTreeMap<Entity, TriggerHandle>,
    areas: BTreeMap<TriggerId, Entity>,
    actors: BTreeMap<u64, Entity>,
}

/// One area's news about one actor this step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaEvent {
    pub area: Entity,
    pub actor: Entity,
    pub phase: TriggerPhase,
}

/// This step's [`AreaEvent`]s, in the trigger set's order (by trigger slot, then actor key, then
/// exit before enter before stay). Rewritten by [`step_triggers`] every step.
#[derive(Clone, Debug, Default)]
pub struct TriggerEvents(pub Vec<AreaEvent>);

/// For `Phase::PostPhysics`, after the bodies moved: keeps the triggers as the [`TriggerArea`]
/// entities say (by entity order: removed, added, reshaped, and added again when the mask
/// changes), steps them with every body that has a [`Key`] (its key, box and layers), and writes
/// the events, naming entities: an exit names the area and actor as they were at the last step,
/// so a despawned one is still named.
pub fn step_triggers(
    mut set: ResMut<TriggerSet>,
    mut events: ResMut<TriggerEvents>,
    mut areas: Query<(Entity, &TriggerArea)>,
    mut bodies: Query<(Entity, &Key, &Body)>,
) {
    let set = &mut *set;
    let mut now: Vec<(Entity, TriggerArea)> = Vec::new();
    areas.for_each(|(entity, area)| now.push((entity, area.clone())));
    now.sort_by_key(|(entity, _)| *entity);
    let seen: BTreeSet<Entity> = now.iter().map(|(entity, _)| *entity).collect();
    let gone: Vec<Entity> = set
        .links
        .keys()
        .filter(|e| !seen.contains(e))
        .copied()
        .collect();
    let before_areas = set.areas.clone();
    for entity in gone {
        if let Some(handle) = set.links.remove(&entity) {
            set.triggers.remove(handle);
        }
    }
    for (entity, area) in now {
        let current = set
            .links
            .get(&entity)
            .and_then(|&h| set.triggers.get(h).map(|t| (h, t.clone())));
        let handle = match current {
            Some((h, t)) if t.mask == area.mask => {
                if t.shape != area.shape {
                    set.triggers.set_shape(h, area.shape);
                }
                h
            }
            Some((h, _)) => {
                set.triggers.remove(h);
                set.triggers.add(Trigger {
                    shape: area.shape,
                    mask: area.mask,
                })
            }
            None => set.triggers.add(Trigger {
                shape: area.shape,
                mask: area.mask,
            }),
        };
        set.links.insert(entity, handle);
    }
    set.areas = set.links.iter().map(|(&e, h)| (h.id(), e)).collect();

    let mut actors: Vec<TriggerActor> = Vec::new();
    let mut named: BTreeMap<u64, Entity> = BTreeMap::new();
    bodies.for_each(|(entity, key, body)| {
        let key = u64::from(key.0);
        actors.push(TriggerActor {
            key,
            aabb: body.0.aabb(),
            layer: body.0.layer,
        });
        named.insert(key, entity);
    });
    actors.sort_by_key(|a| a.key);
    let stepped = set.triggers.step(&actors);
    events.0.clear();
    for e in stepped {
        let (areas, actors) = match e.phase {
            TriggerPhase::Exit => (&before_areas, &set.actors),
            _ => (&set.areas, &named),
        };
        if let (Some(&area), Some(&actor)) = (areas.get(&e.trigger), actors.get(&e.actor)) {
            events.0.push(AreaEvent {
                area,
                actor,
                phase: e.phase,
            });
        }
    }
    set.actors = named;
}
