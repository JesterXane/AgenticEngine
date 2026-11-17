//! Glue step 5: M9's projectile replay run through the glue (`docs/design/g-ecs-glue.md`,
//! section 8, "New replays through the glue"). The scenario of
//! `engine/physics/tests/projectile_replay.rs`: volleys from a musket, a fowling piece and a bow
//! at 12 deer and 20 turkeys wandering among trees, boulders and a fence, under a swinging view
//! and a changing wind, 600 steps, hashed every 60.
//!
//! Animals are `Key`, `Body`, `Velocity`, `Moved` and a `Hurtbox`, moved by `move_bodies`; their
//! cards are the glue's `cards`; shots are the glue's `Shot`s, launched by `launch`, flown by
//! `fly_shots` and removed by `spent_shots`. The wandering, the bounces, the fright, what a hit
//! does and when to fire stay the test's own systems, as a game's would.
//!
//! Shots and animals share one key space here, so a shot's key isn't its old id: the test keeps
//! a key-to-launch-number map for its log and hash, as the design says. Hits come sorted by shot
//! key, and keys are handed out in launch order, so they come in launch order as in the plain
//! replay.

use std::collections::BTreeMap;

use engine_core::animation::ClipId;
use engine_core::math;
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::message::MessageReader;
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    Body, CardForward, CardGrid, FixedDt, HurtShapes, Hurtbox, Key, Keys, Moved, ProjectileKinds,
    STEP_NOW, Scenery, Shot, ShotLimits, StepNow, Velocity, WindNow, cards, fly_shots, launch,
    move_bodies, spent_shots, step_now,
};
use engine_physics::{
    Aabb, Actor, ActorGrid, HeightSpan, HurtCard, HurtShape, ProjectileHit, ProjectileKind,
    SolidBox, SolidRef, Solids, Spread, Struck, TileMap, Wind, Zone, aim_axes,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALK: u32 = 1 << 0;
const SHOT: u32 = 1 << 1;
const DEER: u32 = 1 << 0;
const BIRDS: u32 = 1 << 1;

const DT: f64 = 1.0 / 60.0;
const SEED: u64 = 1621;
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -981.0);
const MUZZLE: Vec3 = Vec3::new(3000.0, 0.0, 150.0);
const GRAZE: ClipId = ClipId(2);
const WINDS: [Vec2; 3] = [
    Vec2::new(0.0, 0.0),
    Vec2::new(400.0, 0.0),
    Vec2::new(-250.0, 150.0),
];

const KINDS: [ProjectileKind; 3] = [
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.0,
        half: 0.9,
        pierce: 0,
        solid_mask: SHOT,
        target_mask: DEER | BIRDS,
    },
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.0,
        half: 0.15,
        pierce: 0,
        solid_mask: SHOT,
        target_mask: DEER | BIRDS,
    },
    ProjectileKind {
        gravity: GRAVITY,
        drag: 0.4,
        half: 1.5,
        pierce: 1,
        solid_mask: SHOT,
        target_mask: DEER | BIRDS,
    },
];
const SPEEDS: [f64; 3] = [30_000.0, 25_000.0, 5_000.0];

