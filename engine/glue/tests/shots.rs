//! Glue step 5, M9: `Shot`, `Hurtbox`, the kinds and shapes, `cards`, `fly_shots`,
//! `spent_shots` and `launch` (`docs/design/g-ecs-glue.md`, section 5, "M9 projectiles";
//! section 10, tests 1, 4 and 5).

use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::commands::Commands;
use engine_ecs::message::MessageReader;
use engine_ecs::schedule::{IntoSystem, Phase, Phases, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    Body, CardForward, CardGrid, FixedDt, HurtShapes, Hurtbox, Key, Keys, Moved, ProjectileKinds,
    Scenery, Shot, ShotLimits, Velocity, WindNow, cards, fly_shots, launch, move_bodies,
    spent_shots,
};
use engine_physics::{
    Aabb, Actor, ActorGrid, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileHit,
    ProjectileKind, SolidBox, Solids, Wind, Zone,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SHOT: u32 = 1 << 1;
const GAME: u32 = 1 << 0;

fn kinds() -> ProjectileKinds {
    ProjectileKinds(vec![
        ProjectileKind {
            gravity: Vec3::new(0.0, 0.0, -981.0),
            drag: 0.0,
            half: 0.5,
            pierce: 0,
            solid_mask: SHOT,
            target_mask: GAME,
        },
        ProjectileKind {
            gravity: Vec3::new(0.0, 0.0, -981.0),
            drag: 0.4,
            half: 1.5,
            pierce: 2,
            solid_mask: SHOT,
            target_mask: GAME,
        },
    ])
}

fn shape() -> HurtShape {
    HurtShape::new(vec![Zone {
        name: "body",
        min: Vec2::new(-20.0, 0.0),
        max: Vec2::new(20.0, 60.0),
        multiplier: 1.0,
        priority: 0,
    }])
}

fn wind_of(v: Vec2) -> Wind {
    Wind {
        velocity: v,
        direction: v.normalized_or_zero(),
        speed: v.length(),
        angle: 0.0,
        swinging: false,
    }
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(WindNow(wind_of(Vec2::new(120.0, -40.0))));
    world.insert_resource(CardForward(Vec2::new(0.0, 1.0)));
    world.insert_resource(kinds());
    world.insert_resource(HurtShapes(vec![shape()]));
    world.insert_resource(CardGrid(ActorGrid::new(
        Aabb::new(IVec2::new(-500, -500), IVec2::new(3_000, 3_000)),
        100,
    )));
    world.insert_resource(ShotLimits {
        linger_steps: 2,
        max_flight: 0.51,
    });
    let wall = SolidBox {
        aabb: Aabb::new(IVec2::new(0, 1_200), IVec2::new(2_000, 20)),
        layer: SHOT,
        height: None,
    };
    world.insert_resource(Scenery(Solids::new(vec![wall], None, 200)));
    world
}

/// The hits `fly_shots` sends, as a game's system reads them.
#[derive(Default)]
struct Got(Vec<ProjectileHit<Key>>);

fn collect(mut hits: MessageReader<ProjectileHit<Key>>, mut got: ResMut<Got>) {
    got.0.extend(hits.read().copied());
}

fn centre(pos: IVec2, size: IVec2) -> Vec3 {
    Vec3::new(
        pos.x as f64 + 0.5 * size.x as f64,
        pos.y as f64 + 0.5 * size.y as f64,
        0.0,
    )
}

#[test]
fn cards_face_the_card_forward_from_the_steps_start_to_its_end() {
    let mut world = world();
    let actor = Actor::new(IVec2::new(100, 200), IVec2::new(30, 10), GAME, 0);
    let key = world.resource_mut::<Keys>().unwrap().next_key();
    let e = world.spawn((
        key,
        Body(actor),
        Velocity(Vec2::new(600.0, 300.0)),
        Moved::default(),
        Hurtbox {
            card: HurtCard::world_box(Vec3::ZERO, Vec3::ZERO, 0.0),
            shape: 0,
            layer: GAME,
            pose: None,
            half_depth: 7.0,
        },
    ));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, cards.after("move_bodies"));
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    let now = world.get::<Body>(e).unwrap().0;
    assert_eq!(now.pos, IVec2::new(110, 205));
    let forward = Vec2::new(0.0, 1.0);
    let expected = HurtCard::facing(
        centre(now.pos, now.size),
        centre(IVec2::new(100, 200), now.size),
        forward,
        7.0,
    );
    assert_eq!(world.get::<Hurtbox>(e).unwrap().card, expected);
}

