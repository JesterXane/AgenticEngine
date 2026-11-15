//! Glue step 13: saves (`docs/design/g-ecs-glue.md`, section 8, "Saves through M14"; section 10,
//! tests 2, 8 and 9; `DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", Q4): the plain
//! wrappers are saved, those over private state are opaque on purpose, `register_saved` declares
//! them, and the slot helpers move `World::save()` bytes in and out of an M14 slot.

use std::collections::BTreeMap;

use engine_behavior::sense::{Alert, Stature};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Vehicle, Wander, WanderSettings,
};
use engine_core::aim_assist::{AssistClass, AssistState};
use engine_core::animation::ClipId;
use engine_core::first_person::EyePose;
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::lint::FindingKind;
use engine_ecs::query::{Query, QueryState};
use engine_ecs::reflect::Reflect;
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res};
use engine_ecs::world::World;
use engine_glue::{
    AimHeight, AimMark, AlertBefore, Assist, Aware, Body, Brain, Crowd, DiceSeed, Drive, Eye,
    EyeHeight, Facing, FixedDt, Group, Hurtbox, Key, Keys, Kind, Lifetime, Moved, STEP_NOW,
    Scenery, SenseKind, SenseKinds, Sensed, Shot, Showing, Steering, StepNow, Velocity, Viewer,
    WORLD_KEY, Wandering, crowd, flip, lifetimes, move_bodies, rebuild_keys, register_saved, show,
    steer, step_now, world_from_slot, world_to_slot,
};
use engine_physics::{
    Aabb, Actor, ActorGrid, HurtCard, Projectile, ProjectileKind, SolidBox, Solids, TileMap,
};
use engine_platform::storage::slots::{SaveInfo, Slot, SlotConfig, Slots, WEB_BUDGET};
use engine_testkit::clock::FakeWallClock;
use engine_testkit::storage::MemoryBackend;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;

fn actor() -> Actor {
    let mut actor = Actor::new(IVec2::new(-3, 7), IVec2::new(30, 20), 1 << 2, 1 << 0);
    actor.remainder = Vec2::new(0.25, 0.75);
    actor
}

fn shot() -> Shot {
    let kind = ProjectileKind {
        gravity: Vec3::new(0.0, 0.0, -981.0),
        drag: 0.4,
        half: 1.5,
        pierce: 2,
        solid_mask: 2,
        target_mask: 1,
    };
    let mut flight = Projectile::launch(
        &kind,
        Vec3::new(1.0, 2.0, 140.0),
        Vec3::new(10.0, 5000.0, 30.0),
        Vec2::new(3.0, -4.0),
    );
    flight.time = 0.25;
    flight.passed = vec![Key(3), Key(9)];
    Shot {
        kind: 2,
        flight,
        stopped_for: 1,
    }
}

fn hurtbox() -> Hurtbox {
    Hurtbox {
        card: HurtCard::facing(
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(0.5, 2.5, 0.0),
            Vec2::new(0.6, 0.8),
            6.0,
        ),
        shape: 1,
        layer: 4,
        pose: Some((ClipId(2), 3)),
        half_depth: 6.0,
    }
}

fn eye() -> EyePose {
    EyePose {
        yaw: 0.3,
        pitch: -0.1,
        ..EyePose::new(Vec3::new(4.0, 5.0, 160.0))
    }
}

fn assist() -> Assist {
    Assist(AssistState {
        target: Some(Key(7)),
        held: 12,
        last_class: AssistClass::Touch,
    })
}

fn sensed() -> Sensed {
    Sensed {
        stature: Stature {
            base: 0.0,
            height: 170.0,
        },
        scent: 2.0,
        movement: 0.5,
        posture: 1.0,
        visible: 0.75,
    }
}

fn round_trip<T: Reflect + PartialEq + std::fmt::Debug>(value: T) {
    let back = T::from_value(&value.to_value()).expect("reads back");
    assert_eq!(back, value);
}

