//! Glue step 7: M13's hunt replay run through the glue (`docs/design/g-ecs-glue.md`, section 8,
//! "New replays through the glue"; section 10, tests 6 and 7). The scenario of
//! `engine/behavior/tests/hunt_replay.rs`: 30 turkeys and 6 geese in flocks and 12 deer behind a
//! lead doe graze a field with trees, a hedge and a rail fence under a wind that holds and
//! swings, while a hunter walks a loop and fires a musket, a fowling piece and a bow; 1,200
//! steps, hashed every 60.
//!
//! Every engine part runs as the glue's components and systems, in `Phases`: `crowd`, `sense`,
//! `settle`, `send_calls`, `steer`, `move_bodies`, `cards`, `fly_shots`, `spent_shots`, `show`
//! and `flip`, with `Trees` and `dice` for the brains. The test's own systems are the game's
//! parts: where the hunter is and how he looks, the brain's context and the `Drive` it gives,
//! what a hit does, the footsteps and the firing.
//!
//! The hash reads the plain replay's fields in its order, by key. Animals keep keys 0 to 47 (the
//! plain replay's `e.index()`) and the hunter `u32::MAX`, given explicitly. Shots get keys from
//! the counter, so the test keeps their launch numbers. The plain replay keys call groups by a
//! `u8` kind and the glue by a `u16`, so the hash writes each group's last call as the plain
//! replay's `GroupCalls<u8, u32>` would.

use core::f64::consts::PI;
use std::collections::BTreeMap;

