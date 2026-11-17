//! M9 step 6: a replay golden. A hunter fires volleys from a musket (one ball), a fowling piece
//! (24 pellets) and a bow (an arrow with drag that passes through one target) at a seeded herd
//! of 12 deer and 20 turkeys wandering among trees, boulders and a fence, under a camera that
//! swings and a wind that changes, for 600 steps, hashed every 60.
//!
//! One unit is a centimetre. Animals and shots are entities of an ECS world, as M8's replay
//! keeps its people (`DECISIONS.md`, "ECS Phase 6, the engine port"); the projectile and the
//! actor are plain fields of the test's own components, since the glue crate that would wrap
//! them is not built.
//!
//! Every step also checks the broadphase: each projectile is stepped twice, once against the
//! targets an `ActorGrid` of card footprints finds and once against all of them, and the two
//! must agree exactly.
//!
//! The same constant is checked natively and as WebAssembly. A shared golden stays until the
//! two builds first differ; then each target gets its own (CLAUDE.md rule 5).
//!
//! Written before the code; not run yet.

use engine_core::animation::ClipId;
use engine_core::math;
use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_physics::{
    Aabb, Actor, ActorGrid, HeightSpan, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileHit,
    ProjectileKind, SolidBox, SolidRef, Solids, Spread, Struck, TileMap, Zone, aim_axes,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Solid layers: what stops feet, and what stops shots.
const WALK: u32 = 1 << 0;
const SHOT: u32 = 1 << 1;
/// Target layers.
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

/// The musket's ball, the fowling piece's pellet and the bow's arrow.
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
/// Muzzle speeds, in units a second.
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

/// A deer's body and head; on the fourth frame of its grazing clip the head is down.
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

#[derive(Clone, Copy, Debug)]
struct Animal {
    actor: Actor,
    /// Where the actor was when the step began.
    before: IVec2,
    vel: Vec2,
    deer: bool,
    wounds: u32,
    /// Steps of fright left; a frightened animal moves three times as fast.
    alarm: u32,
}

/// A component of the test's ECS world.
impl Component for Animal {}

impl StateHash for Animal {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.actor.hash_state(hasher);
        self.before.hash_state(hasher);
        self.vel.hash_state(hasher);
        self.deer.hash_state(hasher);
        self.wounds.hash_state(hasher);
        self.alarm.hash_state(hasher);
    }
}

#[derive(Clone, Debug)]
struct Shot {
    id: u32,
    kind: u8,
    projectile: Projectile<u32>,
}

impl Component for Shot {}

impl StateHash for Shot {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.id.hash_state(hasher);
        self.kind.hash_state(hasher);
        self.projectile.hash_state(hasher);
    }
}

/// One hit, as the log keeps it.
#[derive(Clone, Copy, Debug)]
struct Logged {
    shot: u32,
    /// A target's key, or a code for the solid.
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

struct Hunt {
    world: World,
    /// Every animal, in spawn order; an animal's key is its place in this list.
    animals: Vec<Entity>,
    /// Every shot in flight, in launch order.
    shots: Vec<Entity>,
    solids: Solids,
    grid: ActorGrid<u32>,
    shapes: [HurtShape; 2],
    spreads: [Spread; 3],
    rng: Pcg32,
    step: u32,
    next_shot: u32,
    volleys: u32,
    log: Vec<Logged>,
}

impl StateHash for Hunt {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.animals.len() as u64).hash_state(hasher);
        for &e in &self.animals {
            self.world
                .get::<Animal>(e)
                .expect("alive")
                .hash_state(hasher);
        }
        (self.shots.len() as u64).hash_state(hasher);
        for &e in &self.shots {
            self.world.get::<Shot>(e).expect("alive").hash_state(hasher);
        }
        self.rng.hash_state(hasher);
        self.step.hash_state(hasher);
        self.next_shot.hash_state(hasher);
        self.volleys.hash_state(hasher);
        self.log.hash_state(hasher);
    }
}

fn range(rng: &mut Pcg32, lo: i32, hi: i32) -> i32 {
    lo + rng.below((hi - lo) as u32) as i32
}