#[test]
fn every_saved_wrapper_reads_back_from_its_value() {
    round_trip(Key(5));
    round_trip(Kind(2));
    round_trip(Group(9));
    round_trip(Lifetime(30));
    round_trip(Body(actor()));
    round_trip(Velocity(Vec2::new(-1.5, 2.0)));
    round_trip(Steering(Vehicle::new(Vec2::new(0.6, 0.8), 600.0, 60.0)));
    round_trip(Wandering(Wander {
        offset: Vec2::new(0.0, -1.0),
    }));
    round_trip(Eye(eye()));
    round_trip(EyeHeight(150.0));
    round_trip(Facing {
        heading: 1.25,
        views: 8,
        mirror: true,
    });
    round_trip(Viewer);
    round_trip(AimMark {
        radius: 0.7,
        priority: 1,
        point: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(0.5, 0.0, 0.0),
    });
    round_trip(AimHeight(1.05));
    round_trip(assist());
    round_trip(Assist::default());
    round_trip(shot());
    round_trip(hurtbox());
    round_trip(sensed());
}

fn spawn_everything(world: &mut World) {
    world.spawn((
        Key(0),
        Kind(1),
        Group(4),
        Body(actor()),
        Velocity(Vec2::new(1.0, 2.0)),
        Steering(Vehicle::new(Vec2::new(1.0, 0.0), 500.0, 80.0)),
        Wandering(Wander {
            offset: Vec2::new(0.6, 0.8),
        }),
        hurtbox(),
        Lifetime(40),
        // Opaque on purpose: left out of the save.
        Aware::default(),
        AlertBefore(Alert::Wary),
        Moved::default(),
    ));
    world.spawn((
        Key(u32::MAX),
        Eye(eye()),
        EyeHeight(160.0),
        Viewer,
        assist(),
        sensed(),
    ));
    let k = world.resource_mut::<Keys>().unwrap().next_key();
    world.spawn((k, shot()));
    world.spawn((
        Key(3),
        Facing {
            heading: 0.5,
            views: 8,
            mirror: false,
        },
        AimMark {
            radius: 0.7,
            priority: 0,
            point: Vec3::new(1.0, 2.0, 3.0),
            velocity: Vec3::ZERO,
        },
        AimHeight(1.0),
    ));
}

fn fresh() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    register_saved(&mut world);
    world
}

#[test]
fn a_world_with_every_saved_wrapper_saves_and_loads_equal_by_key() {
    let mut world = fresh();
    spawn_everything(&mut world);
    let values = world_to_slot(&world).expect("save");
    assert_eq!(values.keys().collect::<Vec<_>>(), vec![WORLD_KEY]);
    let loaded = world_from_slot(&values, fresh()).expect("load");
    let keys = loaded.resource::<Keys>().unwrap();
    assert_eq!(keys.len(), 4, "every key filed again");
    let e = |w: &World, k: u32| w.resource::<Keys>().unwrap().entity(Key(k)).unwrap();
    let (a, b) = (e(&world, 0), e(&loaded, 0));
    assert_eq!(loaded.get::<Kind>(b), world.get::<Kind>(a));
    assert_eq!(loaded.get::<Group>(b), world.get::<Group>(a));
    assert_eq!(loaded.get::<Body>(b), world.get::<Body>(a));
    assert_eq!(loaded.get::<Velocity>(b), world.get::<Velocity>(a));
    assert_eq!(loaded.get::<Steering>(b), world.get::<Steering>(a));
    assert_eq!(loaded.get::<Wandering>(b), world.get::<Wandering>(a));
    assert_eq!(loaded.get::<Hurtbox>(b), world.get::<Hurtbox>(a));
    assert_eq!(loaded.get::<Lifetime>(b), world.get::<Lifetime>(a));
    assert_eq!(loaded.get::<Aware>(b), None, "opaque, so not saved");
    assert_eq!(loaded.get::<AlertBefore>(b), None);
    assert_eq!(loaded.get::<Moved>(b), None);
    let (a, b) = (e(&world, u32::MAX), e(&loaded, u32::MAX));
    assert_eq!(loaded.get::<Eye>(b), world.get::<Eye>(a));
    assert_eq!(loaded.get::<EyeHeight>(b), world.get::<EyeHeight>(a));
    assert!(loaded.get::<Viewer>(b).is_some());
    assert_eq!(loaded.get::<Assist>(b), world.get::<Assist>(a));
    assert_eq!(loaded.get::<Sensed>(b), world.get::<Sensed>(a));
    let (a, b) = (e(&world, 3), e(&loaded, 3));
    assert_eq!(loaded.get::<Facing>(b), world.get::<Facing>(a));
    assert_eq!(loaded.get::<AimMark>(b), world.get::<AimMark>(a));
    assert_eq!(loaded.get::<AimHeight>(b), world.get::<AimHeight>(a));
    // The counter skipped the explicit 0, so the shot has 1.
    let shot_key = Key(1);
    let (a, b) = (e(&world, shot_key.0), e(&loaded, shot_key.0));
    assert_eq!(loaded.get::<Shot>(b), world.get::<Shot>(a));
}

