//! M12 step 6: the path follower: a desired velocity toward the next waypoint, arrival, and a
//! repath after being blocked for a set number of steps.

mod path_common;

use engine_behavior::path::{FollowSettings, Follower, Steer, astar, smooth};
use engine_core::state_hash::state_hash;
use engine_core::vec::Vec2;
use path_common::grid;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

fn settings() -> FollowSettings {
    FollowSettings {
        speed: 60.0,
        arrive_radius: 1.0,
        waypoint_radius: 2.0,
        min_progress: 0.01,
        blocked_steps: 5,
    }
}

/// Moves by each step's velocity until the follower stops steering, at most `limit` steps.
fn walk(follower: &mut Follower, mut pos: Vec2, limit: u32) -> (Vec2, u32, Steer) {
    for step in 0..limit {
        match follower.update(pos, &settings()) {
            Steer::Move(v) => pos += v * DT,
            other => return (pos, step, other),
        }
    }
    (pos, limit, Steer::Move(Vec2::ZERO))
}

#[test]
fn a_scripted_walk_reaches_the_goal_around_a_wall() {
    let g = grid(&["........", "..####..", "........", "........"]);
    let path = astar(&g, g.index(0, 0), g.index(7, 3), 1000).unwrap();
    let points: Vec<Vec2> = smooth(&g, &path.nodes)
        .iter()
        .map(|&n| g.center(n, Vec2::ZERO, 16.0))
        .collect();
    let goal = *points.last().unwrap();
    let mut follower = Follower::new(points);
    let (pos, steps, end) = walk(&mut follower, Vec2::new(8.0, 8.0), 2_000);
    assert_eq!(end, Steer::Arrived);
    assert!((pos - goal).length() <= 1.0);
    assert!(steps > 0 && steps < 300, "{steps} steps");
    // The same walk again gives the same steps exactly.
    let mut again = Follower::new(follower.waypoints().to_vec());
    assert_eq!(
        walk(&mut again, Vec2::new(8.0, 8.0), 2_000),
        (pos, steps, end)
    );
}

#[test]
fn the_velocity_points_at_the_next_waypoint_at_speed() {
    let mut f = Follower::new(vec![Vec2::new(30.0, 40.0)]);
    assert_eq!(
        f.update(Vec2::ZERO, &settings()),
        Steer::Move(Vec2::new(36.0, 48.0))
    );
}

#[test]
fn waypoints_within_their_radius_are_passed() {
    let mut f = Follower::new(vec![
        Vec2::new(1.0, 0.0),
        Vec2::new(10.0, 0.0),
        Vec2::new(20.0, 0.0),
    ]);
    assert_eq!(
        f.update(Vec2::ZERO, &settings()),
        Steer::Move(Vec2::new(60.0, 0.0))
    );
    assert_eq!(f.next(), 1);
    f.update(Vec2::new(9.0, 0.0), &settings());
    assert_eq!(f.next(), 2);
    assert_eq!(f.update(Vec2::new(19.5, 0.0), &settings()), Steer::Arrived);
}

#[test]
fn a_blocked_agent_asks_for_a_repath_on_an_exact_step() {
    let mut f = Follower::new(vec![Vec2::new(100.0, 0.0)]);
    let stuck = Vec2::new(10.0, 0.0);
    let got: Vec<Steer> = (0..12).map(|_| f.update(stuck, &settings())).collect();
    let repaths: Vec<usize> = got
        .iter()
        .enumerate()
        .filter(|(_, s)| **s == Steer::Repath)
        .map(|(i, _)| i)
        .collect();
    // The first update sets the best distance; five more without progress ask for a repath,
    // and the count starts again.
    assert_eq!(repaths, [5, 11]);
}

#[test]
fn slow_progress_counts_as_blocked() {
    let mut f = Follower::new(vec![Vec2::new(100.0, 0.0)]);
    let mut x = 0.0;
    let mut repath_at = None;
    for step in 0..20 {
        if f.update(Vec2::new(x, 0.0), &settings()) == Steer::Repath {
            repath_at = Some(step);
            break;
        }
        x += 0.005;
    }
    assert_eq!(repath_at, Some(5));
}

#[test]
fn an_empty_follower_has_arrived() {
    assert_eq!(
        Follower::new(Vec::new()).update(Vec2::ZERO, &settings()),
        Steer::Arrived
    );
}

#[test]
fn the_follower_hashes_its_progress() {
    let mut a = Follower::new(vec![Vec2::new(5.0, 0.0), Vec2::new(50.0, 0.0)]);
    let b = a.clone();
    assert_eq!(state_hash(&a), state_hash(&b));
    a.update(Vec2::new(4.0, 0.0), &settings());
    assert_ne!(state_hash(&a), state_hash(&b));
}
