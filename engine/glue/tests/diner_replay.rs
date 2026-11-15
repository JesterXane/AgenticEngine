//! Glue, M12 paths: a replay golden for diners walking real paths through the glue (`DECISIONS.md`,
//! 2026-11-15, "Track G, ECS glue: path parts for diners"). A dining room beside a kitchen, with
//! tables, a street door and a kitchen hatch. Twelve diners come in at the door one by one, walk
//! to a seat, sit a while and walk back out. A dropped sack blocks part of the aisle for a while,
//! and paths across it are planned again. 1,800 steps, hashed every 180.
//!
//! Every part is the glue's: `plan_paths` and `follow_paths` over M12's grid, `steer` following
//! the path, and M8's `move_bodies` through the same room's tiles as solids. Where to sit, how
//! long, and leaving are the test's own, as a game's would be.
//!
//! M12's own path replay (`engine/behavior/tests/path_replay.rs`) can't be run through the glue
//! to its golden: its walkers move freely by `pos += velocity × dt` rather than through M8 bodies,
//! and plan the moment they need to, where the glue plans on the next step within a budget. So this
//! replay keeps its own golden. The same constant is checked natively and as WebAssembly.

use core::f64::consts::PI;

use engine_behavior::path::{
    CellRect, FollowSettings, NavGrid, SizeClasses, Steer, StepCosts, WALL,
};
use engine_behavior::sense::{
    AlarmSettings, AwarenessSettings, HearingSettings, ScentSettings, SightRays, SightSettings,
    Stature,
};
use engine_behavior::steer::{FlockSettings, LeaderSettings, Vehicle, WanderSettings};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, QueryState};
use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{
    Body, Crowd, DiceSeed, Drive, FixedDt, Key, Keys, Kind, Moved, Nav, Path, PathBudget,
    PathKinds, PathRequest, PathSteer, STEP_NOW, Scenery, SenseKind, SenseKinds, Showing, Steering,
    StepNow, Velocity, crowd, follow_paths, move_bodies, plan_paths, steer, step_now,
};
use engine_physics::{Aabb, Actor, ActorGrid, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const CELL: i32 = 16;
const WALLS: u32 = 1 << 0;
/// The dining room on the left (tables are `#` blocks), the kitchen on the right behind a wall
/// with a hatch at row 5, the street door at the bottom, column 3.
const ROOM: [&str; 13] = [
    "######################",
    "#............#.......#",
    "#..##....##..#.......#",
    "#..##....##..#.......#",
    "#............#.......#",
    "#....................#",
    "#..##....##..#.......#",
    "#..##....##..#.......#",
    "#............#.......#",
    "#............#.......#",
    "#............#.......#",
    "###.##################",
    "......................",
];
/// The street, outside the door, where diners come from and go back to.
const STREET: (u32, u32) = (3, 12);
/// The seats: beside the tables.
const SEATS: [(u32, u32); 8] = [
    (2, 2),
    (5, 3),
    (8, 2),
    (11, 3),
    (2, 7),
    (5, 6),
    (8, 7),
    (11, 6),
];
/// A dropped sack in the aisle inside the door, from step 500 to 900.
const SACK: CellRect = CellRect {
    x: 4,
    y: 8,
    w: 2,
    h: 2,
};
const DINERS: u32 = 12;

fn centre((x, y): (u32, u32)) -> Vec2 {
    Vec2::new(
        (x as f64 + 0.5) * CELL as f64,
        (y as f64 + 0.5) * CELL as f64,
    )
}

/// A diner's own state: the test's, as a game's would be.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(opaque)]
enum Diner {
    ToSeat(u32),
    Seated { seat: u32, until: u32 },
    Leaving,
}

impl StateHash for Diner {
    fn hash_state(&self, hasher: &mut StateHasher) {
        match *self {
            Diner::ToSeat(seat) => (0u8, seat, 0u32).hash_state(hasher),
            Diner::Seated { seat, until } => (1u8, seat, until).hash_state(hasher),
            Diner::Leaving => (2u8, 0u32, 0u32).hash_state(hasher),
        }
    }
}

/// The house: who has come, who has sat, who has gone.
#[derive(Default)]
struct House {
    arrived: u32,
    seated: Vec<u32>,
    left: Vec<u32>,
    stamp: Option<engine_behavior::path::StampId>,
}

fn kinds() -> SenseKinds {
    SenseKinds(vec![SenseKind {
        sight: SightSettings { zones: Vec::new() },
        rays: SightRays::new(0),
        scent: ScentSettings {
            still_radius: 0.0,
            carry: 0.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 1.0,
            rate: 0.0,
        },
        hearing: HearingSettings {
            threshold: 1.0,
            gain: 0.0,
            max_noises: 0,
        },
        awareness: AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: 0.0,
            decay: 0.0,
            hold_steps: 0,
            memory_slots: 1,
            forget_steps: 1,
        },
        alarm: AlarmSettings {
            call_loudness: 0.0,
            contagion: 0.0,
            spread_steps: 0,
            call_gap_steps: 0,
        },
        // Diners keep out of each other's way a little.
        flock: FlockSettings {
            radius: 24.0,
            neighbors: 4,
            personal_space: 10.0,
            separation: 200.0,
            alignment: 0.0,
            cohesion: 0.0,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 0.0,
            slowing_distance: 1.0,
            clear_ahead: 0.0,
            clear_half_width: 0.0,
            gain: 1.0,
            swerve: engine_behavior::steer::Swerve::Full,
        },
        wander: WanderSettings {
            distance: 0.0,
            radius: 0.0,
            jitter: 0.0,
        },
        eye_height: 1.0,
        stature: Stature {
            base: 0.0,
            height: 1.0,
        },
        avoid_seconds: 0.5,
        contain: None,
        swerve: engine_behavior::steer::Swerve::Full,
        heading: engine_behavior::steer::HeadingSettings::FREE,
    }])
}