use engine_behavior::sense::{
    AlarmSettings, Alert, AwarenessSettings, HearingSettings, ScentSettings, SightRays,
    SightSettings, SightZone, Stagger, Stature,
};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Vehicle, Wander, WanderSettings,
};
use engine_behavior::{
    Context, Curve, Tree, action, condition, option, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::message::MessageReader;
use engine_ecs::query::{Query, QueryState, With};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::{Threads, World, WorldConfig};
use engine_glue::{
    AlertBefore, Aware, Body, Brain, Calls, CardForward, CardGrid, Crowd, DiceSeed, Drive, FixedDt,
    Heard, HurtShapes, Hurtbox, Intent, Key, Keys, Kind, Moved, ProjectileKinds, STEP_NOW, Scenery,
    SenseKind, SenseKinds, Sensed, Shot, ShotLimits, Showing, Shown, Staggers, Steering, StepNow,
    Trees, Velocity, Wandering, WindNow, WindPlace, cards, crowd, dice, flip, fly_shots, launch,
    move_bodies, send_calls, sense, settle, show, spent_shots, steer, step_now, wind,
};
use engine_physics::{
    Aabb, Actor, ActorGrid, HeightSpan, HurtCard, HurtShape, ProjectileHit, ProjectileKind,
    SolidBox, SolidRef, Solids, Spread, Struck, TileMap, WindSettings, Zone, aim_axes,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;
const WIDTH: i32 = 2000;
const HEIGHT: i32 = 1500;
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -981.0);
const WALK: u32 = 1 << 0;
const SHOT: u32 = 1 << 1;
const SIGHT: u32 = 1 << 2;
const RAYS: SightRays = SightRays::new(SIGHT);
const HUNTER: u32 = u32::MAX;
const SHOTS: [u32; 3] = [300, 700, 1000];
const SHOT_LOUDNESS: f64 = 6.25e6;
const FOOTSTEP_LOUDNESS: f64 = 9.0e4;
const LOOK: Stagger = Stagger {
    every: 4,
    seed: SEED,
};
const SNIFF: Stagger = Stagger {
    every: 6,
    seed: SEED + 1,
};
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
const DEER: usize = 1;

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
type HuntTrees = Trees<Act, Cond, In>;

/// The game's own per-kind settings, beside the glue's `SenseKind` row.
struct GameKind {
    layer: u32,
    count: usize,
    home: IVec2,
    body: IVec2,
    walk: f64,
    run: f64,
    max_force: f64,
    herd: bool,
    shape: HurtShape,
    aim_height: f64,
    half_depth: f64,
}

fn sight(scale: f64, main_half_angle: f64) -> SightSettings {
    SightSettings {
        zones: vec![
            SightZone {
                range: 150.0 * scale,
                half_angle: PI,
                rate: 2.0,
            },
            SightZone {
                range: 800.0 * scale,
                half_angle: main_half_angle,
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
        hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
        decay: 0.15,
        hold_steps: 30,
        memory_slots: 3,
        forget_steps: 600,
    }
}

fn zone(name: &'static str, min: (f64, f64), max: (f64, f64), priority: i32) -> Zone {
    Zone {
        name,
        min: Vec2::new(min.0, min.1),
        max: Vec2::new(max.0, max.1),
        multiplier: if priority > 0 { 3.0 } else { 1.0 },
        priority,
    }
}

const HERD: LeaderSettings = LeaderSettings {
    behind: 80.0,
    slowing_distance: 150.0,
    clear_ahead: 200.0,
    clear_half_width: 50.0,
    gain: 1.0,
    swerve: engine_behavior::steer::Swerve::Full,
};

/// The plain replay's three kinds, split into the glue's table and the game's own.
fn kinds() -> (SenseKinds, Vec<GameKind>) {
    let ears = |threshold: f64| HearingSettings {
        threshold,
        gain: 0.2,
        max_noises: 4,
    };
    let nose = |rate: f64| ScentSettings {
        still_radius: 150.0,
        carry: 6.0,
        narrow_half_angle: PI / 6.0,
        narrow_speed: 100.0,
        rate,
    };
    let flock = |separation: f64, alignment: f64, cohesion: f64, space: f64| FlockSettings {
        radius: 400.0,
        neighbors: STARLING_NEIGHBORS,
        personal_space: space,
        separation,
        alignment,
        cohesion,
        separation_fades: false,
    };
    let wander = |walk: f64| WanderSettings {
        distance: walk * 0.5,
        radius: walk * 0.4,
        jitter: 0.3,
    };
    let row = |sight: SightSettings,
               scent: ScentSettings,
               hearing: HearingSettings,
               alarm: AlarmSettings,
               flock: FlockSettings,
               wander: WanderSettings,
               eye_height: f64,
               height: f64| SenseKind {
        sight,
        rays: RAYS,
        scent,
        hearing,
        awareness: awareness(),
        alarm,
        flock,
        leader: HERD,
        wander,
        eye_height,
        stature: Stature { base: 0.0, height },
        avoid_seconds: 1.0,
        contain: None,
        swerve: engine_behavior::steer::Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    };
    let table = SenseKinds(vec![
        row(
            sight(1.0, PI / 3.0),
            nose(0.2),
            ears(1.0),
            AlarmSettings {
                call_loudness: 2.5e5,
                contagion: 1.5,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            flock(1000.0, 0.5, 0.1, 45.0),
            wander(60.0),
            50.0,
            60.0,
        ),
        row(
            sight(1.2, 5.0 * PI / 12.0),
            nose(0.8),
            ears(0.5),
            AlarmSettings {
                call_loudness: 0.0,
                contagion: 2.0,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            flock(2000.0, 0.0, 0.0, 90.0),
            wander(80.0),
            100.0,
            140.0,
        ),
        row(
            sight(1.0, PI / 3.0),
            nose(0.2),
            ears(1.0),
            AlarmSettings {
                call_loudness: 1.0e6,
                contagion: 1.0,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            flock(1000.0, 0.5, 0.1, 45.0),
            wander(50.0),
            45.0,
            55.0,
        ),
    ]);
    let game = vec![
        GameKind {
            layer: 1 << 0,
            count: 30,
            home: IVec2::new(600, 500),
            body: IVec2::new(30, 30),
            walk: 60.0,
            run: 300.0,
            max_force: 600.0,
            herd: false,
            shape: HurtShape::new(vec![
                zone("body", (-15.0, 10.0), (15.0, 45.0), 0),
                zone("head", (8.0, 40.0), (20.0, 60.0), 1),
            ]),
            aim_height: 28.0,
            half_depth: 6.0,
        },
        GameKind {
            layer: 1 << 1,
            count: 12,
            home: IVec2::new(1300, 400),
            body: IVec2::new(60, 60),
            walk: 80.0,
            run: 500.0,
            max_force: 900.0,
            herd: true,
            shape: HurtShape::new(vec![
                zone("body", (-30.0, 50.0), (30.0, 110.0), 0),
                zone("head", (25.0, 100.0), (45.0, 140.0), 1),
            ]),
            aim_height: 80.0,
            half_depth: 10.0,
        },
        GameKind {
            layer: 1 << 2,
            count: 6,
            home: IVec2::new(400, 1200),
            body: IVec2::new(30, 30),
            walk: 50.0,
            run: 250.0,
            max_force: 500.0,
            herd: false,
            shape: HurtShape::new(vec![
                zone("body", (-15.0, 5.0), (15.0, 35.0), 0),
                zone("head", (8.0, 30.0), (18.0, 55.0), 1),
            ]),
            aim_height: 20.0,
            half_depth: 6.0,
        },
    ];
    (table, game)
}

const WEAPONS: [ProjectileKind; 3] = [
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.0,
        half: 0.9,
        pierce: 0,
        solid_mask: SHOT,
        target_mask: u32::MAX,
    },
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.0,
        half: 0.15,
        pierce: 0,
        solid_mask: SHOT,
        target_mask: u32::MAX,
    },
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.4,
        half: 1.5,
        pierce: 1,
        solid_mask: SHOT,
        target_mask: u32::MAX,
    },
];
const SPEEDS: [f64; 3] = [30_000.0, 25_000.0, 5_000.0];

fn spreads() -> [Spread; 3] {
    [
        Spread::disc(1, 0.5, 0.006),
        Spread::disc(12, 0.7, 0.03).with_centre_pellet(),
        Spread::disc(1, 0.5, 0.004),
    ]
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

fn hunter_at(step: u32) -> Vec2 {
    let t = step as f64;
    Vec2::new(
        1000.0 + 700.0 * cos(t * 0.004),
        750.0 + 450.0 * sin(t * 0.0052),
    )
}

fn crouched(step: u32) -> bool {
    (400..700).contains(&step)
}

fn hunter_stature(step: u32) -> Stature {
    Stature {
        base: 0.0,
        height: if crouched(step) { 90.0 } else { 170.0 },
    }
}

fn hunter_scent(step: u32) -> f64 {
    if SHOTS.iter().any(|&shot| step > shot && step <= shot + 180) {
        2.0
    } else {
        1.0
    }
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn scenery(rng: &mut Pcg32) -> Solids {
    let mut boxes = vec![SolidBox {
        aabb: Aabb::new(IVec2::new(-20_000, -20_000), IVec2::new(42_000, 42_000)),
        layer: SHOT,
        height: Some(HeightSpan::new(-50, 0)),
    }];
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(1_460, 200), IVec2::new(20, 700)),
        layer: SIGHT,
        height: Some(HeightSpan::new(0, 200)),
    });
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(700, 900), IVec2::new(500, 10)),
        layer: WALK,
        height: Some(HeightSpan::new(0, 110)),
    });
    for _ in 0..8 {
        let pos = IVec2::new(range(rng, 100, 1_900), range(rng, 100, 1_400));
        boxes.push(SolidBox {
            aabb: Aabb::new(pos, IVec2::new(30, 30)),
            layer: WALK | SHOT | SIGHT,
            height: None,
        });
    }
    let mut edge = TileMap::new(IVec2::new(0, 0), IVec2::new(100, 100), 20, 15, WALK);
    edge.outside_solid = true;
    Solids::new(boxes, Some(edge), 400)
}

