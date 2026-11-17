//! M13 step 14: the hunt replay. 30 turkeys and 6 geese in flocks and 12 deer in a herd behind
//! a lead doe graze a 2000 by 1500 field with trees, a hedge and a rail fence, under a wind that
//! holds and swings. A hunter walks a scripted loop and fires a musket, a fowling piece and a
//! bow. 1,200 steps, hashed every 60. One unit is about a centimetre.
//!
//! Each animal, every step:
//! - **sees** the hunter in zones, staggered, past the scenery by three rays (M13-Q2, Q3, Q12);
//! - **smells** him inside the cone the wind carries downwind of him (M13-Q1);
//! - **hears** his footsteps and shots and the other animals' alarm calls (M13-Q5), of which
//!   each flock gives at most one in three seconds (`DECISIONS.md` 2026-11-13);
//! - keeps an **awareness** meter and a memory of where he was last sensed (M13-Q4);
//! - catches **alarm** by sight from neighbours that became alarmed in the last second
//!   (M13-Q10; fresh alarms only, `DECISIONS.md` 2026-11-12);
//! - picks graze, watch or flee with an M11 tree;
//! - **steers** through the priority budget: avoid, separate, flee, flock or follow the lead
//!   doe, then wander (M13-Q6 to Q9);
//! - and is moved by M8, as an actor that solids stop.
//!
//! The shots are M9 projectiles: they fly their arcs in the same wind, are stopped by the
//! ground and the trees, and hit the animals' hurt cards. An animal that is hit is wounded and
//! takes fright.
//!
//! Noises and what each animal shows the others are double buffered (M13-Q11), so the order
//! the animals are visited in must not change a single hash, and a test here checks that.
//!
//! The same constant is checked natively and as WebAssembly. Today's shared golden stays until
//! the two builds first differ; then each target gets its own (CLAUDE.md rule 5).
//!
//! Not run yet; its golden is not recorded.

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, Eye, GroupCalls, HearingSettings, Noise,
    NoiseQueue, ScentSettings, SightRays, SightSettings, SightZone, Snapshot, Stagger, Stature,
    Target, visible_fraction,
};
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, STARLING_NEIGHBORS, Swerve, Vehicle, Wander,
    WanderSettings, avoid_collisions, flee, flock, follow_leader, match_velocity, wander,
};
use engine_behavior::{
    BrainState, Context, Curve, Dice, Tree, action, condition, option, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::math::{cos, sin};
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_physics::{
    Aabb, Actor, ActorGrid, HeightSpan, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileHit,
    ProjectileKind, SolidBox, SolidRef, Solids, Spread, Struck, TileMap, WindSettings, Zone,
    aim_axes,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;
const WIDTH: i32 = 2000;
const HEIGHT: i32 = 1500;
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -981.0);

/// Solid layers: what stops feet, what stops shots and what stops sight.
const WALK: u32 = 1 << 0;
const SHOT: u32 = 1 << 1;
const SIGHT: u32 = 1 << 2;
/// Sight rays against the sight layer, of the default thickness.
const RAYS: SightRays = SightRays::new(SIGHT);

/// The hunter's key as a source of sights, smells and noises: no animal has it.
const HUNTER: u32 = u32::MAX;
/// The steps the hunter fires on: the musket, then the fowling piece, then the bow.
const SHOTS: [u32; 3] = [300, 700, 1000];
const SHOT_LOUDNESS: f64 = 6.25e6;
const FOOTSTEP_LOUDNESS: f64 = 9.0e4;
/// Sight is checked every fourth step and scent every sixth, each animal on its own steps.
const LOOK: Stagger = Stagger {
    every: 4,
    seed: SEED,
};
const SNIFF: Stagger = Stagger {
    every: 6,
    seed: SEED + 1,
};

/// The day's wind: it blows from where the hunter starts toward the deer, give or take, holds
/// 5 to 15 seconds and swings over 2.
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
    /// Its layer, on the actor grid and as a target for shots.
    layer: u32,
    count: usize,
    /// Where the group starts.
    home: IVec2,
    /// Its box on the plane.
    body: IVec2,
    /// How high its eye is, and how it stands for another's rays.
    eye_height: f64,
    stature: Stature,
    walk: f64,
    run: f64,
    max_force: f64,
    /// Whether the group follows a lead animal (a herd) or flocks.
    herd: bool,
    sight: SightSettings,
    nose: ScentSettings,
    ears: HearingSettings,
    awareness: AwarenessSettings,
    alarm: AlarmSettings,
    flock: FlockSettings,
    wander: WanderSettings,
    /// Its hit zones, where the hunter aims on it, and half its card's thickness.
    shape: HurtShape,
    aim_height: f64,
    half_depth: f64,
}

