//! Glue step 9: M10's aim-assist replay run through the glue (`docs/design/g-ecs-glue.md`,
//! section 8, "New replays through the glue"). The scenario of
//! `engine/physics/tests/aim_assist_replay.rs`: three deer cross a field among trees in a
//! shifting wind; the player sweeps the pad's stick after them and looses an arrow every 75
//! steps; 600 steps, the eye, the assist state and every arrow hashed every 60.
//!
//! The viewer is an `Eye` with `Assist`; each deer is an `AimMark` and a `Hurtbox` whose point,
//! velocity and card the game writes each step (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue
//! step 9: where aim candidates come from"), from its scripted path, at the step's end. `aim`
//! and `look` are the glue's, as are `launch`, `fly_shots` and the bend helper. The cards face
//! the eye's forward before the look turns it, so the game sets `CardForward` in Input.

use std::collections::BTreeMap;

use engine_core::aim_assist::{
    AimWindow, AssistClass, AssistSettings, AssistStrength, ClassTuning, LookSource,
};
use engine_core::first_person::{EyePose, Look};
use engine_core::math::{cos, sin};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::commands::Commands;
use engine_ecs::message::MessageReader;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    AimMark, AimNow, AimSettings, Assist, CardForward, CardGrid, Eye, FixedDt, HurtShapes, Hurtbox,
    Key, Keys, LookInput, ProjectileKinds, STEP_NOW, Scenery, Shot, StepNow, Viewer, WindNow,
    WindPlace, aim, bend_at_fire, fly_shots, launch, look, step_now, wind,
};
use engine_physics::{
    Aabb, ActorGrid, HurtCard, HurtShape, ProjectileHit, ProjectileKind, SolidBox, Solids,
    WindSettings, Zone,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GAME: u32 = 1 << 0;
const SHOTS: u32 = 1 << 1;
const DT: f64 = 1.0 / 60.0;
const STEPS: u32 = 600;
const SEED: u64 = 1621;
const ARROW_SPEED: f64 = 55.0;
const BEND_CONE: f64 = 0.08;
const EYE: Key = Key(100);

fn arrow() -> ProjectileKind {
    ProjectileKind {
        gravity: Vec3::new(0.0, 0.0, -9.8),
        drag: 0.25,
        half: 0.05,
        pierce: 0,
        solid_mask: SHOTS,
        target_mask: GAME,
    }
}

fn weather() -> WindSettings {
    WindSettings {
        prevailing: 0.3,
        spread: 0.6,
        min_speed: 1.0,
        max_speed: 5.0,
        min_hold: 90,
        max_hold: 200,
        swing: 60,
        drift: 0.05,
        drift_period: 45,
    }
}

fn trees() -> Solids {
    let trunk = |x: i32, y: i32| SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(1, 1)),
        layer: SHOTS,
        height: None,
    };
    Solids::new(
        vec![trunk(-6, 22), trunk(4, 30), trunk(-1, 38), trunk(9, 45)],
        None,
        8,
    )
}

fn deer_shape() -> HurtShape {
    HurtShape::new(vec![
        Zone {
            name: "body",
            min: Vec2::new(-0.7, 0.6),
            max: Vec2::new(0.7, 1.5),
            multiplier: 1.0,
            priority: 0,
        },
        Zone {
            name: "head",
            min: Vec2::new(0.5, 1.3),
            max: Vec2::new(0.9, 1.8),
            multiplier: 1.0,
            priority: 1,
        },
    ])
}

fn deer_at(k: u32, t: f64) -> Vec3 {
    let k = f64::from(k);
    let depth = 26.0 + 9.0 * k;
    let pace = 0.35 + 0.15 * k;
    let across = 14.0 * sin(pace * t + 1.7 * k);
    Vec3::new(across, depth + 2.0 * cos(0.4 * t + k), 0.0)
}

fn gentle() -> AssistSettings {
    let pad = ClassTuning {
        slowdown: 0.35,
        away: 0.3,
        magnetism: 0.4,
        pull: 1.5,
        bending: 1.0,
    };
    AssistSettings {
        pad,
        touch: ClassTuning {
            slowdown: 0.0,
            magnetism: 0.5,
            pull: 2.0,
            ..pad
        },
        mouse: pad,
        strength: AssistStrength::new(0.6, 0.8),
        ramp_in: 12,
        lock_rate: 0.0,
    }
}

/// A deer, by its index on the path.
#[derive(engine_ecs::Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Deer(u32);

/// The running hash and the shots' launch steps.
struct Log {
    hasher: StateHasher,
    ids: BTreeMap<Key, u32>,
}

/// Input: the deer's marks and cards at the step's end, the cards facing the eye's forward
/// before the look turns it; the pad's stick.
fn script(
    now: Res<StepNow>,
    (mut forward, mut input): (ResMut<CardForward>, ResMut<LookInput>),
    mut eyes: Query<&Eye, With<Viewer>>,
    mut deer: Query<(&Deer, &mut AimMark, &mut Hurtbox)>,
) {
    let step = now.0;
    let t = f64::from(step) * DT;
    eyes.for_each(|eye| forward.0 = eye.0.forward());
    let facing = forward.0;
    deer.for_each(|(d, mark, hurtbox)| {
        let before = deer_at(d.0, t);
        let at = deer_at(d.0, t + DT);
        hurtbox.card = HurtCard::facing(at, before, facing, 0.4);
        mark.point = at + Vec3::new(0.0, 0.0, 1.05);
        mark.velocity = (at - before) / DT;
    });
    let stick = if step % 150 < 20 {
        (0.0, 0.0)
    } else {
        (0.45 * sin(0.9 * t), 0.1 * cos(1.3 * t))
    };
    input.0 = vec![LookSource {
        moving: step % 200 >= 100,
        ..LookSource::stick(AssistClass::Pad, stick)
    }];
}