#[test]
fn the_reflection_lint_finds_nothing_unmarked() {
    let mut world = fresh();
    spawn_everything(&mut world);
    world.spawn((
        Brain(
            engine_behavior::Tree::<u8, u8, u8>::build(engine_behavior::action(1))
                .unwrap()
                .brain(),
        ),
        Drive::default(),
    ));
    let lint = world.reflection_lint();
    let unmarked: Vec<&str> = lint
        .findings
        .iter()
        .filter(|f| f.kind == FindingKind::OpaqueComponent)
        .map(|f| f.name.as_str())
        .collect();
    assert!(
        unmarked.is_empty(),
        "opaque and not marked so: {unmarked:?}"
    );
    for name in ["Aware", "AlertBefore", "Moved", "Brain", "Drive"] {
        assert!(
            lint.opaque_on_purpose.iter().any(|n| n == name),
            "{name} should be opaque on purpose: {:?}",
            lint.opaque_on_purpose
        );
    }
}

#[test]
fn a_world_with_nothing_registered_is_refused_by_world_from_slot() {
    let mut world = fresh();
    spawn_everything(&mut world);
    let values = world_to_slot(&world).unwrap();
    let mut bare = World::new();
    bare.insert_resource(Keys::default());
    assert!(world_from_slot(&values, bare).is_err());
    assert!(
        world_from_slot(&BTreeMap::new(), fresh()).is_err(),
        "no world in the slot"
    );
}

// The flock that saves and carries on.

fn table() -> SenseKinds {
    let kind = SenseKind {
        sight: engine_behavior::sense::SightSettings { zones: Vec::new() },
        rays: engine_behavior::sense::SightRays::new(0),
        scent: engine_behavior::sense::ScentSettings {
            still_radius: 0.0,
            carry: 0.0,
            narrow_half_angle: 0.5,
            narrow_speed: 1.0,
            rate: 0.0,
        },
        hearing: engine_behavior::sense::HearingSettings {
            threshold: 1.0,
            gain: 0.0,
            max_noises: 0,
        },
        awareness: engine_behavior::sense::AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: 0.0,
            decay: 0.1,
            hold_steps: 0,
            memory_slots: 1,
            forget_steps: 1,
        },
        alarm: engine_behavior::sense::AlarmSettings {
            call_loudness: 0.0,
            contagion: 0.0,
            spread_steps: 0,
            call_gap_steps: 0,
        },
        flock: FlockSettings {
            radius: 300.0,
            neighbors: STARLING_NEIGHBORS,
            personal_space: 40.0,
            separation: 1000.0,
            alignment: 0.5,
            cohesion: 0.1,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 80.0,
            slowing_distance: 150.0,
            clear_ahead: 200.0,
            clear_half_width: 50.0,
            gain: 1.0,
            swerve: engine_behavior::steer::Swerve::Full,
        },
        wander: WanderSettings {
            distance: 30.0,
            radius: 24.0,
            jitter: 0.3,
        },
        eye_height: 50.0,
        stature: Stature {
            base: 0.0,
            height: 60.0,
        },
        avoid_seconds: 1.0,
        contain: None,
        swerve: engine_behavior::steer::Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    };
    SenseKinds(vec![kind])
}

