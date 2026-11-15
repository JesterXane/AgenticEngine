//! Glue step 4, M13 part 2: `Sensed` and `sense`, `Steering`, `Wandering`, `Drive` and `steer`,
//! and `show` (`docs/design/g-ecs-glue.md`, section 5, "M13 perception, flocking, wind and
//! scent"; section 10, tests 1, 4 and 5).
//!
//! The main check is a small hunt: a flock that calls and a silent herd behind a lead animal,
//! graze a walled field with a hedge and trees under a swinging wind, while a hunter walks a loop.
//! It runs twice: once as the hunt replay's `animal_step` runs it, one animal at a time through
//! the module calls, and once through the glue's systems in `Phases`, with the test's own
//! `think` between `send_calls` and `steer` as a game's would be. Every animal's state and every
//! buffer must agree after every step, and again when rows have been reordered by despawns.

use core::f64::consts::PI;

use engine_behavior::Dice;
use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, Eye, GroupCalls, HearingSettings, Noise,
    NoiseQueue, ScentSettings, SightRays, SightSettings, SightZone, Snapshot, Stagger, Stature,
    Target, visible_fraction,
};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Swerve, Vehicle, Wander,
    WanderSettings, avoid_collisions, flee, flock, follow_leader, match_velocity, wander,
};
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, With};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    AlertBefore, Aware, Body, Calls, Crowd, DiceSeed, Drive, FixedDt, Heard, Key, Keys, Kind,
    Moved, STEP_NOW, Scenery, SenseKind, SenseKinds, Sensed, Showing, Shown, Staggers, Steering,
    StepNow, Velocity, Wandering, WindPlace, crowd, dice, flip, move_bodies, send_calls, sense,
    settle, show, steer, step_now, wind,
};
use engine_physics::{Aabb, Actor, ActorGrid, HeightSpan, SolidBox, Solids, TileMap, WindSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;
const WIDTH: i32 = 1000;
const HEIGHT: i32 = 800;
const WALK: u32 = 1 << 0;
const SIGHT: u32 = 1 << 2;
const HUNTER: u32 = u32::MAX;
const FOOTSTEP: f64 = 9.0e4;
const LOOK: Stagger = Stagger {
    every: 4,
    seed: SEED,
};
const SNIFF: Stagger = Stagger {
    every: 6,
    seed: SEED + 1,
};
const WEATHER: WindSettings = WindSettings {
    prevailing: 0.6,
    spread: 0.4,
    min_speed: 60.0,
    max_speed: 150.0,
    min_hold: 200,
    max_hold: 500,
    swing: 90,
    drift: 0.05,
    drift_period: 240,
};

/// Walk and run speeds, and the box, per kind: the game's, not the table's.
const WALKS: [f64; 2] = [60.0, 80.0];
const RUNS: [f64; 2] = [300.0, 500.0];
const BODIES: [i32; 2] = [30, 50];
const LAYERS: [u32; 2] = [1 << 3, 1 << 4];
const HERD: [bool; 2] = [false, true];

fn kind(scale: f64, call_loudness: f64, separation: f64, cohesion: f64, walk: f64) -> SenseKind {
    SenseKind {
        sight: SightSettings {
            zones: vec![
                SightZone {
                    range: 120.0 * scale,
                    half_angle: PI,
                    rate: 2.0,
                },
                SightZone {
                    range: 600.0 * scale,
                    half_angle: PI / 3.0,
                    rate: 0.6,
                },
            ],
        },
        rays: SightRays::new(SIGHT),
        scent: ScentSettings {
            still_radius: 150.0,
            carry: 6.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 100.0,
            rate: 0.5,
        },
        hearing: HearingSettings {
            threshold: 1.0,
            gain: 0.2,
            max_noises: 4,
        },
        awareness: AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
            decay: 0.15,
            hold_steps: 30,
            memory_slots: 3,
            forget_steps: 600,
        },
        alarm: AlarmSettings {
            call_loudness,
            contagion: 1.5,
            spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
        flock: FlockSettings {
            radius: 300.0,
            neighbors: STARLING_NEIGHBORS,
            personal_space: 45.0,
            separation,
            alignment: 0.5 * cohesion * 10.0,
            cohesion,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 80.0,
            slowing_distance: 150.0,
            clear_ahead: 200.0,
            clear_half_width: 50.0,
            gain: 1.0,
            swerve: Swerve::Full,
        },
        wander: WanderSettings {
            distance: walk * 0.5,
            radius: walk * 0.4,
            jitter: 0.3,
        },
        eye_height: 50.0 * scale,
        stature: Stature {
            base: 0.0,
            height: 60.0 * scale,
        },
        avoid_seconds: 1.0,
        contain: None,
        swerve: Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    }
}

fn kinds() -> SenseKinds {
    SenseKinds(vec![
        kind(1.0, 2.5e5, 1000.0, 0.1, WALKS[0]),
        kind(1.4, 0.0, 2000.0, 0.0, WALKS[1]),
    ])
}

fn scenery(rng: &mut Pcg32) -> Solids {
    let mut boxes = vec![SolidBox {
        // A hedge: it hides, and stops no feet.
        aabb: Aabb::new(IVec2::new(480, 100), IVec2::new(20, 500)),
        layer: SIGHT,
        height: Some(HeightSpan::new(0, 200)),
    }];
    for _ in 0..6 {
        let pos = IVec2::new(50 + rng.below(900) as i32, 50 + rng.below(700) as i32);
        boxes.push(SolidBox {
            aabb: Aabb::new(pos, IVec2::new(30, 30)),
            layer: WALK | SIGHT,
            height: None,
        });
    }
    let mut edge = TileMap::new(IVec2::ZERO, IVec2::new(100, 100), 10, 8, WALK);
    edge.outside_solid = true;
    Solids::new(boxes, Some(edge), 200)
}

fn hunter_at(step: u32) -> Vec2 {
    let t = step as f64;
    Vec2::new(
        500.0 + 380.0 * cos(t * 0.006),
        400.0 + 300.0 * sin(t * 0.0071),
    )
}

fn crouched(step: u32) -> bool {
    (200..450).contains(&step)
}

fn hunter_stature(step: u32) -> Stature {
    Stature {
        base: 0.0,
        height: if crouched(step) { 90.0 } else { 170.0 },
    }
}

fn hunter_scent(step: u32) -> f64 {
    if (300..400).contains(&step) { 2.0 } else { 1.0 }
}

/// A zero-size actor whose middle is exactly `at`: its whole units, and the rest as remainder.
fn standing_at(at: Vec2) -> Actor {
    let pos = IVec2::new(at.x.floor() as i32, at.y.floor() as i32);
    let mut actor = Actor::new(pos, IVec2::ZERO, 0, 0);
    actor.remainder = Vec2::new(at.x - at.x.floor(), at.y - at.y.floor());
    actor
}

fn place(actor: &Actor) -> Vec2 {
    actor.pos.as_vec2() + actor.remainder + actor.size.as_vec2() * 0.5
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Watch,
    Graze,
}

/// The test's own brain, the same on both sides: flee when alarmed, watch when wary, else graze.
fn decide(alert: Alert) -> Act {
    match alert {
        Alert::Alarmed => Act::Flee,
        Alert::Wary => Act::Watch,
        Alert::Calm => Act::Graze,
    }
}

/// What steering to give, as the hunt replay's `animal_step` decides it from its intent.
fn drive_for(act: Act, kind: usize, me: u32, lead: u32, meter: &Awareness<Key>) -> Drive {
    Drive {
        top_speed: if act == Act::Flee {
            RUNS[kind]
        } else {
            WALKS[kind]
        },
        flee_from: if act == Act::Flee {
            meter
                .memory(Key(HUNTER))
                .or(meter.latest())
                .map(|threat| threat.pos)
        } else {
            None
        },
        follow: (HERD[kind] && me != lead).then_some(Key(lead)),
        wander: act == Act::Graze,
        hold_still: act == Act::Watch,
        stand: false,
    }
}

#[derive(Clone, Debug)]
struct Animal {
    kind: usize,
    actor: Actor,
    car: Vehicle,
    wander: Wander,
    meter: Awareness<u32>,
}

/// The plain side: the hunt replay's loop, one animal at a time.
struct Plain {
    kinds: SenseKinds,
    solids: Solids,
    animals: Vec<Animal>,
    lead: u32,
    noises: NoiseQueue<u32>,
    calls: GroupCalls<u16, u32>,
    shown: Snapshot<u32, Shown>,
    step: u32,
}

fn spawn_plan(rng: &mut Pcg32, solids: &Solids) -> Vec<Animal> {
    let homes = [IVec2::new(250, 300), IVec2::new(720, 450)];
    let counts = [20, 10];
    let mut animals = Vec::new();
    for kind in 0..2 {
        let mut placed = 0;
        while placed < counts[kind] {
            let pos =
                homes[kind] + IVec2::new(rng.below(240) as i32 - 120, rng.below(240) as i32 - 120);
            let size = IVec2::new(BODIES[kind], BODIES[kind]);
            let actor = Actor::new(pos, size, LAYERS[kind], WALK);
            if solids.collides(&actor.aabb(), WALK) {
                continue;
            }
            let angle = rng.range_f64(0.0, 2.0 * PI);
            let car = Vehicle::new(Vec2::new(cos(angle), sin(angle)), 600.0, WALKS[kind]);
            animals.push(Animal {
                kind,
                actor,
                car,
                wander: Wander::new(),
                meter: Awareness::new(),
            });
            placed += 1;
        }
    }
    animals
}

fn plain() -> Plain {
    let mut rng = Pcg32::new(SEED, 4);
    let solids = scenery(&mut rng);
    let animals = spawn_plan(&mut rng, &solids);
    let lead = animals.iter().position(|a| a.kind == 1).unwrap() as u32;
    let mut shown = Snapshot::new();
    for (i, a) in animals.iter().enumerate() {
        shown.record(
            i as u32,
            Shown {
                boid: Boid::of(place(&a.actor), &a.car),
                alarmed: false,
            },
        );
    }
    shown.flip();
    Plain {
        kinds: kinds(),
        solids,
        animals,
        lead,
        noises: NoiseQueue::new(),
        calls: GroupCalls::new(),
        shown,
        step: 0,
    }
}

fn plain_step(p: &mut Plain) {
    let step = p.step;
    let wind = WEATHER.vector(step, SEED);
    let target = Target {
        pos: hunter_at(step),
        movement: 1.0,
        posture: if crouched(step) { 0.5 } else { 1.0 },
        visible: 1.0,
    };
    let mut grid = ActorGrid::new(Aabb::new(IVec2::ZERO, IVec2::new(WIDTH, HEIGHT)), 100);
    for (i, a) in p.animals.iter().enumerate() {
        grid.insert(i as u32, a.actor.aabb(), a.actor.layer);
    }
    let Plain {
        kinds,
        solids,
        animals,
        lead,
        noises,
        calls,
        shown,
        ..
    } = p;
    let mut next = Vec::new();
    for (i, a) in animals.iter_mut().enumerate() {
        let me = i as u32;
        let kind = &kinds.0[a.kind];
        let aw = &kind.awareness;
        let pos = place(&a.actor);
        let before = a.meter.alert(aw);
        let eye = Eye {
            pos,
            facing: a.car.heading,
        };
        let eye_point = Vec3::from_plane(pos, kind.eye_height);
        if LOOK.due(me, step)
            && let Some(seen) = kind.sight.see_among(
                &eye,
                kind.eye_height,
                &target,
                &hunter_stature(step),
                solids,
                &kind.rays,
            )
        {
            a.meter
                .see(HUNTER, target.pos, &seen, LOOK.elapsed(DT), step, aw);
        }
        if SNIFF.due(me, step)
            && let Some(smell) = kind.scent.smell(pos, target.pos, hunter_scent(step), wind)
        {
            a.meter.smell(HUNTER, &smell, SNIFF.elapsed(DT), step, aw);
        }
        for heard in kind.hearing.hear(pos, Some(me), noises.iter()) {
            a.meter.hear(&heard, step, aw);
        }
        let near = kind.flock.nearest(&grid, a.actor.layer, me, pos, |key| {
            shown.get(key).map(|s| s.boid)
        });
        for n in &near {
            if shown.get(n.key).is_some_and(|s| s.alarmed) {
                let visible =
                    visible_fraction(solids, &kind.rays, eye_point, n.boid.pos, &kind.stature);
                let rate = kind.alarm.catch(
                    &kind.sight,
                    &eye,
                    n.boid.pos,
                    a.actor.size.x as f64,
                    visible,
                );
                a.meter.sense(rate * DT, step);
            }
        }
        a.meter.settle(DT, step, aw);
        let after = a.meter.alert(aw);
        if let Some(call) = kind.alarm.call(before, after, pos, me) {
            calls.offer(a.kind as u16, call, step, &kind.alarm);
        }
        // The brain, and what it asks of the steering.
        let act = decide(after);
        let keyed = keyed_meter(&a.meter);
        let drive = drive_for(act, a.kind, me, *lead, &keyed);
        a.car.max_speed = drive.top_speed;
        let flocking = flock(pos, &a.car, &near, &kind.flock);
        let mut budget = a.car.budget(DT);
        budget.add(avoid_collisions(
            pos,
            &a.car,
            &near,
            a.actor.size.x as f64,
            kind.avoid_seconds,
            Swerve::Full,
        ));
        budget.add(flocking.separation);
        if let Some(threat) = drive.flee_from {
            budget.add(flee(pos, &a.car, threat));
        }
        match drive.follow.and_then(|k| shown.get(k.0).map(|s| s.boid)) {
            Some(leader) => {
                budget.add(follow_leader(pos, &a.car, &leader, &kind.leader));
            }
            None => {
                budget.add(flocking.together());
            }
        }
        if drive.wander {
            let dice = Dice {
                seed: SEED,
                entity: me,
                step,
            };
            budget.add(wander(&mut a.wander, &a.car, &kind.wander, dice));
        }
        if drive.hold_still {
            budget.add(match_velocity(&a.car, Vec2::ZERO));
        }
        let velocity = a.car.steer(budget.total(), DT);
        a.actor.move_x(velocity.x * DT, solids);
        a.actor.move_y(velocity.y * DT, solids);
        next.push((
            me,
            Shown {
                boid: Boid::of(place(&a.actor), &a.car),
                alarmed: kind.alarm.spreads(&a.meter, step),
            },
        ));
    }
    for (me, s) in next {
        shown.record(me, s);
    }
    for call in calls.take(step) {
        noises.send(call);
    }
    if step.is_multiple_of(30) {
        noises.send(Noise {
            pos: hunter_at(step),
            loudness: FOOTSTEP,
            source: HUNTER,
        });
    }
    noises.flip();
    shown.flip();
    p.step += 1;
}

/// The plain meter keyed by `Key`, for `drive_for` (memories are copied as they are).
fn keyed_meter(meter: &Awareness<u32>) -> Awareness<Key> {
    let settings = AwarenessSettings {
        wary: 0.0,
        alarmed: 0.0,
        hysteresis: 0.0,
        decay: 0.0,
        hold_steps: 0,
        memory_slots: u32::MAX,
        forget_steps: u32::MAX,
    };
    let mut keyed = Awareness::new();
    for m in meter.memories() {
        keyed.remember(Key(m.source), m.pos, m.step, &settings);
    }
    keyed
}

// The glue side.

#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Hunter;

/// The key of the animal the herd follows.
struct Lead(u32);

/// The game's input: where the hunter is, and how he looks, smells and stands.
fn hunter(now: Res<StepNow>, mut q: Query<(&mut Body, &mut Sensed), With<Hunter>>) {
    let step = now.0;
    q.for_each(|(body, sensed)| {
        body.0 = standing_at(hunter_at(step));
        sensed.posture = if crouched(step) { 0.5 } else { 1.0 };
        sensed.stature = hunter_stature(step);
        sensed.scent = hunter_scent(step);
    });
}

/// The game's brain: an intent from the alert, turned into a `Drive`.
fn think(kinds: Res<SenseKinds>, lead: Res<Lead>, mut q: Query<(&Key, &Kind, &Aware, &mut Drive)>) {
    q.for_each(|(&key, &kind, aware, drive)| {
        let act = decide(aware.0.alert(&kinds.get(kind).awareness));
        *drive = drive_for(act, kind.0 as usize, key.0, lead.0, &aware.0);
    });
}

fn footsteps(now: Res<StepNow>, mut heard: ResMut<Heard>) {
    if now.0.is_multiple_of(30) {
        heard.0.send(Noise {
            pos: hunter_at(now.0),
            loudness: FOOTSTEP,
            source: Key(HUNTER),
        });
    }
}

fn glue(decoys: bool) -> (World, Phases, Vec<Entity>) {
    let mut rng = Pcg32::new(SEED, 4);
    let solids = scenery(&mut rng);
    let animals = spawn_plan(&mut rng, &solids);
    let lead = animals.iter().position(|a| a.kind == 1).unwrap() as u32;
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(SEED));
    let weather = WindPlace {
        settings: WEATHER,
        seed: SEED,
    };
    world.insert_resource(weather.now(0));
    world.insert_resource(weather);
    world.insert_resource(Scenery(solids));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(WIDTH, HEIGHT)),
        100,
    )));
    world.insert_resource(kinds());
    world.insert_resource(Staggers {
        look: LOOK,
        sniff: SNIFF,
    });
    world.insert_resource(Heard::default());
    world.insert_resource(Calls::default());
    world.insert_resource(Lead(lead));
    let mut showing = Showing::default();
    let mut entities = Vec::new();
    let mut doomed = Vec::new();
    for (i, a) in animals.iter().enumerate() {
        if decoys && i % 3 == 0 {
            // Spawned between the animals and despawned before the run, so swap-remove moves
            // later rows into their places: storage order is no longer spawn order.
            doomed.push(world.spawn((
                Key(10_000 + i as u32),
                Kind(a.kind as u16),
                Body(a.actor),
                Steering(a.car),
                Aware::default(),
                AlertBefore::default(),
            )));
        }
        let e = world.spawn((
            Key(i as u32),
            Kind(a.kind as u16),
            Body(a.actor),
            Velocity(Vec2::ZERO),
            Moved::default(),
            Steering(a.car),
            Wandering(Wander::new()),
            Aware::default(),
            AlertBefore::default(),
            Drive::default(),
        ));
        entities.push(e);
        showing.0.record(
            Key(i as u32),
            Shown {
                boid: Boid::of(place(&a.actor), &a.car),
                alarmed: false,
            },
        );
    }
    showing.0.flip();
    world.insert_resource(showing);
    world.spawn((
        Key(HUNTER),
        Hunter,
        Body(standing_at(hunter_at(0))),
        Sensed {
            stature: hunter_stature(0),
            scent: 1.0,
            movement: 1.0,
            posture: 1.0,
            visible: 1.0,
        },
    ));
    for e in doomed {
        world.despawn(e);
    }
    if decoys {
        // The decoys' keys went with them.
        assert!(world.resource::<Keys>().unwrap().len() == animals.len() + 1);
    }

    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, wind.after(STEP_NOW));
    phases.add(Phase::Input, hunter.after(STEP_NOW));
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, sense.after("crowd"));
    phases.add(Phase::PrePhysics, settle.after("sense"));
    phases.add(Phase::PrePhysics, send_calls.after("settle"));
    phases.add(Phase::PrePhysics, think.after("send_calls"));
    phases.add(Phase::PrePhysics, steer.after("think"));
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, footsteps);
    phases.add(Phase::PostPhysics, show);
    phases.add(Phase::PostPhysics, flip.after("show"));
    phases.build(&mut world).expect("build");
    (world, phases, entities)
}

