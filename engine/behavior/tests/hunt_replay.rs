//! M13 step 14: the hunt replay. 30 turkeys and 6 geese in flocks and 12 deer in a herd behind
//! a lead doe graze a 2000 by 1500 field while a hunter walks a scripted loop and fires three
//! times. Each animal sees (in zones, staggered), hears (footsteps, shots, alarm calls), keeps
//! an awareness meter and a memory, catches alarm from its neighbours, picks graze, watch or
//! flee with an M11 tree, and steers through the priority budget. 1,200 steps, hashed every 60.
//!
//! What this replay leaves out, because it isn't built on this branch:
//! - **the shots themselves.** A shot here is its noise only. Projectiles are M9; the design's
//!   step 14 has the hunter's shots fly and hit, which joins when M9 is merged.
//! - **occlusion.** There is no scenery, and every target is fully visible (M13-Q3 waits for
//!   M9's `Solids::cast`).
//! - **scent and wind,** which wait for the owner's answer on the wind model.
//!
//! The same constant is checked natively and as WebAssembly. Today's shared golden stays until
//! the two builds first differ; then each target gets its own (CLAUDE.md rule 5).

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, Eye, HearingSettings, Noise, NoiseQueue,
    SightSettings, SightZone, Snapshot, Stagger, Target,
};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Vehicle, Wander, WanderSettings,
    avoid_collisions, flee, flock, follow_leader, match_velocity, wander,
};
use engine_behavior::{
    BrainState, Context, Curve, Dice, Tree, action, condition, option, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_physics::{Aabb, ActorGrid};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;
const WIDTH: f64 = 2000.0;
const HEIGHT: f64 = 1500.0;
/// The hunter's key as a source of sights and noises: no animal has it.
const HUNTER: u32 = u32::MAX;
/// The steps the hunter fires on.
const SHOTS: [u32; 3] = [300, 700, 1000];
const SHOT_LOUDNESS: f64 = 6.25e6;
const FOOTSTEP_LOUDNESS: f64 = 9.0e4;
/// Sight is checked every fourth step, each animal on its own step of the four.
const LOOK: Stagger = Stagger {
    every: 4,
    seed: SEED,
};

const TURKEY: usize = 0;
const DEER: usize = 1;
const GOOSE: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Watch,
    Graze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    Alarmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {
    Awareness,
    Ease,
}

type HuntTree = Tree<Act, Cond, In>;

/// One kind of animal: its settings, passed in to every engine call.
struct Kind {
    /// Its layer on the actor grid; neighbours are sought on the same layer.
    layer: u32,
    count: usize,
    /// Where the group starts.
    home: Vec2,
    /// Its width, for its box on the grid, its clearance and its apparent size.
    size: f64,
    walk: f64,
    run: f64,
    max_force: f64,
    /// Whether the group follows a lead animal (a herd) or flocks.
    herd: bool,
    sight: SightSettings,
    ears: HearingSettings,
    awareness: AwarenessSettings,
    alarm: AlarmSettings,
    flock: FlockSettings,
    wander: WanderSettings,
}

fn sight(scale: f64) -> SightSettings {
    SightSettings {
        zones: vec![
            // A short all-round circle, a main cone and a long narrow cone.
            SightZone {
                range: 150.0 * scale,
                half_angle: PI,
                rate: 2.0,
            },
            SightZone {
                range: 800.0 * scale,
                half_angle: PI / 3.0,
                rate: 0.6,
            },
            SightZone {
                range: 1500.0 * scale,
                half_angle: PI / 12.0,
                rate: 0.2,
            },
        ],
    }
}

fn awareness() -> AwarenessSettings {
    AwarenessSettings {
        wary: 0.3,
        alarmed: 0.75,
        decay: 0.15,
        hold_steps: 30,
        memory_slots: 3,
        forget_steps: 600,
    }
}

fn kinds() -> [Kind; 3] {
    let ears = |threshold: f64| HearingSettings {
        threshold,
        gain: 0.2,
        max_noises: 4,
    };
    let flock = |separation: f64, alignment: f64, cohesion: f64, space: f64| FlockSettings {
        radius: 400.0,
        neighbors: STARLING_NEIGHBORS,
        personal_space: space,
        separation,
        alignment,
        cohesion,
    };
    let wander = |walk: f64| WanderSettings {
        distance: walk * 0.5,
        radius: walk * 0.4,
        jitter: 0.3,
    };
    [
        Kind {
            layer: 1 << 0,
            count: 30,
            home: Vec2::new(600.0, 500.0),
            size: 30.0,
            walk: 60.0,
            run: 300.0,
            max_force: 600.0,
            herd: false,
            sight: sight(1.0),
            ears: ears(1.0),
            awareness: awareness(),
            alarm: AlarmSettings {
                call_loudness: 2.5e5,
                contagion: 1.5,
            },
            flock: flock(1000.0, 0.5, 0.1, 45.0),
            wander: wander(60.0),
        },
        Kind {
            layer: 1 << 1,
            count: 12,
            home: Vec2::new(1300.0, 400.0),
            size: 60.0,
            walk: 80.0,
            run: 500.0,
            max_force: 900.0,
            herd: true,
            sight: sight(1.2),
            ears: ears(0.5),
            awareness: awareness(),
            // Deer don't call; they watch each other.
            alarm: AlarmSettings {
                call_loudness: 0.0,
                contagion: 2.0,
            },
            // A herd uses separation only; the lead doe gives the rest.
            flock: flock(2000.0, 0.0, 0.0, 90.0),
            wander: wander(80.0),
        },
        Kind {
            layer: 1 << 2,
            count: 6,
            home: Vec2::new(400.0, 1200.0),
            size: 30.0,
            walk: 50.0,
            run: 250.0,
            max_force: 500.0,
            herd: false,
            sight: sight(1.0),
            ears: ears(1.0),
            awareness: awareness(),
            alarm: AlarmSettings {
                call_loudness: 1.0e6,
                contagion: 1.0,
            },
            flock: flock(1000.0, 0.5, 0.1, 45.0),
            wander: wander(50.0),
        },
    ]
}

const HERD: LeaderSettings = LeaderSettings {
    behind: 80.0,
    slowing_distance: 150.0,
    clear_ahead: 200.0,
    clear_half_width: 50.0,
};

#[derive(Clone, Debug)]
struct Animal {
    kind: u8,
    pos: Vec2,
    car: Vehicle,
    wander: Wander,
    meter: Awareness<u32>,
    brain: BrainState,
    intent: Option<Act>,
}

/// A component of the test's ECS world (`DECISIONS.md`, "ECS Phase 6, the engine port"). The
/// engine's own types stay free of the ECS; a game wraps them (`DECISIONS.md`, "Track G resumes
/// after the ECS merge").
impl Component for Animal {}

impl StateHash for Animal {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.kind.hash_state(hasher);
        self.pos.hash_state(hasher);
        self.car.hash_state(hasher);
        self.wander.hash_state(hasher);
        self.meter.hash_state(hasher);
        self.brain.hash_state(hasher);
        let intent: u8 = match self.intent {
            None => 0,
            Some(Act::Flee) => 1,
            Some(Act::Watch) => 2,
            Some(Act::Graze) => 3,
        };
        intent.hash_state(hasher);
    }
}