/// A world of targets and shots, each shot's key, flight and kind, and the targets as M9 takes them.
type Range = (
    World,
    Vec<(Key, Projectile<Key>, u16)>,
    Vec<HurtTarget<'static, Key>>,
);

/// Shots fired at a row of targets, keyed out of row order.
fn range_world(seed: u64) -> Range {
    let mut world = world();
    let mut rng = Pcg32::new(seed, 5);
    let shape: &'static HurtShape = Box::leak(Box::new(shape()));
    let mut targets = Vec::new();
    for i in 0..12u32 {
        let at = Vec3::new(100.0 + 140.0 * i as f64, 600.0 + rng.below(300) as f64, 0.0);
        let card = HurtCard::facing(at, at, Vec2::new(0.0, 1.0), 4.0);
        let key = Key(100 + i);
        world.spawn((
            key,
            Hurtbox {
                card,
                shape: 0,
                layer: GAME,
                pose: None,
                half_depth: 4.0,
            },
        ));
        targets.push(HurtTarget {
            key,
            layer: GAME,
            card,
            shape,
            pose: None,
        });
    }
    let table = kinds();
    let mut shots = Vec::new();
    // Keys handed out backwards, so storage order is the reverse of key order.
    for i in (0..40u32).rev() {
        let kind = (i % 2) as u16;
        let origin = Vec3::new(rng.range_f64(0.0, 1_800.0), 0.0, rng.range_f64(20.0, 60.0));
        let velocity = Vec3::new(
            rng.range_f64(-300.0, 300.0),
            rng.range_f64(2_000.0, 6_000.0),
            rng.range_f64(0.0, 200.0),
        );
        let wind = world.resource::<WindNow>().unwrap().0.velocity;
        let flight = Projectile::launch(&table.0[kind as usize], origin, velocity, wind);
        let key = Key(i);
        world.spawn((
            key,
            Shot {
                kind,
                flight: flight.clone(),
                stopped_for: 0,
            },
        ));
        shots.push((key, flight, kind));
    }
    shots.sort_by_key(|s| s.0);
    (world, shots, targets)
}

#[test]
fn fly_shots_equals_projectile_step_against_every_target_with_hits_sorted_by_shot_key() {
    let mut total = 0;
    for seed in 0..6 {
        let (mut world, mut shots, targets) = range_world(seed);
        world.insert_resource(Got::default());
        let mut phases = Phases::new();
        phases.add(Phase::Physics, fly_shots);
        phases.add(Phase::Physics, collect.after("fly_shots"));
        phases.build(&mut world).expect("build");
        let table = kinds();
        let scenery = world.resource::<Scenery>().unwrap().0.clone();
        let wind = world.resource::<WindNow>().unwrap().0.velocity;
        for step in 0..40 {
            phases.run_step(&mut world);
            let mut expected = Vec::new();
            for (key, flight, kind) in &mut shots {
                let k = &table.0[*kind as usize];
                expected.extend(flight.step(*key, k, DT, wind, &scenery, targets.iter().copied()));
            }
            let got = std::mem::take(&mut world.resource_mut::<Got>().unwrap().0);
            assert_eq!(got, expected, "seed {seed}, step {step}");
            total += got.len();
            for (key, flight, _) in &shots {
                let e = world.resource::<Keys>().unwrap().entity(*key).unwrap();
                assert_eq!(&world.get::<Shot>(e).unwrap().flight, flight, "seed {seed}");
            }
        }
    }
    assert!(total > 20, "too few hits to tell: {total}");
}

