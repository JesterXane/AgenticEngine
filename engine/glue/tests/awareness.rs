//! Glue step 3, M13 part 1: the wind, the noise and shown buffers with their flip, the group
//! calls, `Aware` with `settle` and `send_calls`, and the per-kind settings tables
//! (`docs/design/g-ecs-glue.md`, section 5, "M13 perception, flocking, wind and scent"; section
//! 10, tests 1 and 4).

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, GroupCalls, HearingSettings, Noise,
    NoiseQueue, ScentSettings, SightRays, SightSettings, SightZone, Snapshot, Stature,
};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Vehicle, WanderSettings,
};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    AlertBefore, Aware, Body, Calls, FixedDt, Group, Heard, Key, Keys, Kind, STEP_NOW, SenseKind,
    SenseKinds, Showing, Shown, StepNow, WindNow, WindPlace, flip, send_calls, settle, step_now,
    wind,
};
use engine_physics::{Actor, WindSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;

const WEATHER: WindSettings = WindSettings {
    prevailing: -2.42,
    spread: 0.3,
    min_speed: 80.0,
    max_speed: 150.0,
    min_hold: 300,
    max_hold: 900,
    swing: 120,
    drift: 0.05,
    drift_period: 240,
};

/// A kind as the hunt replay's turkeys are, with its own call loudness and gap.
fn kind(call_loudness: f64, call_gap_steps: u32) -> SenseKind {
    SenseKind {
        sight: SightSettings {
            zones: vec![SightZone {
                range: 800.0,
                half_angle: PI / 3.0,
                rate: 0.6,
            }],
        },
        rays: SightRays::new(1 << 2),
        scent: ScentSettings {
            still_radius: 150.0,
            carry: 6.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 100.0,
            rate: 0.2,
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
            call_gap_steps,
        },
        flock: FlockSettings {
            radius: 400.0,
            neighbors: STARLING_NEIGHBORS,
            personal_space: 45.0,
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
    }
}

fn kinds() -> SenseKinds {
    // Two that call with different gaps, and one that never calls (as the hunt's deer).
    SenseKinds(vec![kind(2.5e5, 180), kind(1.0e6, 30), kind(0.0, 180)])
}

#[test]
fn wind_gives_the_wind_of_the_step_being_run() {
    let mut world = World::new();
    let place = WindPlace {
        settings: WEATHER,
        seed: SEED,
    };
    world.insert_resource(StepNow::default());
    world.insert_resource(place.now(0));
    world.insert_resource(place);
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, wind.after(STEP_NOW));
    phases.build(&mut world).expect("build");
    for step in 0..1_000u32 {
        phases.run_step(&mut world);
        assert_eq!(
            world.resource::<WindNow>().unwrap().0,
            WEATHER.at(step, SEED),
            "step {step}"
        );
    }
}

#[test]
fn shown_hashes_its_boid_then_whether_it_is_alarmed() {
    // As the hunt replay's own `Shown` does, so its golden can be reached.
    let shown = Shown {
        boid: Boid {
            pos: Vec2::new(1.5, -2.0),
            velocity: Vec2::new(3.0, 4.0),
            heading: Vec2::new(0.6, 0.8),
        },
        alarmed: true,
    };
    let mut hasher = StateHasher::new();
    shown.boid.pos.hash_state(&mut hasher);
    shown.boid.velocity.hash_state(&mut hasher);
    shown.boid.heading.hash_state(&mut hasher);
    true.hash_state(&mut hasher);
    assert_eq!(state_hash(&shown), hasher.finish());
}

#[test]
fn the_wrappers_hash_as_the_module_types_keyed_by_u32() {
    let settings = kind(1.0, 0).awareness;
    let mut glue = Awareness::<Key>::new();
    let mut plain = Awareness::<u32>::new();
    for (i, source) in [3u32, u32::MAX, 9, 3].into_iter().enumerate() {
        let pos = Vec2::new(i as f64, 2.0 * i as f64);
        glue.sense(0.2, i as u32);
        glue.remember(Key(source), pos, i as u32, &settings);
        plain.sense(0.2, i as u32);
        plain.remember(source, pos, i as u32, &settings);
    }
    glue.settle(DT, 4, &settings);
    plain.settle(DT, 4, &settings);
    assert_eq!(state_hash(&Aware(glue)), state_hash(&plain));

    let mut heard = Heard::default();
    let mut queue = NoiseQueue::<u32>::new();
    let mut showing = Showing::default();
    let mut snapshot = Snapshot::<u32, Shown>::new();
    for source in [7u32, 2, u32::MAX] {
        let pos = Vec2::new(source as f64, 1.0);
        heard.0.send(Noise {
            pos,
            loudness: 5.0,
            source: Key(source),
        });
        queue.send(Noise {
            pos,
            loudness: 5.0,
            source,
        });
        let shown = Shown {
            boid: Boid {
                pos: Vec2::new(1.0, source as f64),
                velocity: Vec2::ZERO,
                heading: Vec2::new(1.0, 0.0),
            },
            alarmed: source == 2,
        };
        showing.0.record(Key(source), shown);
        snapshot.record(source, shown);
    }
    assert_eq!(state_hash(&heard), state_hash(&queue));
    assert_eq!(state_hash(&showing), state_hash(&snapshot));
    heard.0.flip();
    queue.flip();
    showing.0.flip();
    snapshot.flip();
    assert_eq!(state_hash(&heard), state_hash(&queue));
    assert_eq!(state_hash(&showing), state_hash(&snapshot));

    let call = Noise {
        pos: Vec2::ZERO,
        loudness: 1.0,
        source: 4u32,
    };
    let mut calls = Calls::default();
    let mut groups = GroupCalls::<u16, u32>::new();
    let alarm = kind(1.0, 10).alarm;
    let keyed = Noise {
        pos: call.pos,
        loudness: call.loudness,
        source: Key(4),
    };
    calls.0.offer(1, keyed, 0, &alarm);
    groups.offer(1, call, 0, &alarm);
    assert_eq!(state_hash(&calls), state_hash(&groups));
    calls.0.take(0);
    groups.take(0);
    assert_eq!(state_hash(&calls), state_hash(&groups));
}

#[test]
fn aware_spawns_and_reads_back() {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    let mut meter = Awareness::new();
    meter.sense(0.5, 0);
    let e = world.spawn((Key(0), Aware(meter.clone()), AlertBefore(Alert::Calm)));
    assert_eq!(world.get::<Aware>(e), Some(&Aware(meter)));
    assert_eq!(world.get::<AlertBefore>(e), Some(&AlertBefore(Alert::Calm)));
}

/// One animal for the plain side: its key, kind, place and meter.
#[derive(Clone)]
struct Plain {
    key: u32,
    kind: u16,
    actor: Actor,
    meter: Awareness<u32>,
}

fn place(actor: &Actor) -> Vec2 {
    actor.pos.as_vec2() + actor.remainder + actor.size.as_vec2() * 0.5
}

struct Herd {
    world: World,
    phases: Phases,
    plain: Vec<Plain>,
    entities: Vec<Entity>,
    groups: GroupCalls<u16, u32>,
    noises: NoiseQueue<u32>,
    rng: Pcg32,
}

fn herd(seed: u64, count: u32) -> Herd {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(kinds());
    world.insert_resource(Calls::default());
    world.insert_resource(Heard::default());
    world.insert_resource(Showing::default());
    let mut rng = Pcg32::new(seed, 3);
    let mut plain = Vec::new();
    let mut entities = Vec::new();
    for key in 0..count {
        let kind = rng.below(3) as u16;
        let mut actor = Actor::new(
            IVec2::new(rng.below(500) as i32, rng.below(500) as i32),
            IVec2::new(20, 20),
            1,
            1,
        );
        actor.remainder = Vec2::new(rng.next_f64(), rng.next_f64());
        let e = world.spawn((
            Key(key),
            Kind(kind),
            Body(actor),
            Aware(Awareness::new()),
            AlertBefore(Alert::Calm),
        ));
        entities.push(e);
        plain.push(Plain {
            key,
            kind,
            actor,
            meter: Awareness::new(),
        });
    }
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, settle);
    phases.add(Phase::PrePhysics, send_calls.after("settle"));
    phases.add(Phase::PostPhysics, flip);
    phases.build(&mut world).expect("build");
    Herd {
        world,
        phases,
        plain,
        entities,
        groups: GroupCalls::new(),
        noises: NoiseQueue::new(),
        rng,
    }
}