/// What an animal shows the others, read a step later.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    boid: Boid,
    alarmed: bool,
}

impl StateHash for Shown {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.boid.pos.hash_state(hasher);
        self.boid.velocity.hash_state(hasher);
        self.boid.heading.hash_state(hasher);
        self.alarmed.hash_state(hasher);
    }
}

/// What the tree may read: the animal's own awareness.
struct View {
    alarmed: bool,
    level: f64,
}

impl Context<Cond, In> for View {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::Alarmed => self.alarmed,
        }
    }

    fn input(&self, k: &In) -> f64 {
        match k {
            In::Awareness => self.level,
            In::Ease => 1.0 - self.level,
        }
    }
}

fn hunt_tree() -> HuntTree {
    let tree = Tree::build(selector(vec![
        sequence(vec![condition(Cond::Alarmed), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Watch)).consider(In::Awareness, Curve::Ease(Ease::Linear)),
            option(action(Act::Graze))
                .weight(0.3)
                .consider(In::Ease, Curve::Ease(Ease::Linear))
                .running_bonus(0.25),
        ]),
    ]));
    match tree {
        Ok(tree) => tree,
        Err(errors) => panic!("{errors:?}"),
    }
}

struct Hunt {
    tree: HuntTree,
    kinds: [Kind; 3],
    world: World,
    /// Every animal, in spawn order.
    order: Vec<Entity>,
    /// The deer the herd follows.
    lead_doe: u32,
    noises: NoiseQueue<u32>,
    shown: Snapshot<u32, Shown>,
    step: u32,
    /// Alarm calls made so far. Not part of the state: it only counts.
    calls: u32,
}