#[test]
fn spent_shots_go_after_lingering_stopped_or_after_their_longest_flight() {
    let mut world = world();
    let table = kinds();
    let wind = Vec2::ZERO;
    let stopped = {
        let mut p = Projectile::launch(&table.0[0], Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), wind);
        p.stopped = true;
        p
    };
    let flying = Projectile::launch(&table.0[0], Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), wind);
    let a = world.spawn((
        Key(1),
        Shot {
            kind: 0,
            flight: stopped,
            stopped_for: 0,
        },
    ));
    let b = world.spawn((
        Key(2),
        Shot {
            kind: 0,
            flight: flying,
            stopped_for: 0,
        },
    ));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, fly_shots);
    phases.add(Phase::Physics, spent_shots.after("fly_shots"));
    phases.build(&mut world).expect("build");
    // Linger 2: the stopped shot stays two steps and goes on the third.
    for _ in 0..2 {
        phases.run_step(&mut world);
        assert!(world.contains(a));
    }
    phases.run_step(&mut world);
    assert!(!world.contains(a));
    // The flying one goes once it has flown past 0.51 seconds: on the 31st step.
    for _ in 3..30 {
        phases.run_step(&mut world);
        assert!(world.contains(b));
    }
    phases.run_step(&mut world);
    assert!(!world.contains(b));
    assert!(world.resource::<Keys>().unwrap().is_empty());
}

#[derive(Default)]
struct Launched(Vec<Key>);

fn fire(mut commands: Commands, mut keys: ResMut<Keys>, mut launched: ResMut<Launched>) {
    let table = kinds();
    for i in 0..3 {
        let key = launch(
            &mut commands,
            &mut keys,
            &table,
            1,
            Vec3::new(i as f64, 0.0, 10.0),
            Vec3::new(0.0, 100.0, 0.0),
            Vec2::new(5.0, 0.0),
        );
        launched.0.push(key);
    }
}

#[test]
fn launch_spawns_a_shot_with_a_new_key() {
    let mut world = world();
    world.spawn((Key(0),));
    world.insert_resource(Launched::default());
    let mut phases = Phases::new();
    phases.add(Phase::Physics, fire);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    let launched = world.resource::<Launched>().unwrap().0.clone();
    assert_eq!(launched, vec![Key(1), Key(2), Key(3)]);
    let table = kinds();
    for (i, key) in launched.iter().enumerate() {
        let e = world
            .resource::<Keys>()
            .unwrap()
            .entity(*key)
            .expect("filed");
        let shot = world.get::<Shot>(e).unwrap();
        assert_eq!(shot.kind, 1);
        assert_eq!(shot.stopped_for, 0);
        let expected = Projectile::launch(
            &table.0[1],
            Vec3::new(i as f64, 0.0, 10.0),
            Vec3::new(0.0, 100.0, 0.0),
            Vec2::new(5.0, 0.0),
        );
        assert_eq!(shot.flight, expected);
    }
}

#[test]
fn a_shot_hashes_its_kind_flight_and_stopped_steps() {
    let table = kinds();
    let flight = Projectile::<Key>::launch(
        &table.0[0],
        Vec3::ZERO,
        Vec3::new(1.0, 2.0, 3.0),
        Vec2::ZERO,
    );
    let shot = Shot {
        kind: 1,
        flight: flight.clone(),
        stopped_for: 4,
    };
    let mut hasher = engine_core::state_hash::StateHasher::new();
    use engine_core::state_hash::StateHash;
    1u16.hash_state(&mut hasher);
    flight.hash_state(&mut hasher);
    4u32.hash_state(&mut hasher);
    assert_eq!(state_hash(&shot), hasher.finish());
}