/// Input: one diner in at the street door every 60 steps, and the sack dropped and picked up.
fn door(
    mut commands: Commands,
    now: Res<StepNow>,
    (mut house, mut keys, mut nav): (ResMut<House>, ResMut<Keys>, ResMut<Nav>),
) {
    let step = now.0;
    if step == 500 {
        house.stamp = Some(nav.classes.stamp(SACK, WALL));
    }
    if step == 900
        && let Some(id) = house.stamp.take()
    {
        nav.classes.unstamp(id);
    }
    if step.is_multiple_of(60) && house.arrived < DINERS {
        let n = house.arrived;
        house.arrived += 1;
        let at = centre(STREET);
        let corner = at - Vec2::new(3.0, 3.0);
        let mut actor = Actor::new(
            IVec2::new(corner.x as i32, corner.y as i32),
            IVec2::new(6, 6),
            1,
            WALLS,
        );
        actor.remainder = Vec2::new(corner.x.fract(), corner.y.fract());
        let seat = n % SEATS.len() as u32;
        let key = keys.next_key();
        commands.spawn((
            key,
            Kind(0),
            Body(actor),
            Velocity(Vec2::ZERO),
            Moved::default(),
            Steering(Vehicle::new(Vec2::new(0.0, -1.0), 600.0, 40.0)),
            Drive {
                top_speed: 40.0,
                ..Drive::default()
            },
            Diner::ToSeat(seat),
            PathRequest {
                goal: centre(SEATS[seat as usize]),
                class: 0,
            },
        ));
    }
}

/// PrePhysics, after `follow_paths`: a diner who reaches its seat sits for a while (stopped),
/// then asks for the way out; one who reaches the street is gone.
fn dine(
    mut commands: Commands,
    now: Res<StepNow>,
    mut house: ResMut<House>,
    mut diners: Query<(Entity, &Key, &mut Diner, &PathSteer, &mut Drive)>,
) {
    let step = now.0;
    diners.for_each(|(e, &key, diner, path, drive)| {
        let arrived = path.0 == Steer::Arrived;
        match *diner {
            Diner::ToSeat(seat) if arrived => {
                *diner = Diner::Seated {
                    seat,
                    until: step + 240,
                };
                drive.top_speed = 0.0;
                drive.hold_still = true;
                house.seated.push(key.0);
            }
            Diner::Seated { until, .. } if step >= until => {
                *diner = Diner::Leaving;
                drive.top_speed = 40.0;
                drive.hold_still = false;
                commands.insert(
                    e,
                    PathRequest {
                        goal: centre(STREET),
                        class: 0,
                    },
                );
            }
            Diner::Leaving if arrived => {
                house.left.push(key.0);
                commands.despawn(e);
            }
            _ => {}
        }
    });
}