fn place(actor: &Actor) -> Vec2 {
    actor.pos.as_vec2() + actor.remainder + actor.size.as_vec2() * 0.5
}

/// A zero-size actor whose middle is exactly `at`: its whole units, and the rest as remainder.
fn standing_at(at: Vec2) -> Actor {
    let pos = IVec2::new(at.x.floor() as i32, at.y.floor() as i32);
    let mut actor = Actor::new(pos, IVec2::ZERO, 0, 0);
    actor.remainder = Vec2::new(at.x - at.x.floor(), at.y - at.y.floor());
    actor
}

fn ground(pos: IVec2, size: IVec2) -> Vec3 {
    Vec3::from_plane(pos.as_vec2() + size.as_vec2() * 0.5, 0.0)
}

#[derive(Clone, Copy, Debug)]
struct Logged {
    shot: u32,
    code: u32,
    zone: u32,
    point: Vec3,
    time: f64,
    stopped: bool,
}

const SOLID_CODES: u32 = 1 << 30;

impl StateHash for Logged {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.shot.hash_state(hasher);
        self.code.hash_state(hasher);
        self.zone.hash_state(hasher);
        self.point.hash_state(hasher);
        self.time.hash_state(hasher);
        self.stopped.hash_state(hasher);
    }
}

fn solid_code(solid: SolidRef) -> u32 {
    SOLID_CODES
        + match solid {
            SolidRef::Box(id) => id.0,
            SolidRef::Tile { row, col } => 10_000 + row as u32 * 100 + col as u32,
            SolidRef::Line { line, segment } => 15_000 + line * 100 + segment,
            SolidRef::Outside => 20_000,
        }
}