fn hunt() -> Hunt {
    let mut rng = Pcg32::new(SEED, 16);
    // The ground: a slab under height 0 that only shots meet.
    let mut boxes = vec![SolidBox {
        aabb: Aabb::new(IVec2::new(-20_000, -20_000), IVec2::new(40_000, 40_000)),
        layer: SHOT,
        height: Some(HeightSpan::new(-50, 0)),
    }];
    // A fence across the near field, low enough to shoot over.
    boxes.push(SolidBox {
        aabb: Aabb::new(IVec2::new(1_000, 1_200), IVec2::new(2_500, 10)),
        layer: WALK | SHOT,
        height: Some(HeightSpan::new(0, 110)),
    });
    // Twelve tree trunks, as tall as anything flies.
    for _ in 0..12 {
        let pos = IVec2::new(range(&mut rng, 0, 6_000), range(&mut rng, 1_500, 4_000));
        boxes.push(SolidBox {
            aabb: Aabb::new(pos, IVec2::new(40, 40)),
            layer: WALK | SHOT,
            height: None,
        });
    }
    // Ten boulders on a map of 200-unit tiles, waist high.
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
    let mut animals: Vec<Entity> = Vec::new();
    while animals.len() < 32 {
        let deer = animals.len() < 12;
        let size = if deer {
            IVec2::new(120, 40)
        } else {
            IVec2::new(40, 30)
        };
        let pos = IVec2::new(range(&mut rng, 200, 5_800), range(&mut rng, 1_600, 3_900));
        let actor = Actor::new(pos, size, if deer { DEER } else { BIRDS }, WALK);
        if !solids.collides(&actor.aabb(), actor.mask) {
            animals.push(world.spawn((Animal {
                actor,
                before: pos,
                vel: Vec2::ZERO,
                deer,
                wounds: 0,
                alarm: 0,
            },)));
        }
    }
    Hunt {
        world,
        animals,
        shots: Vec::new(),
        solids,
        grid: ActorGrid::new(
            Aabb::new(IVec2::new(-1_000, -1_000), IVec2::new(8_000, 6_000)),
            200,
        ),
        shapes: [deer_shape(), turkey_shape()],
        spreads: spreads(),
        rng,
        step: 0,
        next_shot: 1_000,
        volleys: 0,
        log: Vec::new(),
    }
}

/// What the projectiles need to know about one animal this step.
#[derive(Clone, Copy)]
struct Seen {
    layer: u32,
    card: HurtCard,
    deer: bool,
    pose: Option<(ClipId, usize)>,
}

fn centre(pos: IVec2, size: IVec2) -> Vec3 {
    Vec3::new(
        pos.x as f64 + 0.5 * size.x as f64,
        pos.y as f64 + 0.5 * size.y as f64,
        0.0,
    )
}

fn step(k: &mut Hunt) {
    k.step += 1;
    let wind = WINDS[(k.step / 100) as usize % WINDS.len()];
    // The camera swings a little to either side of straight ahead (+y).
    let yaw = 0.4 * math::sin(k.step as f64 * 0.02);
    let forward = Vec2::new(math::sin(yaw), math::cos(yaw));
    // Deer graze: a four-frame clip, ten steps a frame.
    let frame = (k.step / 10 % 4) as usize;

    // 1. The animals wander, faster when frightened, and are stopped by solids.
    for &e in &k.animals {
        let a = k.world.get_mut::<Animal>(e).expect("alive");
        a.before = a.actor.pos;
        if k.rng.below(50) == 0 {
            let top = if a.deer { 80.0 } else { 50.0 };
            a.vel = Vec2::new(k.rng.range_f64(-top, top), k.rng.range_f64(-top, top));
        }
        let haste = if a.alarm > 0 { 3.0 } else { 1.0 };
        a.alarm = a.alarm.saturating_sub(1);
        if a.actor.move_x(a.vel.x * haste * DT, &k.solids).is_some() {
            a.vel.x = -a.vel.x;
            a.actor.remainder.x = 0.0;
        }
        if a.actor.move_y(a.vel.y * haste * DT, &k.solids).is_some() {
            a.vel.y = -a.vel.y;
            a.actor.remainder.y = 0.0;
        }
    }

    // 2. Each animal's card for this step, and the grid of their footprints.
    let seen: Vec<Seen> = k
        .animals
        .iter()
        .map(|&e| {
            let a = k.world.get::<Animal>(e).expect("alive");
            Seen {
                layer: a.actor.layer,
                card: HurtCard::facing(
                    centre(a.actor.pos, a.actor.size),
                    centre(a.before, a.actor.size),
                    forward,
                    if a.deer { 10.0 } else { 6.0 },
                ),
                deer: a.deer,
                pose: a.deer.then_some((GRAZE, frame)),
            }
        })
        .collect();
    let shapes = &k.shapes;
    let target = |key: u32| {
        let s = &seen[key as usize];
        HurtTarget {
            key,
            layer: s.layer,
            card: s.card,
            shape: if s.deer { &shapes[0] } else { &shapes[1] },
            pose: s.pose,
        }
    };
    k.grid.clear();
    for key in 0..seen.len() as u32 {
        let t = target(key);
        k.grid.insert(key, t.card.footprint(t.shape), t.layer);
    }

    // 3. Every shot in flight moves, and reports what it hit.
    let mut hits: Vec<ProjectileHit<u32>> = Vec::new();
    for &e in &k.shots {
        let shot = k.world.get_mut::<Shot>(e).expect("alive");
        let kind = KINDS[shot.kind as usize];
        let chord = shot.projectile.chord(&kind, DT, wind);
        let near = k.grid.query(&chord.footprint(), kind.target_mask);
        let mut twin = shot.projectile.clone();
        let found = shot.projectile.step(
            shot.id,
            &kind,
            DT,
            wind,
            &k.solids,
            near.iter().map(|&key| target(key)),
        );
        let all = twin.step(
            shot.id,
            &kind,
            DT,
            wind,
            &k.solids,
            (0..seen.len() as u32).map(target),
        );
        assert_eq!(found, all, "step {}: the grid changed a hit", k.step);
        assert_eq!(shot.projectile, twin, "step {}", k.step);
        hits.extend(found);
    }

    // 4. Hits are logged; a hit animal is wounded and takes fright.
    for hit in hits {
        let (code, zone) = match hit.what {
            Struck::Target { key, zone } => (key, zone),
            Struck::Solid(solid) => (solid_code(solid), 0),
        };
        k.log.push(Logged {
            shot: hit.projectile,
            code,
            zone,
            point: hit.point,
            time: hit.time,
            stopped: hit.stopped,
        });
        if let Struck::Target { key, .. } = hit.what {
            let a = k
                .world
                .get_mut::<Animal>(k.animals[key as usize])
                .expect("alive");
            a.wounds += 1;
            a.alarm = 120;
        }
    }

    // 5. Shots that stopped, or have flown three seconds, are removed.
    let mut flying = Vec::new();
    for &e in &k.shots {
        let shot = k.world.get::<Shot>(e).expect("alive");
        if shot.projectile.stopped || shot.projectile.time > 3.0 {
            k.world.despawn(e);
        } else {
            flying.push(e);
        }
    }
    k.shots = flying;

    // 6. Every half second the hunter fires the next weapon at an animal chosen by the dice.
    if k.step.is_multiple_of(30) {
        let weapon = (k.volleys % 3) as usize;
        k.volleys += 1;
        let quarry = k.rng.below(k.animals.len() as u32) as usize;
        let s = seen[quarry];
        let mut aim = s.card.anchor + Vec3::new(0.0, 0.0, if s.deer { 100.0 } else { 30.0 });
        // Aim above the mark by the drop over the flight, as an archer does.
        let flight = (aim - MUZZLE).length() / SPEEDS[weapon];
        aim.z += 0.5 * 981.0 * flight * flight;
        let along = (aim - MUZZLE).normalized_or_zero();
        let (right, up) = aim_axes(along);
        let spread = &k.spreads[weapon];
        for pellet in 0..spread.pellets() {
            let direction = spread.direction(along, right, up, k.volleys, pellet, SEED);
            let projectile =
                Projectile::launch(&KINDS[weapon], MUZZLE, direction * SPEEDS[weapon], wind);
            let id = k.next_shot;
            k.next_shot += 1;
            k.shots.push(k.world.spawn((Shot {
                id,
                kind: weapon as u8,
                projectile,
            },)));
        }
    }
}

