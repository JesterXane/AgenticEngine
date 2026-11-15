//! M13 step 10: the vehicle and the steering behaviours of Reynolds' "Steering Behaviors For
//! Autonomous Characters" ([P2] in the design document), each on a case worked by hand, and the
//! priority budget that combines them.
//!
//! Separation, cohesion and alignment need neighbours (step 11), and unaligned collision
//! avoidance comes with local avoidance (step 13).

use engine_behavior::Dice;
use engine_behavior::steer::{
    Budget, HeadingSettings, Obstacle, Swerve, Vehicle, Wander, WanderSettings, arrive,
    avoid_obstacles, evade, flee, match_velocity, pursue, seek, truncate, wander,
};
use engine_core::state_hash::state_hash;
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

#[track_caller]
fn assert_close(got: Vec2, want: Vec2) {
    assert!((got - want).length() <= 1e-12, "got {got:?}, want {want:?}");
}

/// A vehicle heading along +x at `velocity`, with a top speed of 5 and a top force of 10.
fn vehicle(velocity: Vec2) -> Vehicle {
    let mut car = Vehicle::new(v(1.0, 0.0), 10.0, 5.0);
    car.velocity = velocity;
    car
}

#[test]
fn truncate_shortens_only_what_is_too_long() {
    assert_eq!(truncate(v(3.0, 4.0), 10.0), v(3.0, 4.0));
    assert_eq!(truncate(v(3.0, 4.0), 5.0), v(3.0, 4.0));
    assert_eq!(truncate(v(6.0, 8.0), 5.0), v(3.0, 4.0));
    assert_eq!(truncate(v(0.0, 0.0), 5.0), v(0.0, 0.0));
    assert_eq!(truncate(v(6.0, 8.0), 0.0), v(0.0, 0.0));
}

#[test]
fn a_vehicle_starts_at_rest_with_its_heading() {
    let car = Vehicle::new(v(0.0, 2.0), 10.0, 5.0);
    assert_eq!(car.velocity, Vec2::ZERO);
    assert_eq!(car.heading, v(0.0, 1.0));
    assert_eq!(car.side(), v(-1.0, 0.0));
    assert_eq!(car.speed(), 0.0);
}

#[test]
fn a_step_adds_the_steering_to_the_velocity_and_turns_the_heading() {
    let mut car = vehicle(Vec2::ZERO);
    // Steering is a change of velocity: what is asked for is what is added, when it is within
    // what the vehicle can do in the step.
    assert_eq!(car.steer(v(1.0, 0.0), 0.5), v(1.0, 0.0));
    assert_eq!(car.steer(v(2.0, 4.0), 0.5), v(3.0, 4.0));
    assert_eq!(car.velocity, v(3.0, 4.0));
    assert_eq!(car.speed(), 5.0);
    assert_close(car.heading, v(0.6, 0.8));
    assert_close(car.side(), v(-0.8, 0.6));
}

#[test]
fn the_steering_is_cut_to_what_max_force_allows_in_the_step() {
    // A top force of 10 changes the velocity by at most 5 in half a second, 2.5 in a quarter.
    let mut car = vehicle(Vec2::ZERO);
    assert_eq!(car.steer(v(12.0, 16.0), 0.5), v(3.0, 4.0));
    let mut car = vehicle(Vec2::ZERO);
    assert_eq!(car.steer(v(12.0, 16.0), 0.25), v(1.5, 2.0));
    assert_eq!(car.budget(0.25).left(), 2.5);
}

#[test]
fn the_velocity_is_cut_to_max_speed() {
    let mut car = vehicle(v(3.0, 4.0));
    // Already at top speed: pushing on changes nothing.
    assert_eq!(car.steer(v(3.0, 4.0), 0.5), v(3.0, 4.0));
    // Pushing sideways turns it without going faster than 5.
    let turned = car.steer(v(-4.0, 3.0), 0.5);
    assert!((turned.length() - 5.0).abs() <= 1e-12, "{turned:?}");
    assert!(turned.x < 3.0 && turned.y > 4.0);
}

#[test]
fn a_stopped_vehicle_keeps_its_last_heading() {
    let mut car = vehicle(v(3.0, 4.0));
    car.heading = v(0.6, 0.8);
    assert_eq!(car.steer(v(-3.0, -4.0), 0.5), Vec2::ZERO);
    assert_eq!(car.heading, v(0.6, 0.8));
}