fn solids() -> Solids {
    let mut edge = TileMap::new(IVec2::ZERO, IVec2::new(100, 100), 10, 8, 1);
    edge.outside_solid = true;
    let post = SolidBox {
        aabb: Aabb::new(IVec2::new(480, 380), IVec2::new(40, 40)),
        layer: 1,
        height: None,
    };
    Solids::new(vec![post], Some(edge), 200)
}

/// The game's own `think`, from nothing but the saved state, the step and the key.
fn think(now: Res<StepNow>, mut q: Query<(&Key, &mut Drive)>) {
    q.for_each(|(&key, drive)| {
        let resting = (key.0 + now.0 / 120).is_multiple_of(3);
        *drive = Drive {
            top_speed: 60.0,
            wander: !resting,
            hold_still: resting,
            stand: false,
            ..Drive::default()
        };
    });
}

/// What isn't saved, made again: settings, the grid, the step's resources, and the per-step
/// components of each animal, as a game re-spawns what is live (Q4).
fn ready(world: &mut World) -> Phases {
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(SEED));
    world.insert_resource(Scenery(solids()));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(1000, 800)),
        100,
    )));
    world.insert_resource(table());
    world.insert_resource(engine_glue::Heard::default());
    let mut animals = Vec::new();
    QueryState::<(engine_ecs::entity::Entity, &Steering)>::new(world)
        .for_each(world, |(e, _)| animals.push(e));
    for e in animals {
        world.insert(e, Moved::default());
        world.insert(e, Drive::default());
        world.insert(e, Aware::default());
    }
    // What each showed at the end of the last step, from its saved place and vehicle (as `show`
    // records it: nobody here is ever alarmed).
    let mut shown = Vec::new();
    QueryState::<(&Key, &Body, &Steering)>::new(world).for_each(world, |(&k, b, s)| {
        shown.push((k, Boid::of(b.middle(), &s.0)))
    });
    let mut showing = Showing::default();
    for (k, boid) in shown {
        showing.0.record(
            k,
            engine_glue::Shown {
                boid,
                alarmed: false,
            },
        );
    }
    showing.0.flip();
    world.insert_resource(showing);

    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, think.after("crowd"));
    phases.add(Phase::PrePhysics, steer.after("think"));
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::PostPhysics, show);
    phases.add(Phase::PostPhysics, flip.after("show"));
    phases.add(Phase::PostPhysics, lifetimes.after("flip"));
    phases.build(world).expect("build");
    phases
}

fn flock() -> (World, Phases) {
    let mut world = fresh();
    let mut rng = Pcg32::new(SEED, 2);
    for i in 0..30u32 {
        let pos = IVec2::new(150 + rng.below(700) as i32, 150 + rng.below(500) as i32);
        let angle = rng.range_f64(0.0, core::f64::consts::TAU);
        let car = Vehicle::new(Vec2::new(cos(angle), sin(angle)), 600.0, 60.0);
        let e = world.spawn((
            Key(i),
            Kind(0),
            Body(Actor::new(pos, IVec2::new(20, 20), 1 << 3, 1)),
            Velocity(Vec2::ZERO),
            Steering(car),
            Wandering(Wander::new()),
        ));
        if i % 7 == 0 {
            world.insert(e, Lifetime(200 + 50 * i));
        }
    }
    let phases = ready(&mut world);
    (world, phases)
}