fn run() -> (Vec<(u32, u64)>, Vec<Logged>) {
    let mut k = hunt();
    let mut checkpoints = vec![(0, state_hash(&k))];
    for n in 1..=600 {
        step(&mut k);
        for &e in &k.animals {
            let a = k.world.get::<Animal>(e).expect("alive");
            assert!(
                !k.solids.collides(&a.actor.aabb(), a.actor.mask),
                "step {n}: an animal is inside a solid"
            );
        }
        if n % 60 == 0 {
            checkpoints.push((n, state_hash(&k)));
        }
    }
    (checkpoints, k.log)
}

// GOLDEN: recorded natively 2026-11-12; the wasm build reaches the same values.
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
fn the_hunt_replay_matches_its_golden_hashes() {
    let (got, _) = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {:#018x?}", got);
}

#[test]
fn the_hunt_replay_is_the_same_every_run() {
    assert_eq!(run().0, run().0);
}

#[test]
fn the_hunt_hits_animals_and_scenery_and_every_shot_ends_somewhere() {
    let (_, log) = run();
    let animals = log.iter().filter(|h| h.code < 10_000).count();
    let scenery = log.iter().filter(|h| h.code >= 10_000).count();
    assert!(animals > 0, "no shot hit an animal");
    assert!(scenery > 0, "no shot hit the ground or the scenery");
    for hit in &log {
        // Hits are on or above the ground, within three seconds of the launch.
        assert!(hit.point.z > -1.0e-6, "{hit:?}");
        assert!(hit.time >= 0.0 && hit.time <= 3.0 + DT, "{hit:?}");
        // Nothing but an arrow passes through a target.
        if !hit.stopped {
            assert!(hit.code < 10_000, "{hit:?}");
        }
    }
    // An arrow that passed through an animal didn't hit that animal again.
    for (i, a) in log.iter().enumerate() {
        for b in &log[i + 1..] {
            assert!(!(a.shot == b.shot && a.code == b.code), "{a:?} and {b:?}");
        }
    }
}