/// The jitter harvest-1621's motion log found (`DECISIONS.md`, 2026-11-15, "Track G, the
/// animals' jitter"): the plain step turns the heading to any velocity that isn't zero, so a
/// vehicle braking to a stop, or nudged a hair by its flock while standing, swings round.
#[test]
fn the_plain_heading_follows_even_a_tiny_velocity() {
    let mut car = vehicle(v(0.0, 0.0));
    car.steer(v(-1e-6, 0.0), 0.5);
    assert_eq!(car.heading, v(-1.0, 0.0));
}

#[test]
fn free_heading_settings_step_exactly_as_the_plain_step() {
    assert_eq!(HeadingSettings::default(), HeadingSettings::FREE);
    let steerings = [
        v(1.0, 0.0),
        v(2.0, 4.0),
        v(-30.0, 1.0),
        v(-1e-6, 0.0),
        v(0.0, -7.0),
        v(-3.0, -4.0),
    ];
    let mut plain = vehicle(v(1.0, 2.0));
    let mut free = plain;
    for s in steerings {
        assert_eq!(
            free.steer_with(s, 0.5, &HeadingSettings::FREE),
            plain.steer(s, 0.5)
        );
        assert_eq!(free, plain);
    }
}

#[test]
fn below_its_min_speed_the_heading_holds() {
    let slow = HeadingSettings {
        min_speed: 2.5,
        ..HeadingSettings::FREE
    };
    let mut car = vehicle(Vec2::ZERO);
    // Slower than 2.5: the velocity changes as ever, the heading stays along +x.
    assert_eq!(car.steer_with(v(-1.5, 1.0), 0.5, &slow), v(-1.5, 1.0));
    assert_eq!(car.heading, v(1.0, 0.0));
    // At 2.5 and faster it follows.
    assert_eq!(car.steer_with(v(0.0, 1.0), 0.5, &slow), v(-1.5, 2.0));
    assert_close(car.heading, v(-0.6, 0.8));
}

#[test]
fn a_turn_rate_turns_the_heading_at_most_that_fast() {
    use core::f64::consts::PI;
    // A quarter turn a second, steps of half a second: an eighth of a turn a step at most.
    let slow = HeadingSettings {
        turn_rate: PI / 2.0,
        ..HeadingSettings::FREE
    };
    let eighth = (0.5f64).sqrt();
    let mut car = vehicle(Vec2::ZERO);
    // The velocity goes straight up at once; the heading turns an eighth of a turn toward it.
    assert_eq!(car.steer_with(v(0.0, 4.0), 0.5, &slow), v(0.0, 4.0));
    assert_close(car.heading, v(eighth, eighth));
    assert!((car.heading.length() - 1.0).abs() <= 1e-12);
    // Within an eighth of the velocity, it meets it.
    car.steer_with(Vec2::ZERO, 0.5, &slow);
    assert_close(car.heading, v(0.0, 1.0));
    // Turning the other way round (clockwise from +y to +x) it turns the short way.
    car.steer_with(v(4.0, -4.0), 0.5, &slow);
    assert_close(car.heading, v(eighth, eighth));
    // Straight back the way it heads, it turns toward its side() (x toward y).
    let mut back = vehicle(Vec2::ZERO);
    back.steer_with(v(-4.0, 0.0), 0.5, &slow);
    assert_close(back.heading, v(eighth, eighth));
    // Turned round at 1/8 a step, a half turn takes four steps, never more than 1/8 each.
    let mut round = vehicle(Vec2::ZERO);
    round.velocity = v(-4.0, 0.0);
    let mut before = round.heading;
    for step in 0..4 {
        round.steer_with(Vec2::ZERO, 0.5, &slow);
        let turned = before.dot(round.heading);
        assert!(turned >= eighth - 1e-12, "step {step}: {turned}");
        before = round.heading;
    }
    assert_close(round.heading, v(-1.0, 0.0));
    // A rate that turns half a turn in the step or more turns at once.
    let quick = HeadingSettings {
        turn_rate: 2.0 * PI,
        ..HeadingSettings::FREE
    };
    let mut snap = vehicle(Vec2::ZERO);
    snap.steer_with(v(-4.0, 0.0), 0.5, &quick);
    assert_eq!(snap.heading, v(-1.0, 0.0));
    // A vehicle with no heading yet takes the velocity's at once.
    let mut new = Vehicle::new(Vec2::ZERO, 10.0, 5.0);
    new.steer_with(v(0.0, 3.0), 0.5, &slow);
    assert_eq!(new.heading, v(0.0, 1.0));
}

