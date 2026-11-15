//! M13 step 13: local avoidance. Walkers on M12's paths keep clear of each other with
//! Reynolds' unaligned collision avoidance ([P2] in the design document) and separation, added
//! ahead of path following in the priority budget; and the follower still asks for a new path
//! when the way is shut.

use engine_behavior::path::{FollowSettings, Follower, NavGrid, Steer, StepCosts, astar, smooth};
use engine_behavior::steer::{
    Boid, FlockSettings, Neighbor, Swerve, Vehicle, avoid_collisions, flock, match_velocity,
};
use engine_core::vec::{IVec2, Vec2};
use engine_physics::{Actor, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
/// A walker's radius.
const RADIUS: f64 = 4.0;
/// Walkers predicted to pass closer than this steer apart: their two radii and a margin.
const CLEARANCE: f64 = 12.0;
/// How far ahead a walker looks, in seconds.
const HORIZON: f64 = 1.5;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

#[track_caller]
fn assert_close(got: Vec2, want: Vec2) {
    assert!((got - want).length() <= 1e-12, "got {got:?}, want {want:?}");
}

/// Me: at the origin, moving along +x at 5, top speed 5.
fn me() -> Vehicle {
    let mut car = Vehicle::new(v(1.0, 0.0), 10.0, 5.0);
    car.velocity = v(5.0, 0.0);
    car
}

fn other(key: u32, pos: Vec2, velocity: Vec2) -> Neighbor<u32> {
    Neighbor {
        key,
        boid: Boid {
            pos,
            velocity,
            heading: velocity.normalized_or_zero(),
        },
        distance: pos.length(),
    }
}

/// Avoidance for `me()` against `others`, with a clearance of 4 and a 3 second horizon.
fn avoid(others: &[Neighbor<u32>]) -> Vec2 {
    avoid_collisions(Vec2::ZERO, &me(), others, 4.0, 3.0, Swerve::Full)
}

#[test]
fn a_walker_coming_the_other_way_is_passed_on_the_far_side() {
    // Head on but one unit to the left: in 2 seconds it would pass 1 away, inside the
    // clearance. Steer right, at top speed sideways.
    assert_close(avoid(&[other(1, v(20.0, 1.0), v(-5.0, 0.0))]), v(0.0, -5.0));
    assert_close(avoid(&[other(1, v(20.0, -1.0), v(-5.0, 0.0))]), v(0.0, 5.0));
}

#[test]
fn a_dead_on_meeting_is_dodged_to_each_walkers_own_side() {
    // No side is farther from it than the other: go to side(), which is +y here.
    assert_close(avoid(&[other(1, v(20.0, 0.0), v(-5.0, 0.0))]), v(0.0, 5.0));
    // The other walker, seeing me dead on, goes to its own side: the opposite way in the
    // world, so the two part.
    let mut them = Vehicle::new(v(-1.0, 0.0), 10.0, 5.0);
    them.velocity = v(-5.0, 0.0);
    let seen_by_them = [other(0, Vec2::ZERO, v(5.0, 0.0))];
    assert_close(
        avoid_collisions(v(20.0, 0.0), &them, &seen_by_them, 4.0, 3.0, Swerve::Full),
        v(0.0, -5.0),
    );
}

#[test]
fn nothing_is_avoided_that_will_not_come_close() {
    // It will pass 10 away: outside the clearance.
    assert_eq!(avoid(&[other(1, v(20.0, 10.0), v(-5.0, 0.0))]), Vec2::ZERO);
    // Exactly the clearance away doesn't count.
    assert_eq!(avoid(&[other(1, v(20.0, 4.0), v(-5.0, 0.0))]), Vec2::ZERO);
    // The nearest approach is 4 seconds off, past the horizon.
    assert_eq!(avoid(&[other(1, v(40.0, 1.0), v(-5.0, 0.0))]), Vec2::ZERO);
    // Behind and falling farther behind.
    assert_eq!(avoid(&[other(1, v(-20.0, 1.0), v(-5.0, 0.0))]), Vec2::ZERO);
    // Walking the same way at the same speed: never closer than now.
    assert_eq!(avoid(&[other(1, v(3.0, 1.0), v(5.0, 0.0))]), Vec2::ZERO);
    // Nobody about.
    assert_eq!(avoid(&[]), Vec2::ZERO);
}

#[test]
fn a_crossing_walker_is_passed_ahead_of_or_behind() {
    let diagonal = 5.0 / 2f64.sqrt();
    // It crosses from the right and would reach the crossing just after me: at the nearest
    // approach it is behind me and to my right, so speed up and bear left.
    assert_close(
        avoid(&[other(1, v(10.0, -12.0), v(0.0, 5.0))]),
        v(diagonal, diagonal),
    );
    // It would reach the crossing just before me: slow down and bear right, behind it.
    assert_close(
        avoid(&[other(1, v(10.0, -8.0), v(0.0, 5.0))]),
        v(-diagonal, -diagonal),
    );
}

#[test]
fn the_soonest_threat_is_the_one_avoided() {
    let soon_left = other(1, v(10.0, 1.0), v(-5.0, 0.0));
    let later_right = other(2, v(20.0, -1.0), v(-5.0, 0.0));
    assert_close(avoid(&[later_right, soon_left]), v(0.0, -5.0));
    assert_close(avoid(&[soon_left, later_right]), v(0.0, -5.0));
}

// Two walkers through a door.

const CELL: f64 = 16.0;
/// A wall down column 6 with a doorway three cells high (rows 2 to 4).
const ROOMS: [&str; 7] = [
    "......#......",
    "......#......",
    ".............",
    ".............",
    ".............",
    "......#......",
    "......#......",
];

const FOLLOW: FollowSettings = FollowSettings {
    speed: 30.0,
    arrive_radius: 4.0,
    waypoint_radius: 6.0,
    min_progress: 0.001,
    blocked_steps: 30,
};

const APART: FlockSettings = FlockSettings {
    radius: 100.0,
    neighbors: 7,
    personal_space: 16.0,
    separation: 24.0,
    alignment: 0.0,
    cohesion: 0.0,
    separation_fades: false,
};

struct Walker {
    pos: Vec2,
    car: Vehicle,
    follower: Follower,
    arrived: bool,
}

fn walker(grid: &NavGrid, from: (u32, u32), to: (u32, u32)) -> Walker {
    let path = astar(
        grid,
        grid.index(from.0, from.1),
        grid.index(to.0, to.1),
        10_000,
    )
    .unwrap();
    let points: Vec<Vec2> = smooth(grid, &path.nodes)
        .iter()
        .map(|&n| grid.center(n, Vec2::ZERO, CELL))
        .collect();
    let pos = points[0];
    let heading = *points.last().unwrap() - pos;
    Walker {
        pos,
        car: Vehicle::new(heading, 120.0, 30.0),
        follower: Follower::new(points),
        arrived: false,
    }
}

struct Crossing {
    /// The least distance between the two walkers' centres over the whole walk.
    closest: f64,
    arrived: [bool; 2],
    repaths: u32,
    /// The most either walker was off the doorway's centre line while passing the wall.
    off_centre: f64,
    steps: u32,
}

/// Two walkers swap sides through the doorway, with or without local avoidance.
fn cross(avoiding: bool) -> Crossing {
    let grid = NavGrid::from_rows(&ROOMS, StepCosts::default()).unwrap();
    let mut walkers = [
        walker(&grid, (1, 3), (11, 3)),
        walker(&grid, (11, 3), (1, 3)),
    ];
    let mut out = Crossing {
        closest: f64::INFINITY,
        arrived: [false; 2],
        repaths: 0,
        off_centre: 0.0,
        steps: 0,
    };
    for step in 0..900 {
        out.closest = out.closest.min((walkers[0].pos - walkers[1].pos).length());
        if walkers.iter().all(|w| w.arrived) {
            out.steps = step;
            break;
        }
        // Both read each other as they were at the start of the step.
        let shown = [
            Boid::of(walkers[0].pos, &walkers[0].car),
            Boid::of(walkers[1].pos, &walkers[1].car),
        ];
        for (i, w) in walkers.iter_mut().enumerate() {
            if w.arrived {
                continue;
            }
            let desired = match w.follower.update(w.pos, &FOLLOW) {
                Steer::Move(velocity) => velocity,
                Steer::Arrived => {
                    w.arrived = true;
                    w.car.velocity = Vec2::ZERO;
                    continue;
                }
                Steer::Repath => {
                    out.repaths += 1;
                    Vec2::ZERO
                }
            };
            let them = shown[1 - i];
            let near = [Neighbor {
                key: 1 - i as u32,
                boid: them,
                distance: (them.pos - w.pos).length(),
            }];
            // The decided order: avoid, separate, then follow the path.
            let mut budget = w.car.budget(DT);
            if avoiding {
                budget.add(avoid_collisions(
                    w.pos,
                    &w.car,
                    &near,
                    CLEARANCE,
                    HORIZON,
                    Swerve::Full,
                ));
                budget.add(flock(w.pos, &w.car, &near, &APART).separation);
            }
            budget.add(match_velocity(&w.car, desired));
            w.pos += w.car.steer(budget.total(), DT) * DT;
            // The wall is from x = 96 to 112, and the doorway's centre line is y = 56.
            if w.pos.x > 96.0 - RADIUS && w.pos.x < 112.0 + RADIUS {
                out.off_centre = out.off_centre.max((w.pos.y - 56.0).abs());
            }
        }
    }
    out.arrived = [walkers[0].arrived, walkers[1].arrived];
    out
}

#[test]
fn without_avoidance_two_walkers_swapping_sides_walk_through_each_other() {
    // The control: the same walk with path following alone. They meet in the doorway.
    let plain = cross(false);
    assert!(plain.closest < 2.0 * RADIUS, "closest {}", plain.closest);
    assert_eq!(plain.arrived, [true, true]);
}

#[test]
fn two_walkers_through_a_door_never_overlap() {
    let walk = cross(true);
    assert!(
        walk.closest >= 2.0 * RADIUS,
        "they came within {} of each other",
        walk.closest
    );
    // Both still got where they were going, with no call for a new path on the way.
    assert_eq!(walk.arrived, [true, true], "after {} steps", walk.steps);
    assert_eq!(walk.repaths, 0);
    // And they stayed inside the doorway, which is 24 to each side of its centre line.
    assert!(
        walk.off_centre + RADIUS < 24.0,
        "{} off the centre line",
        walk.off_centre
    );
}

#[test]
fn the_walk_is_the_same_every_time() {
    let (a, b) = (cross(true), cross(true));
    assert_eq!(a.closest, b.closest);
    assert_eq!(a.steps, b.steps);
    assert_eq!(a.off_centre, b.off_centre);
}

// A shut door: the follower still asks for a new path.

const WALL: u32 = 1 << 0;
const WALKER: u32 = 1 << 1;

#[test]
fn a_repath_still_fires_when_the_door_is_shut() {
    // The walker's path runs along y = 56 from x = 24 to x = 184, planned while the door was
    // open. Now solid tiles fill the doorway and the wall: column 6 of 16-unit tiles, which is
    // x from 96 to 112, all the way down.
    let shut = TileMap::from_rows(
        IVec2::new(0, 0),
        IVec2::new(16, 16),
        &["......#......"; 7],
        WALL,
    );
    let solids = Solids::new(Vec::new(), Some(shut), 16);
    // An 8 by 8 actor centred on the path's start.
    let mut actor = Actor::new(IVec2::new(20, 52), IVec2::new(8, 8), WALKER, WALL);
    let centre = |actor: &Actor| actor.pos.as_vec2() + v(4.0, 4.0);
    let mut car = Vehicle::new(v(1.0, 0.0), 120.0, 30.0);
    let mut follower = Follower::new(vec![v(24.0, 56.0), v(184.0, 56.0)]);
    // Someone stands just beside the path on the way, close enough to be steered around.
    let bystander = other(9, v(60.0, 62.0), Vec2::ZERO);
    let mut avoided = false;
    let mut repath_at = None;
    for step in 0..600u32 {
        let pos = centre(&actor);
        let desired = match follower.update(pos, &FOLLOW) {
            Steer::Move(velocity) => velocity,
            Steer::Repath => {
                repath_at = Some(step);
                break;
            }
            Steer::Arrived => panic!("arrived through a shut door at step {step}"),
        };
        let near = [Neighbor {
            distance: (bystander.boid.pos - pos).length(),
            ..bystander
        }];
        let avoidance = avoid_collisions(pos, &car, &near, CLEARANCE, HORIZON, Swerve::Full);
        avoided |= avoidance != Vec2::ZERO;
        let mut budget = car.budget(DT);
        budget.add(avoidance);
        budget.add(flock(pos, &car, &near, &APART).separation);
        budget.add(match_velocity(&car, desired));
        // The game moves the actor by the vehicle's velocity, through M8.
        let velocity = car.steer(budget.total(), DT);
        actor.move_x(velocity.x * DT, &solids);
        actor.move_y(velocity.y * DT, &solids);
        assert!(!solids.collides(&actor.aabb(), WALL));
    }
    assert!(avoided, "the bystander was never steered around");
    let step = repath_at.expect("no repath in 600 steps");
    // The wall is reached after about 140 steps at half a unit a step; the follower then
    // waits its 30 blocked steps.
    assert!(step > 100 && step < 400, "repath at step {step}");
    // It stopped at the wall, short of it.
    assert!(actor.pos.x + 8 <= 96, "at x = {}", actor.pos.x);
    assert!(actor.pos.x + 8 > 80, "at x = {}", actor.pos.x);
}

// Fix 5 of the animals' jitter (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"):
// collision avoidance can swerve just hard enough.

fn eased(others: &[Neighbor<u32>]) -> Vec2 {
    avoid_collisions(Vec2::ZERO, &me(), others, 4.0, 3.0, Swerve::Eased)
}

/// The cause: the full swerve is top speed for a walker that would pass a hair inside the
/// clearance, and nothing for one exactly on it.
#[test]
fn a_full_swerve_jumps_from_nothing_to_top_speed_at_the_clearance() {
    assert_close(
        avoid(&[other(1, v(20.0, 3.9999), v(-5.0, 0.0))]),
        v(0.0, -5.0),
    );
    assert_eq!(avoid(&[other(1, v(20.0, 4.0), v(-5.0, 0.0))]), Vec2::ZERO);
}

#[test]
fn an_eased_swerve_clears_the_walker_by_the_nearest_approach() {
    // In 2 seconds it would pass 1 away: 3 short of the clearance, so 1.5 a second aside.
    assert_close(eased(&[other(1, v(20.0, 1.0), v(-5.0, 0.0))]), v(0.0, -1.5));
    assert_close(eased(&[other(1, v(20.0, -1.0), v(-5.0, 0.0))]), v(0.0, 1.5));
    // Dead on: the whole clearance in 2 seconds, to its own side.
    assert_close(eased(&[other(1, v(20.0, 0.0), v(-5.0, 0.0))]), v(0.0, 2.0));
    // A fifth of a second off it asks for 15 a second, and is cut to top speed.
    assert_close(eased(&[other(1, v(2.0, 1.0), v(-5.0, 0.0))]), v(0.0, -5.0));
    // A walker that grazes the clearance is hardly steered from, and one on it not at all.
    assert!(eased(&[other(1, v(20.0, 3.9999), v(-5.0, 0.0))]).length() < 1e-4);
    assert_eq!(eased(&[other(1, v(20.0, 4.0), v(-5.0, 0.0))]), Vec2::ZERO);
    // The crossing walker: the same directions as the full swerve, gentler.
    let crossing = [other(1, v(10.0, -12.0), v(0.0, 5.0))];
    let full = avoid(&crossing);
    let gentle = eased(&crossing);
    assert_close(gentle.normalized_or_zero(), full.normalized_or_zero());
    assert!(gentle.length() < full.length());
}