fn sight(scale: f64, main_half_angle: f64) -> SightSettings {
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

fn kinds() -> [Kind; 3] {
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
    [
        Kind {
            layer: 1 << 0,
            count: 30,
            home: IVec2::new(600, 500),
            body: IVec2::new(30, 30),
            eye_height: 50.0,
            stature: Stature {
                base: 0.0,
                height: 60.0,
            },
            walk: 60.0,
            run: 300.0,
            max_force: 600.0,
            herd: false,
            sight: sight(1.0, PI / 3.0),
            nose: nose(0.2),
            ears: ears(1.0),
            awareness: awareness(),
            alarm: AlarmSettings {
                call_loudness: 2.5e5,
                contagion: 1.5,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            flock: flock(1000.0, 0.5, 0.1, 45.0),
            wander: wander(60.0),
            shape: HurtShape::new(vec![
                zone("body", (-15.0, 10.0), (15.0, 45.0), 0),
                zone("head", (8.0, 40.0), (20.0, 60.0), 1),
            ]),
            aim_height: 28.0,
            half_depth: 6.0,
        },
        Kind {
            layer: 1 << 1,
            count: 12,
            home: IVec2::new(1300, 400),
            body: IVec2::new(60, 60),
            eye_height: 100.0,
            stature: Stature {
                base: 0.0,
                height: 140.0,
            },
            walk: 80.0,
            run: 500.0,
            max_force: 900.0,
            herd: true,
            sight: sight(1.2, 5.0 * PI / 12.0),
            // Deer have the keenest noses.
            nose: nose(0.8),
            ears: ears(0.5),
            awareness: awareness(),
            // Deer don't call; they watch each other.
            alarm: AlarmSettings {
                call_loudness: 0.0,
                contagion: 2.0,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            // A herd uses separation only; the lead doe gives the rest.
            flock: flock(2000.0, 0.0, 0.0, 90.0),
            wander: wander(80.0),
            shape: HurtShape::new(vec![
                zone("body", (-30.0, 50.0), (30.0, 110.0), 0),
                zone("head", (25.0, 100.0), (45.0, 140.0), 1),
            ]),
            aim_height: 80.0,
            half_depth: 10.0,
        },
        Kind {
            layer: 1 << 2,
            count: 6,
            home: IVec2::new(400, 1200),
            body: IVec2::new(30, 30),
            eye_height: 45.0,
            stature: Stature {
                base: 0.0,
                height: 55.0,
            },
            walk: 50.0,
            run: 250.0,
            max_force: 500.0,
            herd: false,
            sight: sight(1.0, PI / 3.0),
            nose: nose(0.2),
            ears: ears(1.0),
            awareness: awareness(),
            alarm: AlarmSettings {
                call_loudness: 1.0e6,
                contagion: 1.0,
                spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
                call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
            },
            flock: flock(1000.0, 0.5, 0.1, 45.0),
            wander: wander(50.0),
            shape: HurtShape::new(vec![
                zone("body", (-15.0, 5.0), (15.0, 35.0), 0),
                zone("head", (8.0, 30.0), (18.0, 55.0), 1),
            ]),
            aim_height: 20.0,
            half_depth: 6.0,
        },
    ]
}

const HERD: LeaderSettings = LeaderSettings {
    behind: 80.0,
    slowing_distance: 150.0,
    clear_ahead: 200.0,
    clear_half_width: 50.0,
    gain: 1.0,
    swerve: Swerve::Full,
};

/// The musket's ball, the fowling piece's pellet and the bow's arrow, which the wind moves and
/// which passes through one animal.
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
/// Muzzle speeds, in units a second.
const SPEEDS: [f64; 3] = [30_000.0, 25_000.0, 5_000.0];
/// How many projectiles the three shots launch in all: a ball, twelve pellets and an arrow.
const LAUNCHED: u32 = 14;

fn spreads() -> [Spread; 3] {
    [
        Spread::disc(1, 0.5, 0.006),
        Spread::disc(12, 0.7, 0.03).with_centre_pellet(),
        Spread::disc(1, 0.5, 0.004),
    ]
}

#[derive(Clone, Debug)]
struct Animal {
    kind: u8,
    actor: Actor,
    /// Where the actor was when the step began, for its hurt card.
    before: IVec2,
    car: Vehicle,
    wander: Wander,
    meter: Awareness<u32>,
    brain: BrainState,
    intent: Option<Act>,
    wounds: u32,
}

/// A component of the test's ECS world (`DECISIONS.md`, "ECS Phase 6, the engine port"). The
/// engine's own types stay free of the ECS; a game wraps them (`DECISIONS.md`, "Track G resumes
/// after the ECS merge").
impl Component for Animal {}

impl StateHash for Animal {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.kind.hash_state(hasher);
        self.actor.hash_state(hasher);
        self.before.hash_state(hasher);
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
        self.wounds.hash_state(hasher);
    }
}

/// An actor's place on the plane: the middle of its box, with the part of a unit it has yet
/// to move.
fn place(actor: &Actor) -> Vec2 {
    actor.pos.as_vec2() + actor.remainder + actor.size.as_vec2() * 0.5
}

/// The middle of an actor's box on the ground, for its hurt card.
fn ground(pos: IVec2, size: IVec2) -> Vec3 {
    Vec3::from_plane(pos.as_vec2() + size.as_vec2() * 0.5, 0.0)
}

#[derive(Clone, Debug)]
struct Shot {
    id: u32,
    weapon: u8,
    projectile: Projectile<u32>,
}

impl Component for Shot {}

impl StateHash for Shot {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.id.hash_state(hasher);
        self.weapon.hash_state(hasher);
        self.projectile.hash_state(hasher);
    }
}

/// One hit, as the log keeps it.
#[derive(Clone, Copy, Debug)]
struct Logged {
    shot: u32,
    /// An animal's key, or a code for the solid.
    code: u32,
    zone: u32,
    point: Vec3,
    time: f64,
    stopped: bool,
}

/// Codes at or above this are solids; keys below it are animals.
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

/// What an animal shows the others, read a step later.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    boid: Boid,
    /// Whether it is spreading alarm: freshly alarmed, by its kind's `spread_steps`.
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
    spreads: [Spread; 3],
    solids: Solids,
    world: World,
    /// Every animal, in spawn order.
    order: Vec<Entity>,
    /// Every shot in flight, in launch order.
    shots: Vec<Entity>,
    /// The deer the herd follows.
    lead_doe: u32,
    noises: NoiseQueue<u32>,
    /// Alarm calls, at most one per group in its gap. A group is a kind: each kind in the hunt
    /// is one flock or herd.
    group_calls: GroupCalls<u8, u32>,
    shown: Snapshot<u32, Shown>,
    step: u32,
    next_shot: u32,
    log: Vec<Logged>,
    /// Counts for the tests below. Not part of the state.
    calls: u32,
    /// Each call sent: the step and the group.
    call_log: Vec<(u32, u8)>,
    smells: u32,
    hidden: u32,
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
        (self.shots.len() as u64).hash_state(hasher);
        for &e in &self.shots {
            self.world.get::<Shot>(e).expect("alive").hash_state(hasher);
        }
        self.lead_doe.hash_state(hasher);
        self.noises.hash_state(hasher);
        self.group_calls.hash_state(hasher);
        self.shown.hash_state(hasher);
        self.step.hash_state(hasher);
        self.next_shot.hash_state(hasher);
        self.log.hash_state(hasher);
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

/// Whether the hunter is crouched on `step`: from step 400 to 700.
fn crouched(step: u32) -> bool {
    (400..700).contains(&step)
}

/// How the hunter looks to an animal on `step`.
fn hunter_target(step: u32) -> Target {
    Target {
        pos: hunter_at(step),
        movement: 1.0,
        posture: if crouched(step) { 0.5 } else { 1.0 },
        visible: 1.0,
    }
}

/// How tall the hunter stands on `step`.
fn hunter_stature(step: u32) -> Stature {
    Stature {
        base: 0.0,
        height: if crouched(step) { 90.0 } else { 170.0 },
    }
}

/// The game's scent factor for the hunter: for three seconds after a shot he reeks of powder.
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
    // The ground: a slab under height 0 that only shots meet.
    let mut boxes = vec![SolidBox {
        aabb: Aabb::new(IVec2::new(-20_000, -20_000), IVec2::new(42_000, 42_000)),
        layer: SHOT,
        height: Some(HeightSpan::new(-50, 0)),
    }];
    // A hedge between where the hunter starts and the deer: it hides him, and stops neither
    // feet nor shots. It is taller than he is.
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(1_460, 200), IVec2::new(20, 700)),
        layer: SIGHT,
        height: Some(HeightSpan::new(0, 200)),
    });
    // A rail fence: it stops feet and nothing else.
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(700, 900), IVec2::new(500, 10)),
        layer: WALK,
        height: Some(HeightSpan::new(0, 110)),
    });
    // Eight tree trunks, which stop everything at every height.
    for _ in 0..8 {
        let pos = IVec2::new(range(rng, 100, 1_900), range(rng, 100, 1_400));
        boxes.push(SolidBox {
            aabb: Aabb::new(pos, IVec2::new(30, 30)),
            layer: WALK | SHOT | SIGHT,
            height: None,
        });
    }
    // The field's edge stops feet: an empty tile map whose outside is solid.
    let mut edge = TileMap::new(IVec2::new(0, 0), IVec2::new(100, 100), 20, 15, WALK);
    edge.outside_solid = true;
    Solids::new(boxes, Some(edge), 400)
}