#[test]
fn a_turn_rate_of_nothing_never_turns_the_heading() {
    let fixed = HeadingSettings {
        turn_rate: 0.0,
        ..HeadingSettings::FREE
    };
    let mut car = vehicle(Vec2::ZERO);
    car.steer_with(v(0.0, 4.0), 0.5, &fixed);
    assert_eq!(car.heading, v(1.0, 0.0));
    assert_eq!(car.velocity, v(0.0, 4.0));
}

#[test]
fn the_same_steering_reaches_the_same_speed_at_any_step_size() {
    // One second of full steering, as 4 steps or as 64.
    for steps in [4u32, 64] {
        let mut car = Vehicle::new(v(1.0, 0.0), 2.0, 100.0);
        let dt = 1.0 / steps as f64;
        for _ in 0..steps {
            car.steer(v(50.0, 0.0), dt);
        }
        assert_eq!(car.velocity, v(2.0, 0.0), "{steps} steps");
    }
}
#[test]
fn seek_steers_from_the_velocity_toward_full_speed_at_the_target() {
    let car = vehicle(v(1.0, 0.0));
    // Desired velocity: 5 along (0.6, 0.8), which is (3, 4). Steering: desired - velocity.
    assert_close(seek(Vec2::ZERO, &car, v(30.0, 40.0)), v(2.0, 4.0));
    // The same from another place.
    assert_close(seek(v(10.0, 10.0), &car, v(40.0, 50.0)), v(2.0, 4.0));
    // On the target there is nowhere to go: it steers to a stop.
    assert_close(seek(v(7.0, 7.0), &car, v(7.0, 7.0)), v(-1.0, 0.0));
}

#[test]
fn flee_is_seek_turned_round() {
    let car = vehicle(v(1.0, 0.0));
    assert_close(flee(Vec2::ZERO, &car, v(30.0, 40.0)), v(-4.0, -4.0));
    // On top of the threat it runs the way it is heading.
    assert_close(flee(v(7.0, 7.0), &car, v(7.0, 7.0)), v(4.0, 0.0));
}

#[test]
fn pursuit_seeks_where_the_quarry_will_be() {
    let car = vehicle(Vec2::ZERO);
    // The quarry is 10 away moving up at 2. With c = 0.5 the look-ahead is T = D c = 5 seconds,
    // so the aim point is (10, 10).
    let force = pursue(Vec2::ZERO, &car, v(10.0, 0.0), v(0.0, 2.0), 0.5);
    assert_close(force, seek(Vec2::ZERO, &car, v(10.0, 10.0)));
    let diagonal = 5.0 / 2f64.sqrt();
    assert_close(force, v(diagonal, diagonal));
    // With no prediction it is plain seek.
    assert_close(
        pursue(Vec2::ZERO, &car, v(10.0, 0.0), v(0.0, 2.0), 0.0),
        v(5.0, 0.0),
    );
}

#[test]
fn evasion_flees_where_the_pursuer_will_be() {
    let car = vehicle(Vec2::ZERO);
    let force = evade(Vec2::ZERO, &car, v(10.0, 0.0), v(0.0, 2.0), 0.5);
    assert_close(force, flee(Vec2::ZERO, &car, v(10.0, 10.0)));
    let diagonal = 5.0 / 2f64.sqrt();
    assert_close(force, v(-diagonal, -diagonal));
}

#[test]
fn arrival_slows_inside_the_slowing_distance() {
    let car = vehicle(Vec2::ZERO);
    // Far away: full speed, as seek.
    assert_close(arrive(Vec2::ZERO, &car, v(30.0, 40.0), 20.0), v(3.0, 4.0));
    // At the slowing distance: still full speed.
    assert_close(arrive(Vec2::ZERO, &car, v(20.0, 0.0), 20.0), v(5.0, 0.0));
    // Half way in: half speed. A quarter of the way from the target: a quarter speed.
    assert_close(arrive(Vec2::ZERO, &car, v(10.0, 0.0), 20.0), v(2.5, 0.0));
    assert_close(arrive(Vec2::ZERO, &car, v(0.0, -5.0), 20.0), v(0.0, -1.25));
    // On the target the desired velocity is zero, so a moving vehicle brakes.
    let moving = vehicle(v(1.0, 2.0));
    assert_close(
        arrive(v(3.0, 3.0), &moving, v(3.0, 3.0), 20.0),
        v(-1.0, -2.0),
    );
    // With no slowing distance it is seek.
    assert_close(arrive(Vec2::ZERO, &car, v(10.0, 0.0), 0.0), v(5.0, 0.0));
}