/// One step: random stimuli as the senses would give them (to both sides alike, with the alert
/// noted first as `sense` notes it), then the glue's `settle`, `send_calls` and `flip` against the
/// module calls the hunt replay makes in that order.
fn step(h: &mut Herd) {
    let step = h.world.step() as u32;
    let table = kinds();
    for (p, &e) in h.plain.iter_mut().zip(&h.entities) {
        let settings = &table.0[p.kind as usize];
        let before = p.meter.alert(&settings.awareness);
        let stimulus = if h.rng.below(5) == 0 {
            h.rng.next_f64() * 0.5
        } else {
            0.0
        };
        p.meter.sense(stimulus, step);
        let aware = h.world.get_mut::<Aware>(e).unwrap();
        aware.0.sense(stimulus, step);
        h.world.insert(e, AlertBefore(before));
    }
    h.phases.run_step(&mut h.world);
    // The plain side, in the order the hunt replay's `animal_step` and `step` run them.
    for p in &mut h.plain {
        let settings = &table.0[p.kind as usize];
        // The alert noted ahead of the stimulus, above.
        let before = h
            .world
            .get::<AlertBefore>(h.entities[p.key as usize])
            .unwrap()
            .0;
        p.meter.settle(DT, step, &settings.awareness);
        let after = p.meter.alert(&settings.awareness);
        if let Some(call) = settings.alarm.call(before, after, place(&p.actor), p.key) {
            h.groups.offer(p.kind, call, step, &settings.alarm);
        }
    }
    for call in h.groups.take(step) {
        h.noises.send(call);
    }
    h.noises.flip();
}