fn hunt() -> Hunt {
    let tree = hunt_tree();
    let kinds = kinds();
    let mut rng = Pcg32::new(SEED, 14);
    let solids = scenery(&mut rng);
    let mut world = World::new();
    let mut order: Vec<Entity> = Vec::new();
    let mut lead_doe = HUNTER;
    let mut shown = Snapshot::new();
    for (k, kind) in kinds.iter().enumerate() {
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
            let entity = world.spawn((Animal {
                kind: k as u8,
                actor,
                before: pos,
                car,
                wander: Wander::new(),
                meter: Awareness::new(),
                brain: tree.brain(),
                intent: None,
                wounds: 0,
            },));
            if k == DEER && placed == 0 {
                lead_doe = entity.index();
            }
            // What everyone shows before the first step.
            shown.record(
                entity.index(),
                Shown {
                    boid: Boid::of(place(&actor), &car),
                    alarmed: false,
                },
            );
            order.push(entity);
            placed += 1;
        }
    }
    shown.flip();
    Hunt {
        tree,
        kinds,
        spreads: spreads(),
        solids,
        world,
        order,
        shots: Vec::new(),
        lead_doe,
        noises: NoiseQueue::new(),
        group_calls: GroupCalls::new(),
        shown,
        step: 0,
        next_shot: 0,
        log: Vec::new(),
        calls: 0,
        call_log: Vec::new(),
        smells: 0,
        hidden: 0,
    }
}