fn spreads() -> [Spread; 3] {
    [
        Spread::disc(1, 0.5, 0.006),
        Spread::disc(24, 0.7, 0.03).with_centre_pellet(),
        Spread::disc(1, 0.5, 0.004),
    ]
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

fn deer_shape() -> HurtShape {
    HurtShape::new(vec![
        zone("body", (-60.0, 60.0), (60.0, 140.0), 0),
        zone("head", (50.0, 130.0), (90.0, 180.0), 1),
    ])
    .with_frame(GRAZE, 3, 1, Vec2::new(50.0, 20.0), Vec2::new(90.0, 70.0))
}

fn turkey_shape() -> HurtShape {
    HurtShape::new(vec![
        zone("body", (-20.0, 10.0), (20.0, 50.0), 0),
        zone("head", (10.0, 45.0), (25.0, 70.0), 1),
    ])
}

/// The test's own part of an animal: the plain replay's `Animal` less its actor and start.
#[derive(Component, Clone, Copy, Debug)]
#[component(opaque)]
struct Animal {
    vel: Vec2,
    deer: bool,
    wounds: u32,
    alarm: u32,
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
    match solid {
        SolidRef::Box(id) => 10_000 + id.0,
        SolidRef::Tile { row, col } => 20_000 + row as u32 * 100 + col as u32,
        SolidRef::Line { line, segment } => 25_000 + line * 100 + segment,
        SolidRef::Outside => 30_000,
    }
}

/// The test's own state beside the world.
struct Hunt {
    rng: Pcg32,
    /// The plain replay's step count (it counts before stepping, so its first step is 1).
    step: u32,
    next_shot: u32,
    volleys: u32,
    log: Vec<Logged>,
    /// Each shot's launch number, by key.
    ids: BTreeMap<Key, u32>,
    spreads: [Spread; 3],
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn wind_of(v: Vec2) -> Wind {
    // Only the velocity flies shots; the rest is filled to make a whole `Wind`.
    let speed = v.length();
    Wind {
        velocity: v,
        direction: v.normalized_or_zero(),
        speed,
        angle: 0.0,
        swinging: false,
    }
}

/// The plain replay's step number this step, the view's forward, the deer's frame and the wind.
fn the_step(hunt: &mut Hunt) -> u32 {
    hunt.step += 1;
    hunt.step
}

/// Input: the step's wind and view, as the plain replay works them out from its step count.
fn weather(
    mut hunt: ResMut<Hunt>,
    mut wind: ResMut<WindNow>,
    mut forward: ResMut<CardForward>,
    mut boxes: Query<(&Animal, &mut Hurtbox)>,
) {
    let step = the_step(&mut hunt);
    wind.0 = wind_of(WINDS[(step / 100) as usize % WINDS.len()]);
    let yaw = 0.4 * math::sin(step as f64 * 0.02);
    forward.0 = Vec2::new(math::sin(yaw), math::cos(yaw));
    let frame = (step / 10 % 4) as usize;
    boxes.for_each(|(a, hurtbox)| hurtbox.pose = a.deer.then_some((GRAZE, frame)));
}

/// PrePhysics: the animals wander by the shared dice, faster when frightened.
fn wander(mut hunt: ResMut<Hunt>, mut animals: Query<(&mut Animal, &mut Velocity)>) {
    animals.for_each(|(a, vel)| {
        if hunt.rng.below(50) == 0 {
            let top = if a.deer { 80.0 } else { 50.0 };
            a.vel = Vec2::new(hunt.rng.range_f64(-top, top), hunt.rng.range_f64(-top, top));
        }
        let haste = if a.alarm > 0 { 3.0 } else { 1.0 };
        a.alarm = a.alarm.saturating_sub(1);
        vel.0 = Vec2::new(a.vel.x * haste, a.vel.y * haste);
    });
}

/// Physics, after the moves: a bump turns the animal round on that axis.
fn bounce(mut animals: Query<(&mut Animal, &mut Body, &Moved)>) {
    animals.for_each(|(a, body, moved)| {
        if moved.hit_x.is_some() {
            a.vel.x = -a.vel.x;
            body.0.remainder.x = 0.0;
        }
        if moved.hit_y.is_some() {
            a.vel.y = -a.vel.y;
            body.0.remainder.y = 0.0;
        }
    });
}

/// Physics, after `fly_shots`: hits are logged, and a hit animal is wounded and takes fright.
fn struck(
    mut hits: MessageReader<ProjectileHit<Key>>,
    mut hunt: ResMut<Hunt>,
    keys: Res<Keys>,
    mut animals: Query<&mut Animal>,
) {
    let hunt = &mut *hunt;
    for hit in hits.read() {
        let (code, zone) = match hit.what {
            Struck::Target { key, zone } => (key.0, zone),
            Struck::Solid(solid) => (solid_code(solid), 0),
        };
        hunt.log.push(Logged {
            shot: hunt.ids[&hit.projectile],
            code,
            zone,
            point: hit.point,
            time: hit.time,
            stopped: hit.stopped,
        });
        if let Struck::Target { key, .. } = hit.what
            && let Some(a) = keys.entity(key).and_then(|e| animals.get_mut(e))
        {
            a.wounds += 1;
            a.alarm = 120;
        }
    }
}

/// Physics, after `spent_shots`: every half second the hunter fires the next weapon at an
/// animal chosen by the dice.
fn fire(
    mut commands: Commands,
    (mut hunt, mut keys): (ResMut<Hunt>, ResMut<Keys>),
    (kinds, wind): (Res<ProjectileKinds>, Res<WindNow>),
    mut animals: Query<(&Key, &Animal, &Hurtbox)>,
) {
    if !hunt.step.is_multiple_of(30) {
        return;
    }
    let hunt = &mut *hunt;
    let weapon = (hunt.volleys % 3) as usize;
    hunt.volleys += 1;
    let mut seen: Vec<(Key, bool, HurtCard)> = Vec::new();
    animals.for_each(|(&key, a, hurtbox)| seen.push((key, a.deer, hurtbox.card)));
    seen.sort_by_key(|s| s.0);
    let quarry = hunt.rng.below(seen.len() as u32) as usize;
    let (_, deer, card) = seen[quarry];
    let mut aim = card.anchor + Vec3::new(0.0, 0.0, if deer { 100.0 } else { 30.0 });
    let flight = (aim - MUZZLE).length() / SPEEDS[weapon];
    aim.z += 0.5 * 981.0 * flight * flight;
    let along = (aim - MUZZLE).normalized_or_zero();
    let (right, up) = aim_axes(along);
    let spread = &hunt.spreads[weapon];
    for pellet in 0..spread.pellets() {
        let direction = spread.direction(along, right, up, hunt.volleys, pellet, SEED);
        let key = launch(
            &mut commands,
            &mut keys,
            &kinds,
            weapon as u16,
            MUZZLE,
            direction * SPEEDS[weapon],
            wind.0.velocity,
        );
        hunt.ids.insert(key, hunt.next_shot);
        hunt.next_shot += 1;
    }
}

fn hunt() -> (World, Phases) {
    let mut rng = Pcg32::new(SEED, 16);
    let mut boxes = vec![SolidBox {
        aabb: Aabb::new(IVec2::new(-20_000, -20_000), IVec2::new(40_000, 40_000)),
        layer: SHOT,
        height: Some(HeightSpan::new(-50, 0)),
    }];
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(1_000, 1_200), IVec2::new(2_500, 10)),
        layer: WALK | SHOT,
        height: Some(HeightSpan::new(0, 110)),
    });
    for _ in 0..12 {
        let pos = IVec2::new(range(&mut rng, 0, 6_000), range(&mut rng, 1_500, 4_000));
        boxes.push(SolidBox {
            aabb: Aabb::new(pos, IVec2::new(40, 40)),
            layer: WALK | SHOT,
            height: None,
        });
    }
    let mut map = TileMap::new(
        IVec2::new(0, 1_400),
        IVec2::new(200, 200),
        30,
        14,
        WALK | SHOT,
    );
    for _ in 0..10 {
        map.set(range(&mut rng, 0, 30), range(&mut rng, 0, 14), true);
    }
    map.height = Some(HeightSpan::new(0, 90));
    let solids = Solids::new(boxes, Some(map), 400);

    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(WindNow(wind_of(Vec2::ZERO)));
    world.insert_resource(CardForward(Vec2::new(0.0, 1.0)));
    world.insert_resource(ProjectileKinds(KINDS.to_vec()));
    world.insert_resource(HurtShapes(vec![deer_shape(), turkey_shape()]));
    world.insert_resource(CardGrid(ActorGrid::new(
        Aabb::new(IVec2::new(-1_000, -1_000), IVec2::new(8_000, 6_000)),
        200,
    )));
    world.insert_resource(ShotLimits {
        linger_steps: 0,
        max_flight: 3.0,
    });
    let mut animals = 0;
    while animals < 32 {
        let deer = animals < 12;
        let size = if deer {
            IVec2::new(120, 40)
        } else {
            IVec2::new(40, 30)
        };
        let pos = IVec2::new(range(&mut rng, 200, 5_800), range(&mut rng, 1_600, 3_900));
        let layer = if deer { DEER } else { BIRDS };
        let actor = Actor::new(pos, size, layer, WALK);
        if !solids.collides(&actor.aabb(), actor.mask) {
            let key = world.resource_mut::<Keys>().unwrap().next_key();
            let at = Vec3::new(
                pos.x as f64 + 0.5 * size.x as f64,
                pos.y as f64 + 0.5 * size.y as f64,
                0.0,
            );
            world.spawn((
                key,
                Body(actor),
                Velocity(Vec2::ZERO),
                Moved {
                    before: pos,
                    hit_x: None,
                    hit_y: None,
                },
                Hurtbox {
                    card: HurtCard::world_box(at, at, 0.0),
                    shape: if deer { 0 } else { 1 },
                    layer,
                    pose: None,
                    half_depth: if deer { 10.0 } else { 6.0 },
                },
                Animal {
                    vel: Vec2::ZERO,
                    deer,
                    wounds: 0,
                    alarm: 0,
                },
            ));
            animals += 1;
        }
    }
    world.insert_resource(Scenery(solids));
    world.insert_resource(Hunt {
        rng,
        step: 0,
        next_shot: 1_000,
        volleys: 0,
        log: Vec::new(),
        ids: BTreeMap::new(),
        spreads: spreads(),
    });

    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, weather.after(STEP_NOW));
    phases.add(Phase::PrePhysics, wander);
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, bounce.after("move_bodies"));
    phases.add(Phase::Physics, cards.after("bounce"));
    phases.add(Phase::Physics, fly_shots.after("cards"));
    phases.add(Phase::Physics, struck.after("fly_shots"));
    phases.add(Phase::Physics, spent_shots.after("struck"));
    phases.add(Phase::Physics, fire.after("spent_shots"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// The plain replay's hash: every animal by key, every shot in launch order, then the test's
/// own state.
fn hash(world: &mut World) -> u64 {
    let mut animals: Vec<(Key, Actor, IVec2, Animal)> = Vec::new();
    QueryState::<(&Key, &Body, &Moved, &Animal)>::new(world)
        .for_each(world, |(&key, body, moved, a)| {
            animals.push((key, body.0, moved.before, *a))
        });
    animals.sort_by_key(|a| a.0);
    let mut shots: Vec<(Key, Shot)> = Vec::new();
    QueryState::<(&Key, &Shot)>::new(world)
        .for_each(world, |(&key, shot)| shots.push((key, shot.clone())));
    shots.sort_by_key(|s| s.0);
    let hunt = world.resource::<Hunt>().unwrap();
    let mut hasher = StateHasher::new();
    (animals.len() as u64).hash_state(&mut hasher);
    for (_, actor, before, a) in &animals {
        actor.hash_state(&mut hasher);
        before.hash_state(&mut hasher);
        a.vel.hash_state(&mut hasher);
        a.deer.hash_state(&mut hasher);
        a.wounds.hash_state(&mut hasher);
        a.alarm.hash_state(&mut hasher);
    }
    (shots.len() as u64).hash_state(&mut hasher);
    for (key, shot) in &shots {
        hunt.ids[key].hash_state(&mut hasher);
        (shot.kind as u8).hash_state(&mut hasher);
        shot.flight.hash_state(&mut hasher);
    }
    hunt.rng.hash_state(&mut hasher);
    hunt.step.hash_state(&mut hasher);
    hunt.next_shot.hash_state(&mut hasher);
    hunt.volleys.hash_state(&mut hasher);
    hunt.log.hash_state(&mut hasher);
    hasher.finish()
}

fn run() -> (Vec<(u32, u64)>, Vec<Logged>) {
    let (mut world, mut phases) = hunt();
    let mut checkpoints = vec![(0, hash(&mut world))];
    for n in 1..=600 {
        phases.run_step(&mut world);
        let solids = world.resource::<Scenery>().unwrap().0.clone();
        let mut inside = 0;
        QueryState::<&Body>::new(&mut world).for_each(&mut world, |body| {
            if solids.collides(&body.0.aabb(), body.0.mask) {
                inside += 1;
            }
        });
        assert_eq!(inside, 0, "step {n}: an animal is inside a solid");
        if n % 60 == 0 {
            checkpoints.push((n, hash(&mut world)));
        }
    }
    let log = world.resource::<Hunt>().unwrap().log.clone();
    (checkpoints, log)
}

/// The plain replay's golden, copied from `engine/physics/tests/projectile_replay.rs`
/// (`GOLDEN`).
const GOLDEN: [u64; 11] = [
    0x4c3167b61b55f1f9,
    0xaae3b1598becd25e,
    0xef666b91a07426f5,
    0x946d5042d44d3368,
    0x8398292253632a77,
    0x95c2966ee4421b8c,
    0xdffb57caea1e8a0c,
    0xc111203782dbe44e,
    0xbff750da791b1ecd,
    0xf937881f828fd3bd,
    0xce173042c6db0e57,
];

#[test]
fn the_projectile_hunt_through_the_glue_matches_the_plain_replays_golden() {
    let (got, _) = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_projectile_hunt_through_the_glue_hits_animals_and_scenery() {
    let (_, log) = run();
    assert!(log.iter().any(|h| h.code < 10_000), "no shot hit an animal");
    assert!(
        log.iter().any(|h| h.code >= 10_000),
        "no shot hit the scenery"
    );
}