#[test]
fn a_vehicle_arriving_stops_at_the_target_without_overshooting() {
    let mut car = vehicle(Vec2::ZERO);
    let target = v(40.0, 0.0);
    let mut pos = Vec2::ZERO;
    let dt = 1.0 / 60.0;
    let mut farthest: f64 = 0.0;
    for _ in 0..3_000 {
        let steering = arrive(pos, &car, target, 10.0);
        pos += car.steer(steering, dt) * dt;
        farthest = farthest.max(pos.x);
    }
    assert!((pos - target).length() < 0.01, "ended at {pos:?}");
    assert!(car.speed() < 0.01);
    assert!(farthest < 40.5, "overshot to {farthest}");
}

const WANDER: WanderSettings = WanderSettings {
    distance: 4.0,
    radius: 2.0,
    jitter: 0.25,
};

fn dice(entity: u32, step: u32) -> Dice {
    Dice {
        seed: 1621,
        entity,
        step,
    }
}

#[test]
fn wander_stays_on_a_circle_ahead_of_the_vehicle() {
    let car = vehicle(v(0.0, 1.0));
    let mut state = Wander::new();
    for step in 0..200 {
        let force = wander(&mut state, &car, &WANDER, dice(3, step));
        // The circle's centre is `distance` ahead; the force ends on the circle.
        let from_centre = force - car.heading * 4.0;
        assert!(
            (from_centre.length() - 2.0).abs() <= 1e-12,
            "step {step}: {force:?}"
        );
        assert!((state.offset.length() - 1.0).abs() <= 1e-12);
    }
}

#[test]
fn wander_moves_its_point_a_little_each_step() {
    let car = vehicle(v(1.0, 0.0));
    let mut state = Wander::new();
    wander(&mut state, &car, &WANDER, dice(3, 0));
    let mut moved = false;
    for step in 1..200 {
        let before = state.offset;
        wander(&mut state, &car, &WANDER, dice(3, step));
        // The displacement is at most the jitter on each axis, and with a jitter this small
        // putting the point back on the circle keeps the move within that.
        let change = (state.offset - before).length();
        assert!(
            change <= 0.25 * 2f64.sqrt() + 1e-12,
            "step {step}: {change}"
        );
        moved |= change > 0.0;
    }
    assert!(moved);
}

#[test]
fn wander_is_the_same_for_the_same_dice_and_differs_between_entities() {
    let car = vehicle(v(1.0, 0.0));
    let run = |entity: u32| {
        let mut state = Wander::new();
        let forces: Vec<Vec2> = (0..50)
            .map(|step| wander(&mut state, &car, &WANDER, dice(entity, step)))
            .collect();
        (forces, state)
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3).0, run(4).0);
    assert_ne!(state_hash(&run(3).1), state_hash(&run(4).1));
    assert_eq!(state_hash(&run(3).1), state_hash(&run(3).1));
}

/// A vehicle of radius 1 at the origin moving along +x at speed 5, looking 2 seconds (10
/// units) ahead.
fn avoid(obstacles: &[Obstacle]) -> Vec2 {
    avoid_obstacles(
        Vec2::ZERO,
        &vehicle(v(5.0, 0.0)),
        1.0,
        2.0,
        obstacles,
        Swerve::Full,
    )
}

fn rock(x: f64, y: f64, radius: f64) -> Obstacle {
    Obstacle {
        center: v(x, y),
        radius,
    }
}

#[test]
fn an_obstacle_in_the_corridor_ahead_is_steered_away_from_sideways() {
    // Its centre is to the left (+y), so the steering is to the right, at top speed sideways,
    // which the budget cuts to what the vehicle can do.
    assert_eq!(avoid(&[rock(6.0, 0.5, 1.0)]), v(0.0, -5.0));
    // And the mirror image.
    assert_eq!(avoid(&[rock(6.0, -0.5, 1.0)]), v(0.0, 5.0));
    // Dead ahead there is no side to prefer: it goes left.
    assert_eq!(avoid(&[rock(6.0, 0.0, 1.0)]), v(0.0, 5.0));
}