impl StateHash for Hunt {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.order.len() as u64).hash_state(hasher);
        for &e in &self.order {
            e.index().hash_state(hasher);
            self.world
                .get::<Animal>(e)
                .expect("alive")
                .hash_state(hasher);
        }
        self.lead_doe.hash_state(hasher);
        self.noises.hash_state(hasher);
        self.shown.hash_state(hasher);
        self.step.hash_state(hasher);
    }
}

/// Where the hunter is on `step`: a loop round the field.
fn hunter_at(step: u32) -> Vec2 {
    let t = step as f64;
    Vec2::new(
        1000.0 + 700.0 * cos(t * 0.004),
        750.0 + 450.0 * sin(t * 0.0052),
    )
}

/// How the hunter looks to an animal on `step`: crouched from step 400 to 700.
fn hunter_target(step: u32) -> Target {
    Target {
        pos: hunter_at(step),
        movement: 1.0,
        posture: if (400..700).contains(&step) { 0.5 } else { 1.0 },
        visible: 1.0,
    }
}

fn hunt() -> Hunt {
    let tree = hunt_tree();
    let kinds = kinds();
    let mut rng = Pcg32::new(SEED, 14);
    let mut world = World::new();
    let mut order: Vec<Entity> = Vec::new();
    let mut lead_doe = HUNTER;
    let mut shown = Snapshot::new();
    for (k, kind) in kinds.iter().enumerate() {
        for n in 0..kind.count {
            let pos =
                kind.home + Vec2::new(rng.range_f64(-150.0, 150.0), rng.range_f64(-150.0, 150.0));
            let angle = rng.range_f64(0.0, 2.0 * PI);
            let car = Vehicle::new(Vec2::new(cos(angle), sin(angle)), kind.max_force, kind.walk);
            let entity = world.spawn((Animal {
                kind: k as u8,
                pos,
                car,
                wander: Wander::new(),
                meter: Awareness::new(),
                brain: tree.brain(),
                intent: None,
            },));
            if k == DEER && n == 0 {
                lead_doe = entity.index();
            }
            // What everyone shows before the first step.
            shown.record(
                entity.index(),
                Shown {
                    boid: Boid::of(pos, &car),
                    alarmed: false,
                },
            );
            order.push(entity);
        }
    }
    shown.flip();
    Hunt {
        tree,
        kinds,
        world,
        order,
        lead_doe,
        noises: NoiseQueue::new(),
        shown,
        step: 0,
        calls: 0,
    }
}

/// An animal's box on the actor grid: `size` square around its position.
fn body(pos: Vec2, size: f64) -> Aabb {
    let half = (size / 2.0) as i32;
    Aabb::new(
        IVec2::new(pos.x.floor() as i32 - half, pos.y.floor() as i32 - half),
        IVec2::new(2 * half, 2 * half),
    )
}

