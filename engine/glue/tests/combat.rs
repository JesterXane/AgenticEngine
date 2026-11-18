//! Track H step 2, the combat core in the ECS (`DECISIONS.md`, 2026-11-18, "Track H step 2, the
//! glue"): the game fills each fighter's `Combatant { at, shapes }`; `resolve_hits` tries each
//! hitter-target pair once a step in `Key` order, lands hits on `Health` and writes
//! `CombatEvents`; `hit_stops` queues their hit-stops on the `ScaledClock`; `step_health` counts
//! down and records the push.

use engine_combat::{Area, HitEffect, Posed, Responses, Role, TargetSpec, Vitals};
use engine_core::scaled_clock::ScaledClock;
use engine_core::vec::IVec2;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    AreaEffect, CombatEvents, Combatant, Health, Key, Keys, ScaledDt, hit_stops, resolve_areas,
    resolve_hits, step_areas, step_health,
};
use engine_physics::{Aabb, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WANDERER: u32 = 1;
const CREATURE: u32 = 2;
const DT: f64 = 1.0 / 60.0;

fn bx(x: i32, y: i32, w: i32, h: i32) -> TriggerShape {
    TriggerShape::Box(Aabb::new(IVec2::new(x, y), IVec2::new(w, h)))
}

fn hurt(name: &str, layer: u32, shape: TriggerShape) -> Posed {
    Posed {
        name: name.into(),
        role: Role::Hurt { layer },
        shape,
        effect: None,
    }
}

fn hit(name: &str, mask: u32, shape: TriggerShape, effect: HitEffect) -> Posed {
    Posed {
        name: name.into(),
        role: Role::Hit { mask },
        shape,
        effect: Some(effect),
    }
}

fn bite() -> HitEffect {
    HitEffect {
        damage: 4,
        impulse: (0.0, 630.0),
        hitstop: (0.25, 0.1),
        ..HitEffect::default()
    }
}

fn world() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(CombatEvents::default());
    world.insert_resource(ScaledClock::new());
    world.insert_resource(ScaledDt(DT));
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, step_health);
    phases.add(Phase::PostPhysics, resolve_hits);
    phases.add(Phase::PostPhysics, hit_stops.after("resolve_hits"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

fn wanderer(world: &mut World, key: u32, x: i32) -> Entity {
    world.spawn((
        Key(key),
        Combatant {
            at: (x as f64 + 5.0, 0.0),
            shapes: vec![hurt("body", WANDERER, bx(x, 0, 10, 20))],
        },
        Health::new(Vitals::new(TargetSpec {
            health: 12,
            safe: 1.0,
        })),
    ))
}

fn beetle(world: &mut World, key: u32, x: i32) -> Entity {
    world.spawn((
        Key(key),
        Combatant {
            at: (x as f64 + 10.0, 0.0),
            shapes: vec![
                hit("bite", WANDERER, bx(x, 0, 20, 10), bite()),
                hit(
                    "thorns",
                    WANDERER,
                    bx(x, 0, 20, 10),
                    HitEffect {
                        damage: 8,
                        ..HitEffect::default()
                    },
                ),
                hurt("shell", CREATURE, bx(x, 0, 20, 10)),
            ],
        },
    ))
}

fn events(world: &World) -> Vec<(Entity, Entity, String, u32)> {
    world
        .resource::<CombatEvents>()
        .unwrap()
        .0
        .iter()
        .map(|e| (e.hitter, e.target, e.hit.clone(), e.outcome.damage))
        .collect()
}

fn health(world: &World, e: Entity) -> u32 {
    world.get::<Health>(e).unwrap().vitals.health()
}

#[test]
fn a_hit_lands_once_with_its_first_shape_and_its_hit_stop_is_queued() {
    let (mut world, mut phases) = world();
    let w = wanderer(&mut world, 1, 0);
    let b = beetle(&mut world, 2, 5);
    phases.run_step(&mut world);
    assert_eq!(
        events(&world),
        [(b, w, "bite".to_string(), 4)],
        "the bite, not the thorns too"
    );
    assert_eq!(health(&world, w), 8);
    assert!(world.resource::<ScaledClock>().unwrap().in_hit_stop());
    let e = &world.resource::<CombatEvents>().unwrap().0[0];
    assert_eq!(e.outcome.impulse, (0.0, -630.0));
}

#[test]
fn the_safe_time_stops_the_next_hits_and_events_are_cleared_each_step() {
    let (mut world, mut phases) = world();
    let w = wanderer(&mut world, 1, 0);
    beetle(&mut world, 2, 5);
    phases.run_step(&mut world);
    phases.run_step(&mut world);
    assert!(events(&world).is_empty(), "safe for a second");
    assert_eq!(health(&world, w), 8);
    for _ in 0..61 {
        phases.run_step(&mut world);
    }
    assert_eq!(health(&world, w), 4, "hit again once safe time is out");
}

#[test]
fn pairs_go_in_key_order_and_a_target_s_safe_time_stops_later_hitters() {
    let (mut world, mut phases) = world();
    let w = wanderer(&mut world, 5, 0);
    let late = beetle(&mut world, 9, 5);
    let early = beetle(&mut world, 3, 5);
    phases.run_step(&mut world);
    assert_eq!(
        events(&world),
        [(early, w, "bite".to_string(), 4)],
        "the lower key lands; the other meets a target in its safe time"
    );
    let _ = late;
}

#[test]
fn a_hit_meets_only_layers_in_its_mask_and_no_one_hits_themselves() {
    let (mut world, mut phases) = world();
    let b = beetle(&mut world, 1, 5);
    world.insert(
        b,
        Health::new(Vitals::new(TargetSpec {
            health: 4,
            safe: 0.0,
        })),
    );
    let other = beetle(&mut world, 2, 5);
    world.insert(
        other,
        Health::new(Vitals::new(TargetSpec {
            health: 4,
            safe: 0.0,
        })),
    );
    phases.run_step(&mut world);
    assert!(
        events(&world).is_empty(),
        "bites hurt wanderers, not shells"
    );
}

#[test]
fn a_stun_s_push_is_recorded_each_step() {
    let (mut world, mut phases) = world();
    let flare = HitEffect {
        stun: 1.5,
        push: (720.0, 6.0),
        ..HitEffect::default()
    };
    let lamp = world.spawn((
        Key(1),
        Combatant {
            at: (0.0, 0.0),
            shapes: vec![hit("flare", CREATURE, bx(0, 0, 100, 100), flare)],
        },
    ));
    let b = world.spawn((
        Key(2),
        Combatant {
            at: (50.0, 0.0),
            shapes: vec![hurt("shell", CREATURE, bx(40, 0, 20, 10))],
        },
        Health::new(Vitals::new(TargetSpec {
            health: 4,
            safe: 0.0,
        })),
    ));
    phases.run_step(&mut world);
    assert_eq!(events(&world), [(lamp, b, "flare".to_string(), 0)]);
    world.get_mut::<Combatant>(lamp).unwrap().shapes.clear();
    phases.run_step(&mut world);
    let moved = world.get::<Health>(b).unwrap().moved;
    assert!((moved - 720.0 * DT).abs() < 1e-9, "{moved}");
}

fn ring(world: &mut World, key: u32, reach: f64) -> Entity {
    let flare = HitEffect {
        stun: 1.5,
        damage: 1,
        ..HitEffect::default()
    };
    world.spawn((
        Key(key),
        Combatant {
            at: (0.0, 0.0),
            shapes: vec![hurt("lamp", WANDERER, bx(-5, -5, 10, 10))],
        },
        Health::new(Vitals::new(TargetSpec {
            health: 12,
            safe: 0.0,
        })),
        AreaEffect::new(Area::new("flare", (0.0, 0.0), reach, 0.1, CREATURE, flare)),
    ))
}

fn shell_at(world: &mut World, key: u32, x: i32) -> Entity {
    world.spawn((
        Key(key),
        Combatant {
            at: (x as f64 + 10.0, 0.0),
            shapes: vec![hurt("shell", CREATURE, bx(x, -5, 20, 10))],
        },
        Health::new(Vitals::new(TargetSpec {
            health: 4,
            safe: 0.0,
        })),
    ))
}

#[test]
fn an_area_hits_each_target_once_as_its_ring_reaches_it_nearer_first() {
    // `DECISIONS.md`, 2026-11-18, "Track H step 3, area effects".
    let (mut world, mut phases) = area_world();
    let lamp = ring(&mut world, 1, 120.0);
    let near = shell_at(&mut world, 2, 30);
    let far = shell_at(&mut world, 3, 100);
    let mut hits = Vec::new();
    for _ in 0..12 {
        phases.run_step(&mut world);
        hits.extend(events(&world));
    }
    assert_eq!(
        hits,
        [
            (lamp, near, "flare".to_string(), 1),
            (lamp, far, "flare".to_string(), 1)
        ],
        "each once, the nearer first; never its own owner"
    );
    assert!(world.get::<AreaEffect>(lamp).unwrap().spent);
    let late = shell_at(&mut world, 4, 50);
    phases.run_step(&mut world);
    assert!(events(&world).is_empty(), "a spent ring hits no newcomer");
    let _ = late;
}

/// The test world with the area systems too, after the hits and before the hit-stops.
fn area_world() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(CombatEvents::default());
    world.insert_resource(ScaledClock::new());
    world.insert_resource(ScaledDt(DT));
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, step_health);
    phases.add(Phase::PrePhysics, step_areas);
    phases.add(Phase::PostPhysics, resolve_hits);
    phases.add(Phase::PostPhysics, resolve_areas.after("resolve_hits"));
    phases.add(Phase::PostPhysics, hit_stops.after("resolve_areas"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

#[test]
fn a_stunned_hitter_harmless_while_stunned_lands_nothing() {
    // `DECISIONS.md`, 2026-11-18, "Track H step 4, creature responses": the beetle today.
    let (mut world, mut phases) = world();
    let w = wanderer(&mut world, 1, 0);
    let b = beetle(&mut world, 2, 5);
    let mut vitals = Vitals::with_responses(
        TargetSpec {
            health: 4,
            safe: 0.0,
        },
        Responses {
            harmless_while_stunned: true,
            ..Responses::default()
        },
    );
    let flare = HitEffect {
        stun: 1.5,
        ..HitEffect::default()
    };
    vitals.take_hit("flare", &flare, 0.0, 10.0).unwrap();
    world.insert(b, Health::new(vitals));
    phases.run_step(&mut world);
    assert!(events(&world).is_empty(), "stunned: harmless");
    assert_eq!(health(&world, w), 12);
}