#[test]
fn obstacles_out_of_the_corridor_are_ignored() {
    // Beside the corridor: the gap between the circles is open (touching doesn't count).
    assert_eq!(avoid(&[rock(6.0, 2.0, 1.0)]), Vec2::ZERO);
    assert_eq!(avoid(&[rock(6.0, 1.9, 1.0)]), v(0.0, -5.0));
    // Past the end of the corridor: its near side is first touched 11 units ahead.
    assert_eq!(avoid(&[rock(13.0, 0.0, 1.0)]), Vec2::ZERO);
    assert_eq!(avoid(&[rock(11.5, 0.0, 1.0)]), v(0.0, 5.0));
    // Behind.
    assert_eq!(avoid(&[rock(-6.0, 0.0, 1.0)]), Vec2::ZERO);
    // Nothing at all.
    assert_eq!(avoid(&[]), Vec2::ZERO);
}

#[test]
fn the_obstacle_met_first_is_the_one_avoided() {
    let near_left = rock(4.0, 0.5, 1.0);
    let far_right = rock(8.0, -0.5, 1.0);
    assert_eq!(avoid(&[far_right, near_left]), v(0.0, -5.0));
    assert_eq!(avoid(&[near_left, far_right]), v(0.0, -5.0));
    // A big one farther off whose edge is met sooner counts as nearer.
    let big_right = rock(9.0, -0.5, 6.0);
    assert_eq!(avoid(&[near_left, big_right]), v(0.0, 5.0));
}

#[test]
fn a_stopped_vehicle_avoids_only_what_it_already_touches() {
    let stopped = vehicle(Vec2::ZERO);
    let ahead = [rock(6.0, 0.5, 1.0)];
    assert_eq!(
        avoid_obstacles(Vec2::ZERO, &stopped, 1.0, 2.0, &ahead, Swerve::Full),
        Vec2::ZERO
    );
    let touching = [rock(1.5, 0.5, 1.0)];
    assert_eq!(
        avoid_obstacles(Vec2::ZERO, &stopped, 1.0, 2.0, &touching, Swerve::Full),
        v(0.0, -5.0)
    );
}

#[test]
fn matching_a_velocity_steers_by_the_difference() {
    let car = vehicle(v(1.0, 2.0));
    assert_eq!(match_velocity(&car, v(4.0, 0.0)), v(3.0, -2.0));
    assert_eq!(match_velocity(&car, v(1.0, 2.0)), Vec2::ZERO);
}

#[test]
fn the_budget_is_filled_in_priority_order() {
    let mut budget = Budget::new(10.0);
    assert_eq!(budget.left(), 10.0);
    // The first force fits whole.
    assert!(budget.add(v(6.0, 0.0)));
    assert_eq!((budget.total(), budget.left()), (v(6.0, 0.0), 4.0));
    // The second wants 8 but only 4 is left: it gets half of itself.
    assert!(!budget.add(v(0.0, 8.0)));
    assert_eq!((budget.total(), budget.left()), (v(6.0, 4.0), 0.0));
    // Nothing later gets any.
    assert!(!budget.add(v(-100.0, -100.0)));
    assert_eq!(budget.total(), v(6.0, 4.0));
    assert!(budget.is_spent());
}

#[test]
fn a_higher_priority_is_never_cancelled_by_a_lower_one() {
    // Avoidance uses the whole budget; fleeing straight back into the obstacle gets none. A
    // weighted sum of the two would be zero.
    let mut budget = Budget::new(10.0);
    budget.add(v(10.0, 0.0));
    budget.add(v(-10.0, 0.0));
    assert_eq!(budget.total(), v(10.0, 0.0));
    // With budget to spare the lower one does act, up to what is left.
    let mut budget = Budget::new(10.0);
    budget.add(v(4.0, 0.0));
    budget.add(v(-10.0, 0.0));
    assert_eq!(budget.total(), v(-2.0, 0.0));
}