/// The hunter, the one thing the animals sense.
#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Hunter;

/// An animal's wounds: the game's own.
#[derive(Component, Clone, Copy, Debug, Default)]
#[component(opaque)]
struct Wounds(u32);

/// The game's state beside the world.
struct Game {
    kinds: Vec<GameKind>,
    spreads: [Spread; 3],
    lead_doe: Key,
    next_shot: u32,
    /// Each shot's launch number, by key.
    ids: BTreeMap<Key, u32>,
    log: Vec<Logged>,
}

/// Input: where the hunter is, how he stands, smells and shows; and the cards' facing, toward
/// the middle of the field from him.
fn hunter(
    now: Res<StepNow>,
    mut forward: ResMut<CardForward>,
    mut q: Query<(&mut Body, &mut Sensed), With<Hunter>>,
) {
    let step = now.0;
    let at = hunter_at(step);
    q.for_each(|(body, sensed)| {
        body.0 = standing_at(at);
        sensed.stature = hunter_stature(step);
        sensed.scent = hunter_scent(step);
        sensed.posture = if crouched(step) { 0.5 } else { 1.0 };
    });
    let view = (Vec2::new(WIDTH as f64 / 2.0, HEIGHT as f64 / 2.0) - at).normalized_or_zero();
    forward.0 = if view == Vec2::ZERO {
        Vec2::new(0.0, 1.0)
    } else {
        view
    };
}

/// What `think` reads and writes of each animal.
type Thinking = (
    &'static Key,
    &'static Kind,
    &'static Aware,
    &'static mut Brain,
    &'static mut Intent<Act>,
    &'static mut Drive,
);

/// PrePhysics, between `send_calls` and `steer`: the brain, then what it asks of the steering.
fn think(
    (now, seed): (Res<StepNow>, Res<DiceSeed>),
    (table, trees, game): (Res<SenseKinds>, Res<HuntTrees>, Res<Game>),
    mut q: Query<Thinking>,
) {
    let step = now.0;
    q.for_each(|(&key, &kind, aware, brain, intent, drive)| {
        let settings = table.get(kind);
        let own = &game.kinds[kind.0 as usize];
        let meter = &aware.0;
        let view = View {
            alarmed: meter.alert(&settings.awareness) == Alert::Alarmed,
            level: meter.level(),
        };
        let tree = trees.get(kind);
        tree.tick(&mut brain.0, &view, dice(key, step, seed.0));
        intent.0 = tree.intent(&brain.0).copied();
        let fleeing = intent.0 == Some(Act::Flee);
        *drive = Drive {
            top_speed: if fleeing { own.run } else { own.walk },
            flee_from: if fleeing {
                meter
                    .memory(Key(HUNTER))
                    .or(meter.latest())
                    .map(|threat| threat.pos)
            } else {
                None
            },
            follow: (own.herd && key != game.lead_doe).then_some(game.lead_doe),
            wander: intent.0 == Some(Act::Graze),
            hold_still: matches!(intent.0, Some(Act::Watch) | None),
            stand: false,
        };
    });
}