fn check(h: &Herd, at: &str) {
    for p in &h.plain {
        let e = h.entities[p.key as usize];
        let aware = h.world.get::<Aware>(e).unwrap();
        assert_eq!(
            state_hash(aware),
            state_hash(&p.meter),
            "{at}: key {}",
            p.key
        );
    }
    let heard = h.world.resource::<Heard>().unwrap();
    assert_eq!(state_hash(heard), state_hash(&h.noises), "{at}: noises");
    let calls = h.world.resource::<Calls>().unwrap();
    assert_eq!(
        state_hash(calls),
        state_hash(&h.groups),
        "{at}: group calls"
    );
}

#[test]
fn settle_and_send_calls_equal_the_module_calls_the_hunt_makes() {
    let mut h = herd(5, 40);
    let mut calls = 0;
    for n in 0..600 {
        step(&mut h);
        check(&h, &format!("step {n}"));
        let heard = &h.world.resource::<Heard>().unwrap().0;
        calls += heard.len();
        for call in heard.iter() {
            assert_ne!(
                h.plain[call.source.0 as usize].kind, 2,
                "the silent kind called"
            );
        }
    }
    assert!(calls > 0, "nobody called");
    // The silent kind never calls.
    let heard_from_silent = h
        .plain
        .iter()
        .filter(|p| p.kind == 2)
        .any(|p| p.meter.alarmed_since().is_some());
    assert!(
        heard_from_silent,
        "the silent kind should become alarmed too"
    );
}

/// Two animals of kind 0 that both become alarmed on step 0, in the groups given (or none).
fn two_callers(groups: [Option<Group>; 2]) -> Herd {
    let mut h = herd(9, 2);
    for (i, group) in groups.into_iter().enumerate() {
        let e = h.entities[i];
        h.world.insert(e, Kind(0));
        if let Some(group) = group {
            h.world.insert(e, group);
        }
        h.world.get_mut::<Aware>(e).unwrap().0.sense(1.0, 0);
    }
    h.phases.run_step(&mut h.world);
    h
}

#[test]
fn two_flocks_of_one_kind_keep_their_own_call_gaps() {
    let h = two_callers([Some(Group(1)), Some(Group(2))]);
    let sources: Vec<Key> = h
        .world
        .resource::<Heard>()
        .unwrap()
        .0
        .iter()
        .map(|n| n.source)
        .collect();
    assert_eq!(sources, vec![Key(0), Key(1)]);
    let calls = &h.world.resource::<Calls>().unwrap().0;
    assert_eq!(calls.last_call(1), Some(0));
    assert_eq!(calls.last_call(2), Some(0));
    assert_eq!(
        calls.last_call(0),
        None,
        "the kind isn't the group when a group is set"
    );
}