#[test]
fn the_total_never_exceeds_the_budget_and_idle_behaviours_cost_nothing() {
    let mut budget = Budget::new(10.0);
    assert!(budget.add(Vec2::ZERO));
    assert_eq!(budget.left(), 10.0);
    for force in [v(3.0, 4.0), v(-1.0, 2.0), v(0.5, -7.0), v(9.0, 9.0)] {
        budget.add(force);
        assert!(budget.total().length() <= 10.0 + 1e-12);
    }
    assert!(budget.is_spent());
    // A budget of nothing gives nothing.
    let mut none = Budget::new(0.0);
    assert!(!none.add(v(1.0, 0.0)));
    assert_eq!(none.total(), Vec2::ZERO);
}

#[test]
fn a_vehicle_hashes_its_velocity_heading_and_limits() {
    let a = vehicle(v(1.0, 2.0));
    assert_eq!(state_hash(&a), state_hash(&vehicle(v(1.0, 2.0))));
    let mut b = a;
    b.velocity = v(1.0, 2.5);
    let mut c = a;
    c.heading = v(0.0, 1.0);
    let mut d = a;
    d.max_force = 11.0;
    let mut e = a;
    e.max_speed = 6.0;
    let hashes = [a, b, c, d, e].map(|x| state_hash(&x));
    for i in 0..hashes.len() {
        for j in 0..i {
            assert_ne!(hashes[i], hashes[j], "{i} and {j}");
        }
    }
}

// Fix 5 of the animals' jitter (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"):
// obstacle avoidance can swerve just hard enough.

fn eased(obstacles: &[Obstacle]) -> Vec2 {
    avoid_obstacles(
        Vec2::ZERO,
        &vehicle(v(5.0, 0.0)),
        1.0,
        2.0,
        obstacles,
        Swerve::Eased,
    )
}

/// The cause: the full swerve is top speed for an obstacle that only just reaches the corridor,
/// and nothing for one a hair farther out, so a walker on that edge jerks aside and back.
#[test]
fn a_full_swerve_jumps_from_nothing_to_top_speed_at_the_corridors_edge() {
    assert_eq!(avoid(&[rock(6.0, 1.9999, 1.0)]), v(0.0, -5.0));
    assert_eq!(avoid(&[rock(6.0, 2.0, 1.0)]), Vec2::ZERO);
    assert_eq!(Swerve::default(), Swerve::Full);
}

#[test]
fn an_eased_swerve_clears_the_obstacle_by_the_time_it_is_met() {
    // Its centre 0.5 to the left: the centre line has 2 - 0.5 = 1.5 to move aside, and the
    // corridor meets it 6 - sqrt(2^2 - 0.5^2) ahead, which at 5 a second is that over 5.
    let met = 6.0 - (3.75f64).sqrt();
    let want = 1.5 / (met / 5.0);
    assert_close(eased(&[rock(6.0, 0.5, 1.0)]), v(0.0, -want));
    assert_close(eased(&[rock(6.0, -0.5, 1.0)]), v(0.0, want));
    // Dead ahead it still goes left, with the whole reach to clear.
    let met = 6.0 - 2.0;
    assert_close(eased(&[rock(6.0, 0.0, 1.0)]), v(0.0, 2.0 / (met / 5.0)));
    // Close ahead it asks for more than top speed, and is cut to it.
    assert_close(eased(&[rock(2.5, 0.0, 1.0)]), v(0.0, 5.0));
    // Already in its way (the corridor meets it at or behind the vehicle): top speed.
    let stopped = vehicle(Vec2::ZERO);
    assert_eq!(
        avoid_obstacles(
            Vec2::ZERO,
            &stopped,
            1.0,
            2.0,
            &[rock(1.5, 0.5, 1.0)],
            Swerve::Eased
        ),
        v(0.0, -5.0)
    );
    // What isn't in the corridor is still left alone.
    assert_eq!(eased(&[rock(6.0, 2.0, 1.0)]), Vec2::ZERO);
    assert_eq!(eased(&[rock(13.0, 0.0, 1.0)]), Vec2::ZERO);
}

#[test]
fn an_eased_swerve_falls_to_nothing_at_the_corridors_edge() {
    assert!(eased(&[rock(6.0, 1.9999, 1.0)]).length() < 1e-3);
    // Moving the obstacle in from the edge, the swerve grows smoothly: no step bigger than
    // a small part of top speed for a hundredth of a unit.
    let mut before = 0.0;
    for i in 0..200 {
        let lateral = 2.0 - f64::from(i) * 0.01;
        let now = eased(&[rock(6.0, lateral, 1.0)]).length();
        assert!(now - before < 0.05, "at {lateral}: {before} to {now}");
        before = now;
    }
}