/// One animal's senses, brain and steering for a step. It reads the others, and the noises,
/// only as they were at the end of the step before.
fn animal_step(h: &mut Hunt, grid: &ActorGrid<u32>, e: Entity, wind: Vec2) {
    let step = h.step;
    let target = hunter_target(step);
    let me = e.index();
    let a = h.world.get_mut::<Animal>(e).expect("alive");
    let kind = &h.kinds[a.kind as usize];
    let pos = place(&a.actor);
    a.before = a.actor.pos;
    let before = a.meter.alert(&kind.awareness);
    let eye = Eye {
        pos,
        facing: a.car.heading,
    };
    let eye_point = Vec3::from_plane(pos, kind.eye_height);

    // Sight of the hunter, on this animal's steps, past the scenery.
    if LOOK.due(me, step) {
        let seen = kind.sight.see_among(
            &eye,
            kind.eye_height,
            &target,
            &hunter_stature(step),
            &h.solids,
            &RAYS,
        );
        match seen {
            Some(sighting) => a.meter.see(
                HUNTER,
                target.pos,
                &sighting,
                LOOK.elapsed(DT),
                step,
                &kind.awareness,
            ),
            // In a zone, but the scenery hides him.
            None if kind.sight.see(&eye, &target).is_some() => h.hidden += 1,
            None => {}
        }
    }
    // Scent of the hunter, carried on the wind.
    if SNIFF.due(me, step)
        && let Some(smell) = kind.nose.smell(pos, target.pos, hunter_scent(step), wind)
    {
        a.meter
            .smell(HUNTER, &smell, SNIFF.elapsed(DT), step, &kind.awareness);
        h.smells += 1;
    }
    // Hearing: last step's footsteps, shots and calls.
    for heard in kind.ears.hear(pos, Some(me), h.noises.iter()) {
        a.meter.hear(&heard, step, &kind.awareness);
    }
    // Neighbours of its own kind, as they were shown.
    let near = kind.flock.nearest(grid, kind.layer, me, pos, |key| {
        h.shown.get(key).map(|shown| shown.boid)
    });
    // Alarm caught by sight from alarmed neighbours, as far as the scenery lets them be seen.
    for n in &near {
        if h.shown.get(n.key).is_some_and(|shown| shown.alarmed) {
            let visible = visible_fraction(&h.solids, &RAYS, eye_point, n.boid.pos, &kind.stature);
            let rate = kind
                .alarm
                .catch(&kind.sight, &eye, n.boid.pos, kind.body.x as f64, visible);
            a.meter.sense(rate * DT, step);
        }
    }
    a.meter.settle(DT, step, &kind.awareness);
    let after = a.meter.alert(&kind.awareness);
    let spreading = kind.alarm.spreads(&a.meter, step);
    // The call is offered for the animal's flock, which gives at most one in its gap.
    if let Some(call) = kind.alarm.call(before, after, pos, me) {
        h.group_calls.offer(a.kind, call, step, &kind.alarm);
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
    let flocking = flock(pos, &a.car, &near, &kind.flock);
    let mut budget = a.car.budget(DT);
    budget.add(avoid_collisions(
        pos,
        &a.car,
        &near,
        kind.body.x as f64,
        1.0,
        Swerve::Full,
    ));
    budget.add(flocking.separation);
    // Flee from where the hunter was last sensed; failing that, from the latest thing sensed.
    if a.intent == Some(Act::Flee)
        && let Some(threat) = a.meter.memory(HUNTER).or(a.meter.latest())
    {
        budget.add(flee(pos, &a.car, threat.pos));
    }
    let leader = if kind.herd && me != h.lead_doe {
        h.shown.get(h.lead_doe).map(|shown| shown.boid)
    } else {
        None
    };
    match leader {
        Some(doe) => {
            budget.add(follow_leader(pos, &a.car, &doe, &HERD));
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
    // The game moves the actor by the vehicle's velocity, through M8: solids stop it.
    let velocity = a.car.steer(budget.total(), DT);
    a.actor.move_x(velocity.x * DT, &h.solids);
    a.actor.move_y(velocity.y * DT, &h.solids);

    h.shown.record(
        me,
        Shown {
            boid: Boid::of(place(&a.actor), &a.car),
            alarmed: spreading,
        },
    );
}

/// The hunter fires weapon `weapon` at the animal nearest to him.
fn fire(h: &mut Hunt, weapon: usize, wind: Vec2) {
    let hunter = hunter_at(h.step);
    let muzzle = Vec3::from_plane(hunter, if crouched(h.step) { 80.0 } else { 140.0 });
    // The nearest animal, in spawn order among equals.
    let mut quarry: Option<(f64, Vec3)> = None;
    for &e in &h.order {
        let a = h.world.get::<Animal>(e).expect("alive");
        let kind = &h.kinds[a.kind as usize];
        let mark = ground(a.actor.pos, a.actor.size) + Vec3::new(0.0, 0.0, kind.aim_height);
        let distance = (mark - muzzle).length();
        if quarry.is_none_or(|(nearest, _)| distance < nearest) {
            quarry = Some((distance, mark));
        }
    }
    let Some((distance, mut aim)) = quarry else {
        return;
    };
    // Aim above the mark by the drop over the flight, as an archer does.
    let flight = distance / SPEEDS[weapon];
    aim.z += 0.5 * 981.0 * flight * flight;
    let along = (aim - muzzle).normalized_or_zero();
    let (right, up) = aim_axes(along);
    let spread = &h.spreads[weapon];
    for pellet in 0..spread.pellets() {
        let direction = spread.direction(along, right, up, weapon as u32, pellet, SEED);
        let projectile =
            Projectile::launch(&WEAPONS[weapon], muzzle, direction * SPEEDS[weapon], wind);
        let id = h.next_shot;
        h.next_shot += 1;
        h.shots.push(h.world.spawn((Shot {
            id,
            weapon: weapon as u8,
            projectile,
        },)));
    }
    h.noises.send(Noise {
        pos: hunter,
        loudness: SHOT_LOUDNESS,
        source: HUNTER,
    });
}

/// One step, visiting the animals in `order`.
fn step(h: &mut Hunt, order: &[Entity]) {
    let step = h.step;
    let wind = WEATHER.vector(step, SEED);
    let hunter = hunter_at(step);

    // 1. The step's actor grid: everyone is where they were shown to be.
    let mut grid: ActorGrid<u32> =
        ActorGrid::new(Aabb::new(IVec2::new(0, 0), IVec2::new(WIDTH, HEIGHT)), 100);
    for &e in order {
        let a = h.world.get::<Animal>(e).expect("alive");
        grid.insert(e.index(), a.actor.aabb(), a.actor.layer);
    }

    // 2. Every animal senses, decides, steers and moves.
    for &e in order {
        animal_step(h, &grid, e, wind);
    }

    // The step's alarm calls: one from each flock that may call, from the smallest key among
    // its newly alarmed. They are heard on the next step.
    for call in h.group_calls.take(step) {
        let group = h
            .order
            .iter()
            .find(|e| e.index() == call.source)
            .and_then(|&e| h.world.get::<Animal>(e))
            .map_or(u8::MAX, |a| a.kind);
        h.noises.send(call);
        h.calls += 1;
        h.call_log.push((step, group));
    }

    // 3. Each animal's hurt card for this step. Cards face the hunter's view, which looks
    // toward the middle of the field.
    let view = (Vec2::new(WIDTH as f64 / 2.0, HEIGHT as f64 / 2.0) - hunter).normalized_or_zero();
    let forward = if view == Vec2::ZERO {
        Vec2::new(0.0, 1.0)
    } else {
        view
    };
    let cards: Vec<(u32, usize, HurtCard)> = h
        .order
        .iter()
        .map(|&e| {
            let a = h.world.get::<Animal>(e).expect("alive");
            let kind = &h.kinds[a.kind as usize];
            let card = HurtCard::facing(
                ground(a.actor.pos, a.actor.size),
                ground(a.before, a.actor.size),
                forward,
                kind.half_depth,
            );
            (e.index(), a.kind as usize, card)
        })
        .collect();
    let kinds = &h.kinds;
    let targets = || {
        cards.iter().map(|&(key, k, card)| HurtTarget {
            key,
            layer: kinds[k].layer,
            card,
            shape: &kinds[k].shape,
            pose: None,
        })
    };

    // 4. Every shot in flight moves in the same wind, and reports what it hit.
    let mut hits: Vec<ProjectileHit<u32>> = Vec::new();
    for &e in &h.shots {
        let shot = h.world.get_mut::<Shot>(e).expect("alive");
        let weapon = &WEAPONS[shot.weapon as usize];
        hits.extend(
            shot.projectile
                .step(shot.id, weapon, DT, wind, &h.solids, targets()),
        );
    }

    // 5. Hits are logged; a hit animal is wounded and takes fright.
    for hit in hits {
        let (code, zone) = match hit.what {
            Struck::Target { key, zone } => (key, zone),
            Struck::Solid(solid) => (solid_code(solid), 0),
        };
        h.log.push(Logged {
            shot: hit.projectile,
            code,
            zone,
            point: hit.point,
            time: hit.time,
            stopped: hit.stopped,
        });
        if let Struck::Target { key, .. } = hit.what
            && let Some(&e) = h.order.iter().find(|e| e.index() == key)
        {
            let a = h.world.get_mut::<Animal>(e).expect("alive");
            a.wounds += 1;
            a.meter.sense(1.0, step);
        }
    }

    // 6. Shots that stopped, or have flown three seconds, are removed.
    let mut flying = Vec::new();
    for &e in &h.shots {
        let shot = h.world.get::<Shot>(e).expect("alive");
        if shot.projectile.stopped || shot.projectile.time > 3.0 {
            h.world.despawn(e);
        } else {
            flying.push(e);
        }
    }
    h.shots = flying;

    // 7. The hunter's own doings: a footstep every half second, and the shots.
    if step.is_multiple_of(30) {
        h.noises.send(Noise {
            pos: hunter,
            loudness: FOOTSTEP_LOUDNESS,
            source: HUNTER,
        });
    }
    if let Some(weapon) = SHOTS.iter().position(|&shot| shot == step) {
        fire(h, weapon, wind);
    }

    h.noises.flip();
    h.shown.flip();
    h.step += 1;
}

/// Runs the hunt, visiting the animals in spawn order or in reverse.
fn run(reversed: bool) -> (Vec<(u32, u64)>, Hunt) {
    let mut h = hunt();
    let mut order = h.order.clone();
    if reversed {
        order.reverse();
    }
    let mut checkpoints = vec![(0, state_hash(&h))];
    for n in 1..=1_200u32 {
        step(&mut h, &order);
        if n.is_multiple_of(60) {
            checkpoints.push((n, state_hash(&h)));
        }
    }
    (checkpoints, h)
}

// GOLDEN: re-recorded natively 2026-11-13 when each flock began to call at most once in three
// seconds (DECISIONS.md, 2026-11-13, "Track G, M13's choices revisited in its demo, and three
// choices built Nov 12", item 3); the wasm build reaches the same values.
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
fn the_hunt_replay_matches_its_golden_hashes() {
    let (got, _) = run(false);
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_hunt_replay_is_the_same_every_run() {
    assert_eq!(run(false).0, run(false).0);
}

#[test]
fn the_hunt_replay_is_the_same_in_any_update_order() {
    // Double buffering (M13-Q11 A): visiting the animals backwards changes nothing.
    assert_eq!(run(true).0, run(false).0);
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
    let _ = GOOSE;
}

#[test]
fn each_flock_calls_at_most_once_in_its_gap_and_deer_never_call() {
    let (_, h) = run(false);
    assert_eq!(h.call_log.len() as u32, h.calls);
    for (i, &(step, group)) in h.call_log.iter().enumerate() {
        assert!(
            group as usize == TURKEY || group as usize == GOOSE,
            "step {step}: group {group}"
        );
        let gap = h.kinds[group as usize].alarm.call_gap_steps;
        for &(earlier, other) in &h.call_log[..i] {
            assert!(
                other != group || step - earlier >= gap,
                "group {group} called on steps {earlier} and {step}"
            );
        }
    }
    // The musket shot alarms both flocks: one call from each.
    let at_shot: Vec<u8> = h
        .call_log
        .iter()
        .filter(|&&(step, _)| (300..=305).contains(&step))
        .map(|&(_, group)| group)
        .collect();
    assert_eq!(at_shot, [TURKEY as u8, GOOSE as u8]);
}

#[test]
fn the_hunter_is_smelt_downwind_and_hidden_by_the_hedge() {
    let (_, h) = run(false);
    // The wind starts by blowing from the hunter toward the deer, whose reach in the lightest
    // wind of the day is 630 units, more than the 530 between them.
    assert!(h.smells > 0, "nobody ever smelt the hunter");
    // And the hedge stands between them: an animal with the hunter in a sight zone had every
    // ray to him blocked at least once.
    assert!(h.hidden > 0, "the scenery never hid the hunter");
}

#[test]
fn every_shot_flies_and_ends_somewhere() {
    let (_, h) = run(false);
    assert_eq!(h.next_shot, LAUNCHED);
    // The last shot is 200 steps before the end, and none flies longer than 3 seconds.
    assert!(
        h.shots.is_empty(),
        "{} shots still in flight",
        h.shots.len()
    );
    // Every one met the ground, a tree or an animal.
    assert!(!h.log.is_empty(), "no shot hit anything");
    for hit in &h.log {
        assert!(hit.shot < LAUNCHED, "{hit:?}");
        // Hits are on or above the ground, within three seconds of the launch.
        assert!(hit.point.z > -1.0e-6, "{hit:?}");
        assert!(hit.time >= 0.0 && hit.time <= 3.0 + DT, "{hit:?}");
        // Only an animal is passed through, and only by the arrow.
        if !hit.stopped {
            assert!(
                hit.code < SOLID_CODES && hit.shot == LAUNCHED - 1,
                "{hit:?}"
            );
        }
    }
    // Every wound is in the log.
    let wounds: u32 = h
        .order
        .iter()
        .map(|&e| h.world.get::<Animal>(e).expect("alive").wounds)
        .sum();
    let struck = h.log.iter().filter(|hit| hit.code < SOLID_CODES).count() as u32;
    assert_eq!(wounds, struck);
}

#[test]
fn nobody_leaves_the_field_walks_into_a_solid_or_outruns_its_kind() {
    let mut h = hunt();
    let order = h.order.clone();
    for n in 0..1_200 {
        step(&mut h, &order);
        for &e in &h.order {
            let a = h.world.get::<Animal>(e).expect("alive");
            let kind = &h.kinds[a.kind as usize];
            let far = a.actor.pos + a.actor.size;
            assert!(
                a.actor.pos.x >= 0 && a.actor.pos.y >= 0 && far.x <= WIDTH && far.y <= HEIGHT,
                "step {n}: at {:?}",
                a.actor.pos
            );
            assert!(
                !h.solids.collides(&a.actor.aabb(), WALK),
                "step {n}: an animal is inside a solid"
            );
            assert!(a.car.speed() <= kind.run + 1e-9, "speed {}", a.car.speed());
            assert!((0.0..=1.0).contains(&a.meter.level()));
        }
    }
    let _ = DEER;
}