/// Physics, after the look: an arrow every 75 steps along the aim, bent toward the target.
fn loose(
    mut commands: Commands,
    (now, wind, target, settings): (Res<StepNow>, Res<WindNow>, Res<AimNow>, Res<AimSettings>),
    (mut keys, mut log, kinds): (ResMut<Keys>, ResMut<Log>, Res<ProjectileKinds>),
    mut eyes: Query<(&Eye, &Assist), With<Viewer>>,
) {
    let step = now.0;
    if step % 75 != 74 {
        return;
    }
    let mut eye = None;
    eyes.for_each(|(e, assist)| eye = Some((e.0, assist.0)));
    let (pose, state) = eye.expect("the viewer");
    let aimed = pose.aim().normalized_or_zero() * ARROW_SPEED;
    let air = wind.0.velocity;
    let velocity = bend_at_fire(
        &settings,
        &state,
        target.0.as_ref(),
        &kinds.0[0],
        pose.position,
        aimed,
        air,
        BEND_CONE,
    );
    let key = launch(
        &mut commands,
        &mut keys,
        &kinds,
        0,
        pose.position,
        velocity,
        air,
    );
    log.ids.insert(key, step);
}

/// Physics, after `fly_shots`: each hit's time and place go into the running hash.
fn hits(mut hits: MessageReader<ProjectileHit<Key>>, mut log: ResMut<Log>) {
    for hit in hits.read() {
        hit.time.hash_state(&mut log.hasher);
        hit.point.hash_state(&mut log.hasher);
    }
}

fn hunt() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    let place = WindPlace {
        settings: weather(),
        seed: SEED,
    };
    world.insert_resource(place.now(0));
    world.insert_resource(place);
    world.insert_resource(Scenery(trees()));
    world.insert_resource(ProjectileKinds(vec![arrow()]));
    world.insert_resource(HurtShapes(vec![deer_shape()]));
    world.insert_resource(CardForward(Vec2::new(0.0, 1.0)));
    world.insert_resource(CardGrid(ActorGrid::new(
        Aabb::new(IVec2::new(-64, -16), IVec2::new(128, 128)),
        8,
    )));
    world.insert_resource(AimSettings {
        window: AimWindow {
            margin: 1.0,
            min_angle: 0.03,
            range: 50.0,
            fade: 15.0,
            sticky: 0.01,
            tie: 0.0,
        },
        tuning: gentle(),
        look: Look {
            yaw_limits: Some((-1.2, 1.2)),
            ..Look::new(0.003, 1.8)
        },
        cover_mask: SHOTS,
    });
    world.insert_resource(LookInput::default());
    world.insert_resource(AimNow::default());
    world.insert_resource(Log {
        hasher: StateHasher::new(),
        ids: BTreeMap::new(),
    });
    world.spawn((
        EYE,
        Eye(EyePose::new(Vec3::new(0.0, 0.0, 1.6))),
        Viewer,
        Assist::default(),
    ));
    for k in 0..3u32 {
        let at = deer_at(k, 0.0);
        world.spawn((
            Key(k),
            Deer(k),
            AimMark {
                radius: 0.7,
                priority: 0,
                point: at,
                velocity: Vec3::ZERO,
            },
            Hurtbox {
                card: HurtCard::facing(at, at, Vec2::new(0.0, 1.0), 0.4),
                shape: 0,
                layer: GAME,
                pose: None,
                half_depth: 0.4,
            },
        ));
    }
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, wind.after(STEP_NOW));
    phases.add(Phase::Input, script.after(STEP_NOW));
    phases.add(Phase::PrePhysics, aim);
    phases.add(Phase::PrePhysics, look.after("aim"));
    phases.add(Phase::Physics, loose);
    phases.add(Phase::Physics, fly_shots.after("loose"));
    phases.add(Phase::Physics, hits.after("fly_shots"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

fn run() -> u64 {
    let (mut world, mut phases) = hunt();
    for step in 0..STEPS {
        phases.run_step(&mut world);
        if step % 60 == 59 {
            let mut eye = None;
            QueryState::<(&Eye, &Assist), With<Viewer>>::new(&mut world)
                .for_each(&mut world, |(e, a)| eye = Some((e.0, a.0)));
            let (pose, state) = eye.unwrap();
            let mut shots: Vec<(Key, Shot)> = Vec::new();
            QueryState::<(&Key, &Shot)>::new(&mut world)
                .for_each(&mut world, |(&k, s)| shots.push((k, s.clone())));
            shots.sort_by_key(|s| s.0);
            let log = world.resource_mut::<Log>().unwrap();
            let Log { hasher, ids } = &mut *log;
            pose.hash_state(hasher);
            state.hash_state(hasher);
            for (key, shot) in &shots {
                ids[key].hash_state(hasher);
                shot.flight.hash_state(hasher);
            }
        }
    }
    world.resource::<Log>().unwrap().hasher.finish()
}

/// The plain replay's golden, copied from `engine/physics/tests/aim_assist_replay.rs`
/// (`HUNT_GOLDEN`).
const HUNT_GOLDEN: u64 = 0x5a2881ac1af594ee;

#[test]
fn the_aim_assist_hunt_through_the_glue_matches_the_plain_replays_golden() {
    let hash = run();
    assert_eq!(hash, HUNT_GOLDEN, "got {hash:#018x}");
}