fn compare(p: &Plain, world: &World, entities: &[Entity], at: &str) {
    for (i, (a, &e)) in p.animals.iter().zip(entities).enumerate() {
        let at = format!("{at}, animal {i}");
        assert_eq!(world.get::<Body>(e).unwrap().0, a.actor, "{at}: body");
        assert_eq!(world.get::<Steering>(e).unwrap().0, a.car, "{at}: vehicle");
        assert_eq!(
            world.get::<Wandering>(e).unwrap().0,
            a.wander,
            "{at}: wander"
        );
        assert_eq!(
            state_hash(world.get::<Aware>(e).unwrap()),
            state_hash(&a.meter),
            "{at}: awareness"
        );
    }
    let heard = world.resource::<Heard>().unwrap();
    assert_eq!(state_hash(heard), state_hash(&p.noises), "{at}: noises");
    let showing = world.resource::<Showing>().unwrap();
    assert_eq!(state_hash(showing), state_hash(&p.shown), "{at}: shown");
    let calls = world.resource::<Calls>().unwrap();
    assert_eq!(state_hash(calls), state_hash(&p.calls), "{at}: calls");
}

/// What happened in a run, so the comparison is known to cover something.
#[derive(Default, Debug)]
struct Seen {
    fled: bool,
    watched: bool,
    sensed: bool,
    calls: usize,
}