/// One step, visiting the animals in `order`. Every animal reads the others, and the noises,
/// as they were at the end of the step before, so the order must not matter.
fn step(h: &mut Hunt, order: &[Entity]) {
    let step = h.step;
    let target = hunter_target(step);

    // The step's actor grid, from where everyone was shown to be.
    let mut grid: ActorGrid<u32> = ActorGrid::new(
        Aabb::new(IVec2::new(0, 0), IVec2::new(WIDTH as i32, HEIGHT as i32)),
        100,
    );
    for &e in order {
        let a = h.world.get::<Animal>(e).expect("alive");
        let kind = &h.kinds[a.kind as usize];
        if let Some(shown) = h.shown.get(e.index()) {
            grid.insert(e.index(), body(shown.boid.pos, kind.size), kind.layer);
        }
    }

    for &e in order {
        let me = e.index();
        let a = h.world.get_mut::<Animal>(e).expect("alive");
        let kind = &h.kinds[a.kind as usize];
        let before = a.meter.alert(&kind.awareness);
        let eye = Eye {
            pos: a.pos,
            facing: a.car.heading,
        };

        // Sight of the hunter, on this animal's steps.
        if LOOK.due(me, step)
            && let Some(sighting) = kind.sight.see(&eye, &target)
        {
            a.meter.see(
                HUNTER,
                target.pos,
                &sighting,
                LOOK.elapsed(DT),
                step,
                &kind.awareness,
            );
        }
        // Hearing: last step's footsteps, shots and calls.
        for heard in kind.ears.hear(a.pos, Some(me), h.noises.iter()) {
            a.meter.hear(&heard, step, &kind.awareness);
        }
        // Neighbours of its own kind, as they were shown.
        let near = kind.flock.nearest(&grid, kind.layer, me, a.pos, |key| {
            h.shown.get(key).map(|shown| shown.boid)
        });
        // Alarm caught by sight from alarmed neighbours.
        for n in &near {
            if h.shown.get(n.key).is_some_and(|shown| shown.alarmed) {
                let rate = kind
                    .alarm
                    .catch(&kind.sight, &eye, n.boid.pos, kind.size, 1.0);
                a.meter.sense(rate * DT, step);
            }
        }
        a.meter.settle(DT, step, &kind.awareness);
        let after = a.meter.alert(&kind.awareness);
        if let Some(call) = kind.alarm.call(before, after, a.pos, me) {
            h.noises.send(call);
            h.calls += 1;
        }

        // The brain: graze, watch or flee.
        let view = View {
            alarmed: after == Alert::Alarmed,
            level: a.meter.level(),
        };
        let dice = Dice {
            seed: SEED,
            entity: me,
            step,
        };
        h.tree.tick(&mut a.brain, &view, dice);
        a.intent = h.tree.intent(&a.brain).copied();

        // Steering, in the decided order: avoid, separate, flee, flock, then the rest.
        a.car.max_speed = if a.intent == Some(Act::Flee) {
            kind.run
        } else {
            kind.walk
        };
        let flocking = flock(a.pos, &a.car, &near, &kind.flock);
        let mut budget = a.car.budget(DT);
        budget.add(avoid_collisions(a.pos, &a.car, &near, kind.size, 1.0));
        budget.add(flocking.separation);
        // Flee from where the hunter was last sensed; failing that, from the latest thing sensed.
        if a.intent == Some(Act::Flee)
            && let Some(threat) = a.meter.memory(HUNTER).or(a.meter.latest())
        {
            budget.add(flee(a.pos, &a.car, threat.pos));
        }
        let leader = if kind.herd && me != h.lead_doe {
            h.shown.get(h.lead_doe).map(|shown| shown.boid)
        } else {
            None
        };
        match leader {
            Some(doe) => {
                budget.add(follow_leader(a.pos, &a.car, &doe, &HERD));
            }
            None => {
                budget.add(flocking.together());
            }
        }
        match a.intent {
            Some(Act::Graze) => {
                budget.add(wander(&mut a.wander, &a.car, &kind.wander, dice));
            }
            Some(Act::Watch) | None => {
                budget.add(match_velocity(&a.car, Vec2::ZERO));
            }
            Some(Act::Flee) => {}
        }
        let velocity = a.car.steer(budget.total(), DT);
        a.pos += velocity * DT;
        a.pos = Vec2::new(a.pos.x.clamp(0.0, WIDTH), a.pos.y.clamp(0.0, HEIGHT));

        h.shown.record(
            me,
            Shown {
                boid: Boid::of(a.pos, &a.car),
                alarmed: after == Alert::Alarmed,
            },
        );
    }

    // The hunter's own noises: a footstep every half second, and the shots.
    if step.is_multiple_of(30) {
        h.noises.send(Noise {
            pos: target.pos,
            loudness: FOOTSTEP_LOUDNESS,
            source: HUNTER,
        });
    }
    if SHOTS.contains(&step) {
        h.noises.send(Noise {
            pos: target.pos,
            loudness: SHOT_LOUDNESS,
            source: HUNTER,
        });
    }
    h.noises.flip();
    h.shown.flip();
    h.step += 1;
}