fn house() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(1621));
    let mut tiles = TileMap::from_rows(IVec2::ZERO, IVec2::new(CELL, CELL), &ROOM, WALLS);
    tiles.outside_solid = true;
    world.insert_resource(Scenery(Solids::new(Vec::new(), Some(tiles), 64)));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(22 * CELL, 13 * CELL)),
        32,
    )));
    world.insert_resource(Showing::default());
    world.insert_resource(kinds());
    world.insert_resource(Nav {
        classes: SizeClasses::new(
            NavGrid::from_rows(&ROOM, StepCosts::default()).unwrap(),
            &[0],
        ),
        origin: Vec2::ZERO,
        cell: CELL as f64,
    });
    world.insert_resource(PathBudget {
        per_step: 3,
        node_cap: 2_000,
        retry_steps: 30,
    });
    world.insert_resource(PathKinds(vec![FollowSettings {
        speed: 40.0,
        arrive_radius: 3.0,
        waypoint_radius: 5.0,
        min_progress: 0.05,
        blocked_steps: 45,
    }]));
    world.insert_resource(House::default());
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, door.after(STEP_NOW));
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, plan_paths.after("crowd"));
    phases.add(Phase::PrePhysics, follow_paths.after("plan_paths"));
    phases.add(Phase::PrePhysics, dine.after("follow_paths"));
    phases.add(Phase::PrePhysics, steer.after("dine"));
    phases.add(Phase::Physics, move_bodies);
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// Every diner by key: its body, vehicle, state and path; then the house's tallies.
fn hash(world: &mut World) -> u64 {
    let mut rows: Vec<(Key, u64)> = Vec::new();
    QueryState::<(
        &Key,
        &Body,
        &Steering,
        &Diner,
        Option<&Path>,
        Option<&PathSteer>,
    )>::new(world)
    .for_each(world, |(&key, body, steering, diner, path, steer)| {
        let mut h = StateHasher::new();
        body.hash_state(&mut h);
        steering.hash_state(&mut h);
        diner.hash_state(&mut h);
        if let Some(path) = path {
            path.follower().hash_state(&mut h);
            path.nodes().hash_state(&mut h);
            path.waiting().hash_state(&mut h);
        }
        let code: u8 = match steer.map(|s| s.0) {
            None => 0,
            Some(Steer::Move(_)) => 1,
            Some(Steer::Arrived) => 2,
            Some(Steer::Repath) => 3,
        };
        code.hash_state(&mut h);
        rows.push((key, h.finish()));
    });
    rows.sort_by_key(|r| r.0);
    let mut h = StateHasher::new();
    (rows.len() as u64).hash_state(&mut h);
    for (key, row) in &rows {
        key.hash_state(&mut h);
        row.hash_state(&mut h);
    }
    let house = world.resource::<House>().unwrap();
    house.arrived.hash_state(&mut h);
    house.seated.hash_state(&mut h);
    house.left.hash_state(&mut h);
    world
        .resource::<Nav>()
        .unwrap()
        .classes
        .base()
        .hash_state(&mut h);
    h.finish()
}

/// How many planned paths cross a cell the sack covers.
fn sack_crossings(world: &mut World) -> usize {
    let grid = world.resource::<Nav>().unwrap().classes.base().clone();
    let mut n = 0;
    QueryState::<&Path>::new(world).for_each(world, |path| {
        let crosses = path.nodes().iter().any(|&node| {
            let (x, y) = grid.cell(node);
            SACK.contains(x, y)
        });
        n += usize::from(crosses && !path.waiting());
    });
    n
}

fn run() -> (Vec<(u32, u64)>, Vec<u32>, Vec<u32>) {
    let (mut world, mut phases) = house();
    let mut checkpoints = vec![(0, hash(&mut world))];
    let mut crossed_before = false;
    for n in 1..=1_800u32 {
        phases.run_step(&mut world);
        let solids = world.resource::<Scenery>().unwrap().0.clone();
        QueryState::<&Body>::new(&mut world).for_each(&mut world, |body| {
            assert!(
                !solids.collides(&body.0.aabb(), WALLS),
                "step {n}: inside a wall"
            );
        });
        // Paths cross the sack's cells only while it isn't there (planned again within the budget).
        let crossing = sack_crossings(&mut world);
        if n < 500 {
            crossed_before |= crossing > 0;
        } else if (520..900).contains(&n) {
            assert_eq!(crossing, 0, "step {n}: a path still crosses the sack");
        }
        if n.is_multiple_of(180) {
            checkpoints.push((n, hash(&mut world)));
        }
    }
    assert!(
        crossed_before,
        "some path should cross the aisle where the sack falls"
    );
    let house = world.resource::<House>().unwrap();
    (checkpoints, house.seated.clone(), house.left.clone())
}

// GOLDEN: recorded natively 2026-11-15 on its first run; the wasm build must reach the same values.
const GOLDEN: [u64; 11] = [
    0x78fd16c32a942bdd,
    0x7f66e233f183598e,
    0xf6c227f95a9118f7,
    0x55932bb18db6ef54,
    0x14d364aee6c1c9c1,
    0x00e637f23fdd6f97,
    0x92ff1ba6c8eb7db4,
    0x40d7bb80c3281553,
    0xe5afdc39e4985d31,
    0xb9daaa1d257d30a5,
    0xb9daaa1d257d30a5,
];

#[test]
fn every_diner_walks_in_sits_and_walks_out() {
    let (_, seated, left) = run();
    let mut seated = seated;
    seated.sort();
    let mut left = left;
    left.sort();
    let all: Vec<u32> = (0..DINERS).collect();
    assert_eq!(seated, all, "every diner should sit");
    assert_eq!(left, all, "every diner should leave");
}

#[test]
fn the_diner_replay_matches_its_golden_hashes() {
    let (got, _, _) = run();
    let hashes: Vec<u64> = got.iter().map(|&(_, h)| h).collect();
    assert_eq!(hashes, GOLDEN, "checkpoints (step, hash): {got:#018x?}");
}

#[test]
fn the_diner_replay_is_the_same_every_run() {
    assert_eq!(run().0, run().0);
}