/// The game's hash, by key: what is saved.
fn hash(world: &mut World) -> u64 {
    let mut rows: Vec<(Key, Actor, Vehicle, Wander, Option<u32>)> = Vec::new();
    QueryState::<(&Key, &Body, &Steering, &Wandering, Option<&Lifetime>)>::new(world)
        .for_each(world, |(&k, b, s, w, l)| {
            rows.push((k, b.0, s.0, w.0, l.map(|l| l.0)))
        });
    rows.sort_by_key(|r| r.0);
    let mut h = StateHasher::new();
    (rows.len() as u64).hash_state(&mut h);
    for (k, actor, car, wander, life) in &rows {
        k.hash_state(&mut h);
        actor.hash_state(&mut h);
        car.hash_state(&mut h);
        wander.hash_state(&mut h);
        life.unwrap_or(u32::MAX).hash_state(&mut h);
    }
    world.step().hash_state(&mut h);
    h.finish()
}

fn slots() -> Slots<MemoryBackend> {
    let config = SlotConfig {
        game: "harvest".into(),
        manual: 3,
        auto: 3,
        version: 1,
        migrations: Vec::new(),
        build: "test".into(),
    };
    Slots::new(
        MemoryBackend::new(),
        config,
        Box::new(FakeWallClock::new(1_795_694_400_000)),
    )
}

#[test]
fn a_flock_saved_through_a_slot_carries_on_as_if_never_saved() {
    let (mut world, mut phases) = flock();
    let mut unsaved = Vec::new();
    for n in 1..=600u32 {
        phases.run_step(&mut world);
        if n.is_multiple_of(60) {
            unsaved.push(hash(&mut world));
        }
    }
    // Some lifetimes ran out on the way, so keys went and rows moved.
    assert!(world.resource::<Keys>().unwrap().len() < 30);

    let (mut world, mut phases) = flock();
    let mut saved = Vec::new();
    for n in 1..=300u32 {
        phases.run_step(&mut world);
        if n.is_multiple_of(60) {
            saved.push(hash(&mut world));
        }
    }
    let mut values = world_to_slot(&world).unwrap();
    values.insert("game.day".into(), b"3".to_vec());
    let mut store = slots();
    store
        .save(Slot::Manual(1), &values, SaveInfo::default())
        .expect("save");
    let loaded = store.load(Slot::Manual(1));
    assert_eq!(loaded.values, values);
    drop(world);
    let mut world = world_from_slot(&loaded.values, fresh()).expect("load");
    assert_eq!(world.step(), 300);
    let mut phases = ready(&mut world);
    for n in 301..=600u32 {
        phases.run_step(&mut world);
        if n.is_multiple_of(60) {
            saved.push(hash(&mut world));
        }
    }
    assert_eq!(saved, unsaved);
}

#[test]
fn a_hunt_sized_world_fits_a_slot_within_the_web_budget() {
    // 48 animals with every component the hunt gives them, a viewer, and 14 shots in flight.
    let mut world = fresh();
    for i in 0..48u32 {
        world.spawn((
            Key(i),
            Kind((i % 3) as u16),
            Body(actor()),
            Velocity(Vec2::new(1.0, 2.0)),
            Moved::default(),
            Steering(Vehicle::new(Vec2::new(1.0, 0.0), 500.0, 80.0)),
            Wandering(Wander::new()),
            Aware::default(),
            AlertBefore::default(),
            Drive::default(),
            hurtbox(),
        ));
    }
    world.spawn((Key(u32::MAX), Eye(eye()), Viewer, assist(), sensed()));
    for _ in 0..14 {
        let k = world.resource_mut::<Keys>().unwrap().next_key();
        world.spawn((k, shot()));
    }
    let values = world_to_slot(&world).unwrap();
    let bytes = values[WORLD_KEY].len();
    let mut store = slots();
    store
        .save(Slot::Manual(1), &values, SaveInfo::default())
        .expect("save");
    let used = store.bytes();
    // Reported for the design's estimate (section 8: about 65 KB of world bytes a slot).
    println!("a hunt-sized world: {bytes} bytes of world, {used} bytes of save text in one slot");
    assert!(
        used * 12 < WEB_BUDGET,
        "six slots and their last good copies would pass the web budget: {used} bytes a copy"
    );
    let back = world_from_slot(&store.load(Slot::Manual(1)).values, fresh()).expect("load");
    assert_eq!(back.len(), world.len());
    let _ = rebuild_keys;
}