/// Runs the hunt, visiting the animals in spawn order or in reverse.
fn run(reversed: bool) -> Vec<(u32, u64)> {
    let mut h = hunt();
    let mut order = h.order.clone();
    if reversed {
        order.reverse();
    }
    let mut checkpoints = vec![(0, state_hash(&h))];
    for n in 1..=1_200 {
        step(&mut h, &order);
        if n % 60 == 0 {
            checkpoints.push((n, state_hash(&h)));
        }
    }
    checkpoints
}

// GOLDEN: record on first run (native, then check the wasm build reaches the same values).
const GOLDEN: [u64; 21] = [0; 21];

#[test]
fn the_hunt_replay_matches_its_golden_hashes() {
    let got = run(false);
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_hunt_replay_is_the_same_every_run() {
    assert_eq!(run(false), run(false));
}

#[test]
fn the_hunt_replay_is_the_same_in_any_update_order() {
    // Double buffering (M13-Q11 A): visiting the animals backwards changes nothing.
    assert_eq!(run(true), run(false));
}

#[test]
fn the_hunt_has_grazing_flight_and_alarm_calls() {
    let mut h = hunt();
    let order = h.order.clone();
    let mut seen = [false; 3];
    let mut fled_by_kind = [false; 3];
    for _ in 0..1_200 {
        step(&mut h, &order);
        for &e in &h.order {
            let a = h.world.get::<Animal>(e).expect("alive");
            if let Some(act) = a.intent {
                seen[act as usize] = true;
                if act == Act::Flee {
                    fled_by_kind[a.kind as usize] = true;
                }
            }
        }
    }
    assert!(seen[Act::Graze as usize], "nobody grazed");
    assert!(seen[Act::Flee as usize], "nobody fled");
    // The first shot is under 1000 units from the turkeys, where it is far above their
    // threshold: they are alarmed, and turkeys call.
    assert!(fled_by_kind[TURKEY], "no turkey fled");
    assert!(h.calls > 0, "no alarm call was made");
    let _ = (DEER, GOOSE);
}

#[test]
fn nobody_leaves_the_field_or_outruns_its_kind() {
    let mut h = hunt();
    let order = h.order.clone();
    for _ in 0..1_200 {
        step(&mut h, &order);
        for &e in &h.order {
            let a = h.world.get::<Animal>(e).expect("alive");
            let kind = &h.kinds[a.kind as usize];
            assert!((0.0..=WIDTH).contains(&a.pos.x) && (0.0..=HEIGHT).contains(&a.pos.y));
            assert!(a.car.speed() <= kind.run + 1e-9, "speed {}", a.car.speed());
            assert!((0.0..=1.0).contains(&a.meter.level()));
        }
    }
}