fn run_both(decoys: bool, steps: u32) -> Seen {
    let mut p = plain();
    let (mut world, mut phases, entities) = glue(decoys);
    compare(&p, &world, &entities, "start");
    let mut seen = Seen::default();
    for n in 0..steps {
        plain_step(&mut p);
        phases.run_step(&mut world);
        compare(&p, &world, &entities, &format!("step {n}"));
        for a in &p.animals {
            let alert = a.meter.alert(&p.kinds.0[a.kind].awareness);
            seen.fled |= alert == Alert::Alarmed;
            seen.watched |= alert == Alert::Wary;
            seen.sensed |= a.meter.memory(HUNTER).is_some();
        }
        seen.calls += p.noises.iter().filter(|n| n.source != HUNTER).count();
    }
    seen
}

#[test]
fn the_glue_hunt_equals_the_hunt_replays_loop_step_by_step() {
    let seen = run_both(false, 900);
    assert!(seen.sensed && seen.watched && seen.fled, "{seen:?}");
    assert!(seen.calls > 0, "{seen:?}");
}

#[test]
fn rows_reordered_by_despawns_change_nothing() {
    run_both(true, 300);
}

#[test]
fn the_wrappers_hash_as_the_module_types() {
    let car = Vehicle::new(Vec2::new(0.6, 0.8), 600.0, 60.0);
    assert_eq!(state_hash(&Steering(car)), state_hash(&car));
    let wander = Wander {
        offset: Vec2::new(0.0, 1.0),
    };
    assert_eq!(state_hash(&Wandering(wander)), state_hash(&wander));
}

#[test]
fn dice_puts_the_key_where_the_slot_was() {
    assert_eq!(
        dice(Key(7), 30, SEED),
        Dice {
            seed: SEED,
            entity: 7,
            step: 30,
        }
    );
}

#[test]
fn sense_notes_the_alert_as_the_step_began() {
    let (mut world, mut phases, entities) = glue(false);
    let e = entities[0];
    // A hit between steps fills the level; the settled state is still calm.
    world.get_mut::<Aware>(e).unwrap().0.sense(1.0, 0);
    phases.run_step(&mut world);
    assert_eq!(
        world.get::<AlertBefore>(e),
        Some(&AlertBefore(Alert::Alarmed))
    );
}

#[test]
fn steer_without_wandering_still_steers() {
    let (mut world, mut phases, entities) = glue(false);
    let e = entities[0];
    world.remove::<Wandering>(e);
    phases.run_step(&mut world);
    let car = world.get::<Steering>(e).unwrap().0;
    assert_eq!(world.get::<Velocity>(e), Some(&Velocity(car.velocity)));
}