/// Physics, after `fly_shots`: hits are logged, and a hit animal is wounded and takes fright.
fn struck(
    mut hits: MessageReader<ProjectileHit<Key>>,
    (now, keys, mut game): (Res<StepNow>, Res<Keys>, ResMut<Game>),
    mut animals: Query<(&mut Wounds, &mut Aware)>,
) {
    let game = &mut *game;
    for hit in hits.read() {
        let (code, zone) = match hit.what {
            Struck::Target { key, zone } => (key.0, zone),
            Struck::Solid(solid) => (solid_code(solid), 0),
        };
        game.log.push(Logged {
            shot: game.ids[&hit.projectile],
            code,
            zone,
            point: hit.point,
            time: hit.time,
            stopped: hit.stopped,
        });
        if let Struck::Target { key, .. } = hit.what
            && let Some((wounds, aware)) = keys.entity(key).and_then(|e| animals.get_mut(e))
        {
            wounds.0 += 1;
            aware.0.sense(1.0, now.0);
        }
    }
}

/// Physics, after `spent_shots`: a footstep every half second, and the shots on their steps,
/// at the animal nearest the hunter (the smallest key among equals).
fn hunter_acts(
    mut commands: Commands,
    (now, wind, weapons): (Res<StepNow>, Res<WindNow>, Res<ProjectileKinds>),
    (mut keys, mut game, mut heard): (ResMut<Keys>, ResMut<Game>, ResMut<Heard>),
    mut animals: Query<(&Key, &Kind, &Body)>,
) {
    let step = now.0;
    let hunter = hunter_at(step);
    if step.is_multiple_of(30) {
        heard.0.send(engine_behavior::sense::Noise {
            pos: hunter,
            loudness: FOOTSTEP_LOUDNESS,
            source: Key(HUNTER),
        });
    }
    let Some(weapon) = SHOTS.iter().position(|&shot| shot == step) else {
        return;
    };
    let game = &mut *game;
    let muzzle = Vec3::from_plane(hunter, if crouched(step) { 80.0 } else { 140.0 });
    let mut marks: Vec<(Key, Vec3)> = Vec::new();
    animals.for_each(|(&key, &kind, body)| {
        let own = &game.kinds[kind.0 as usize];
        let mark = ground(body.0.pos, body.0.size) + Vec3::new(0.0, 0.0, own.aim_height);
        marks.push((key, mark));
    });
    marks.sort_by_key(|m| m.0);
    let mut quarry: Option<(f64, Vec3)> = None;
    for (_, mark) in marks {
        let distance = (mark - muzzle).length();
        if quarry.is_none_or(|(nearest, _)| distance < nearest) {
            quarry = Some((distance, mark));
        }
    }
    if let Some((distance, mut aim)) = quarry {
        let flight = distance / SPEEDS[weapon];
        aim.z += 0.5 * 981.0 * flight * flight;
        let along = (aim - muzzle).normalized_or_zero();
        let (right, up) = aim_axes(along);
        let spread = &game.spreads[weapon];
        for pellet in 0..spread.pellets() {
            let direction = spread.direction(along, right, up, weapon as u32, pellet, SEED);
            let key = launch(
                &mut commands,
                &mut keys,
                &weapons,
                weapon as u16,
                muzzle,
                direction * SPEEDS[weapon],
                wind.0.velocity,
            );
            game.ids.insert(key, game.next_shot);
            game.next_shot += 1;
        }
        heard.0.send(engine_behavior::sense::Noise {
            pos: hunter,
            loudness: SHOT_LOUDNESS,
            source: Key(HUNTER),
        });
    }
}