#[test]
fn without_a_group_the_kind_is_the_group() {
    let h = two_callers([None, None]);
    let sources: Vec<Key> = h
        .world
        .resource::<Heard>()
        .unwrap()
        .0
        .iter()
        .map(|n| n.source)
        .collect();
    assert_eq!(
        sources,
        vec![Key(0)],
        "one call for the kind's group, from the smaller key"
    );
    assert_eq!(h.world.resource::<Calls>().unwrap().0.last_call(0), Some(0));
}

#[test]
fn one_flock_in_a_group_and_one_without_call_apart() {
    let h = two_callers([Some(Group(5)), None]);
    let heard = &h.world.resource::<Heard>().unwrap().0;
    assert_eq!(heard.len(), 2);
}

#[test]
fn a_group_hashes_as_its_u16_and_spawns() {
    assert_eq!(state_hash(&Group(4)), state_hash(&4u16));
    let mut world = World::new();
    let e = world.spawn((Group(3),));
    assert_eq!(world.get::<Group>(e), Some(&Group(3)));
}

#[test]
fn a_call_is_heard_on_the_step_after_it_is_made() {
    let mut h = herd(9, 1);
    h.plain[0].kind = 0;
    let e = h.entities[0];
    h.world.insert(e, Kind(0));
    // Fully alarmed from calm: it calls on this step, and it's heard on the next.
    h.world.get_mut::<Aware>(e).unwrap().0.sense(1.0, 0);
    h.phases.run_step(&mut h.world);
    let heard = &h.world.resource::<Heard>().unwrap().0;
    assert_eq!(heard.len(), 1);
    let call = heard.iter().next().unwrap();
    assert_eq!(call.source, Key(0));
    assert_eq!(call.loudness, 2.5e5);
    let body = h.world.get::<Body>(e).unwrap().0;
    assert_eq!(call.pos, place(&body));
    assert_eq!(h.world.resource::<Calls>().unwrap().0.last_call(0), Some(0));
    // Still alarmed: no new call, and last step's has been dropped.
    h.phases.run_step(&mut h.world);
    assert!(h.world.resource::<Heard>().unwrap().0.is_empty());
}

#[test]
fn an_alarm_already_showing_at_the_steps_start_gives_no_call() {
    // `AlertBefore` is the alert as the step began, as `sense` notes it: an animal alarmed by a
    // hit between steps (its level full, its settled state still calm) doesn't call.
    let mut h = herd(9, 1);
    let e = h.entities[0];
    h.world.insert(e, Kind(0));
    h.world.get_mut::<Aware>(e).unwrap().0.sense(1.0, 0);
    h.world.insert(e, AlertBefore(Alert::Alarmed));
    h.phases.run_step(&mut h.world);
    assert!(h.world.resource::<Heard>().unwrap().0.is_empty());
    assert!(h.world.get::<Aware>(e).unwrap().0.alarmed_since().is_some());
}

#[test]
fn flip_hands_over_both_buffers() {
    let mut world = World::new();
    world.insert_resource(Heard::default());
    world.insert_resource(Showing::default());
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, flip);
    phases.build(&mut world).expect("build");
    let shown = Shown {
        boid: Boid::of(
            Vec2::new(1.0, 2.0),
            &Vehicle::new(Vec2::new(1.0, 0.0), 1.0, 1.0),
        ),
        alarmed: false,
    };
    world.resource_mut::<Heard>().unwrap().0.send(Noise {
        pos: Vec2::ZERO,
        loudness: 1.0,
        source: Key(3),
    });
    world
        .resource_mut::<Showing>()
        .unwrap()
        .0
        .record(Key(3), shown);
    assert!(world.resource::<Heard>().unwrap().0.is_empty());
    assert_eq!(world.resource::<Showing>().unwrap().0.get(Key(3)), None);
    phases.run_step(&mut world);
    assert_eq!(world.resource::<Heard>().unwrap().0.len(), 1);
    assert_eq!(
        world.resource::<Showing>().unwrap().0.get(Key(3)),
        Some(&shown)
    );
    phases.run_step(&mut world);
    assert!(world.resource::<Heard>().unwrap().0.is_empty());
    assert_eq!(world.resource::<Showing>().unwrap().0.get(Key(3)), None);
}

#[test]
fn a_kind_picks_its_row_of_the_table() {
    let table = kinds();
    assert_eq!(table.get(Kind(1)).alarm.call_gap_steps, 30);
    assert_eq!(table.get(Kind(2)).alarm.call_loudness, 0.0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Kind(3)")]
fn a_kind_past_the_table_is_refused() {
    kinds().get(Kind(3));
}