fn hunt(config: WorldConfig) -> (World, Phases) {
    let (table, game_kinds) = kinds();
    let mut rng = Pcg32::new(SEED, 14);
    let solids = scenery(&mut rng);
    let mut world = World::with_config(config).expect("config");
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
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::new(0, 0), IVec2::new(WIDTH, HEIGHT)),
        100,
    )));
    world.insert_resource(Staggers {
        look: LOOK,
        sniff: SNIFF,
    });
    world.insert_resource(Heard::default());
    world.insert_resource(Calls::default());
    world.insert_resource(ProjectileKinds(WEAPONS.to_vec()));
    world.insert_resource(HurtShapes(
        game_kinds.iter().map(|k| k.shape.clone()).collect(),
    ));
    world.insert_resource(CardForward(Vec2::new(0.0, 1.0)));
    world.insert_resource(CardGrid(ActorGrid::new(
        Aabb::new(IVec2::new(0, 0), IVec2::new(WIDTH, HEIGHT)),
        100,
    )));
    world.insert_resource(ShotLimits {
        linger_steps: 0,
        max_flight: 3.0,
    });
    world.insert_resource(Trees(vec![hunt_tree(), hunt_tree(), hunt_tree()]));
    let tree = hunt_tree();
    let mut showing = Showing::default();
    let mut lead_doe = Key(HUNTER);
    let mut next = 0u32;
    for (k, kind) in game_kinds.iter().enumerate() {
        let mut placed = 0;
        while placed < kind.count {
            let pos =
                kind.home + IVec2::new(range(&mut rng, -150, 150), range(&mut rng, -150, 150));
            let angle = rng.range_f64(0.0, 2.0 * PI);
            let actor = Actor::new(pos, kind.body, kind.layer, WALK);
            if solids.collides(&actor.aabb(), WALK) {
                continue;
            }
            let car = Vehicle::new(Vec2::new(cos(angle), sin(angle)), kind.max_force, kind.walk);
            let key = Key(next);
            next += 1;
            let e = world.spawn((
                key,
                Kind(k as u16),
                Body(actor),
                Velocity(Vec2::ZERO),
                Moved {
                    before: pos,
                    hit_x: None,
                    hit_y: None,
                },
                Steering(car),
                Wandering(Wander::new()),
                Aware::default(),
                AlertBefore::default(),
                Drive::default(),
                Brain(tree.brain()),
                Intent::<Act>(None),
            ));
            world.insert(e, Wounds::default());
            world.insert(
                e,
                Hurtbox {
                    card: HurtCard::world_box(ground(pos, kind.body), ground(pos, kind.body), 0.0),
                    shape: k as u16,
                    layer: kind.layer,
                    pose: None,
                    half_depth: kind.half_depth,
                },
            );
            if k == DEER && placed == 0 {
                lead_doe = key;
            }
            showing.0.record(
                key,
                Shown {
                    boid: Boid::of(place(&actor), &car),
                    alarmed: false,
                },
            );
            placed += 1;
        }
    }
    showing.0.flip();
    world.insert_resource(showing);
    world.spawn((
        Key(HUNTER),
        Hunter,
        Body(standing_at(hunter_at(0))),
        Sensed {
            stature: hunter_stature(0),
            scent: hunter_scent(0),
            movement: 1.0,
            posture: 1.0,
            visible: 1.0,
        },
    ));
    world.insert_resource(Scenery(solids));
    world.insert_resource(table);
    world.insert_resource(Game {
        kinds: game_kinds,
        spreads: spreads(),
        lead_doe,
        next_shot: 0,
        ids: BTreeMap::new(),
        log: Vec::new(),
    });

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
    phases.add(Phase::Physics, cards.after("move_bodies"));
    phases.add(Phase::Physics, fly_shots.after("cards"));
    phases.add(Phase::Physics, struck.after("fly_shots"));
    phases.add(Phase::Physics, spent_shots.after("struck"));
    phases.add(Phase::Physics, hunter_acts.after("spent_shots"));
    phases.add(Phase::PostPhysics, show);
    phases.add(Phase::PostPhysics, flip.after("show"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// The plain replay's `StateHash for Hunt`, read by key.
fn hash(world: &mut World) -> u64 {
    let mut hasher = StateHasher::new();
    let mut animals: Vec<Key> = Vec::new();
    QueryState::<&Key, With<Brain>>::new(world).for_each(world, |&key| animals.push(key));
    animals.sort();
    let keys = world.resource::<Keys>().unwrap().clone();
    (animals.len() as u64).hash_state(&mut hasher);
    for key in &animals {
        let e = keys.entity(*key).expect("filed");
        key.hash_state(&mut hasher);
        (world.get::<Kind>(e).unwrap().0 as u8).hash_state(&mut hasher);
        world.get::<Body>(e).unwrap().0.hash_state(&mut hasher);
        world
            .get::<Moved>(e)
            .unwrap()
            .before
            .hash_state(&mut hasher);
        world.get::<Steering>(e).unwrap().hash_state(&mut hasher);
        world.get::<Wandering>(e).unwrap().hash_state(&mut hasher);
        world.get::<Aware>(e).unwrap().hash_state(&mut hasher);
        world.get::<Brain>(e).unwrap().hash_state(&mut hasher);
        let code: u8 = match world.get::<Intent<Act>>(e).unwrap().0 {
            None => 0,
            Some(Act::Flee) => 1,
            Some(Act::Watch) => 2,
            Some(Act::Graze) => 3,
        };
        code.hash_state(&mut hasher);
        world.get::<Wounds>(e).unwrap().0.hash_state(&mut hasher);
    }
    let mut shots: Vec<(Key, Shot)> = Vec::new();
    QueryState::<(&Key, &Shot)>::new(world)
        .for_each(world, |(&key, shot)| shots.push((key, shot.clone())));
    shots.sort_by_key(|s| s.0);
    let game = world.resource::<Game>().unwrap();
    (shots.len() as u64).hash_state(&mut hasher);
    for (key, shot) in &shots {
        game.ids[key].hash_state(&mut hasher);
        (shot.kind as u8).hash_state(&mut hasher);
        shot.flight.hash_state(&mut hasher);
    }
    game.lead_doe.hash_state(&mut hasher);
    world.resource::<Heard>().unwrap().hash_state(&mut hasher);
    // The plain replay's `GroupCalls<u8, u32>`: each group's last call, then no offers.
    let calls = &world.resource::<Calls>().unwrap().0;
    let last: Vec<(u8, u32)> = (0..3u16)
        .filter_map(|g| calls.last_call(g).map(|step| (g as u8, step)))
        .collect();
    (last.len() as u64).hash_state(&mut hasher);
    for (group, step) in &last {
        group.hash_state(&mut hasher);
        step.hash_state(&mut hasher);
    }
    0u64.hash_state(&mut hasher);
    world.resource::<Showing>().unwrap().hash_state(&mut hasher);
    (world.step() as u32).hash_state(&mut hasher);
    game.next_shot.hash_state(&mut hasher);
    game.log.hash_state(&mut hasher);
    hasher.finish()
}

fn run(config: WorldConfig) -> Vec<(u32, u64)> {
    let (mut world, mut phases) = hunt(config);
    let mut checkpoints = vec![(0, hash(&mut world))];
    for n in 1..=1_200u32 {
        phases.run_step(&mut world);
        if n.is_multiple_of(60) {
            checkpoints.push((n, hash(&mut world)));
        }
    }
    checkpoints
}

/// The plain replay's golden, copied from `engine/behavior/tests/hunt_replay.rs` (`GOLDEN`,
/// re-recorded 2026-11-13 when each flock began to call at most once in three seconds).
const GOLDEN: [u64; 21] = [
    0x0a277f9aa4fd59e6,
    0x22240911046f5e18,
    0xf2786dedb49272ec,
    0xd082f9a28c5ecc99,
    0xbb7bb2f1b4378193,
    0x0abc6348f7ee55b4,
    0x39055b18183ebe71,
    0x84aa597b62671f84,
    0x909cfc58840289f6,
    0x0b13e55905a30f33,
    0x4f2f292198ab0ce4,
    0x85c1a5c4a2d99e00,
    0x36329beb0d1fe453,
    0x0fba49d5ca5d7509,
    0x29a42ce03473a96f,
    0x568e46ab9df5bdb9,
    0xe357f48eaa1e9793,
    0x45114fee55403adc,
    0x9039b31d89a7710b,
    0xb3feee7980169f8c,
    0x5090a6a9d3380a9e,
];

#[test]
fn the_hunt_through_the_glue_matches_the_plain_replays_golden() {
    let got = run(WorldConfig::default());
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_hunt_through_the_glue_is_the_same_on_1_2_4_and_8_threads_with_the_flag_off_and_on() {
    for deterministic in [false, true] {
        for threads in [1, 2, 4, 8] {
            let got = run(WorldConfig {
                threads: Threads::Exactly(threads),
                deterministic,
                ..WorldConfig::default()
            });
            let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
            assert_eq!(
                hashes, GOLDEN,
                "{threads} threads, deterministic {deterministic}"
            );
        }
    }
}
