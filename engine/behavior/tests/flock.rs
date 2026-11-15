//! M13 step 11: neighbours and flocking. A flock member steers by its k nearest neighbours
//! within a radius (topological neighbours, [P19] in the design document), found through the
//! physics crate's actor grid, with Reynolds' separation, alignment and cohesion ([P1], [P2]).
//! A herd follows a lead animal ([P2]'s leader following).

use engine_behavior::Dice;
use engine_behavior::steer::{
    Boid, FlockSettings, LeaderSettings, Neighbor, STARLING_NEIGHBORS, Swerve, Vehicle, Wander,
    WanderSettings, arrive, flock, follow_leader, nearest, wander,
};
use engine_core::rng::Pcg32;
use engine_core::vec::{IVec2, Vec2};
use engine_physics::{Aabb, ActorGrid};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const BIRD: u32 = 1 << 0;
const DEER: u32 = 1 << 1;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

#[track_caller]
fn assert_close(got: Vec2, want: Vec2) {
    assert!((got - want).length() <= 1e-12, "got {got:?}, want {want:?}");
}

fn boid(x: f64, y: f64) -> Boid {
    Boid {
        pos: v(x, y),
        velocity: Vec2::ZERO,
        heading: v(1.0, 0.0),
    }
}

/// An animal's box on the grid: 8 units square around its position.
fn body(pos: Vec2) -> Aabb {
    Aabb::new(
        IVec2::new(pos.x.floor() as i32 - 4, pos.y.floor() as i32 - 4),
        IVec2::new(8, 8),
    )
}

fn field() -> ActorGrid<u32> {
    ActorGrid::new(Aabb::new(IVec2::new(0, 0), IVec2::new(1000, 1000)), 50)
}

/// A grid holding `boids` (key = index), inserted in `order`.
fn grid_of(boids: &[Boid], layers: &[u32], order: &[usize]) -> ActorGrid<u32> {
    let mut grid = field();
    for &i in order {
        grid.insert(i as u32, body(boids[i].pos), layers[i]);
    }
    grid
}

/// The reference: every other boid on the mask within the radius, by distance then key, cut
/// to `k`.
fn brute(
    boids: &[Boid],
    layers: &[u32],
    mask: u32,
    me: usize,
    radius: f64,
    k: usize,
) -> Vec<(u32, f64)> {
    let mut found: Vec<(u32, f64)> = (0..boids.len())
        .filter(|&i| i != me && layers[i] & mask != 0)
        .map(|i| (i as u32, (boids[i].pos - boids[me].pos).length()))
        .filter(|&(_, d)| d <= radius)
        .collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    found.truncate(k);
    found
}

fn keys_and_distances(neighbors: &[Neighbor<u32>]) -> Vec<(u32, f64)> {
    neighbors.iter().map(|n| (n.key, n.distance)).collect()
}

fn random_flock(rng: &mut Pcg32, count: usize) -> (Vec<Boid>, Vec<u32>) {
    let boids = (0..count)
        .map(|_| {
            // Some on whole coordinates, so equal distances happen.
            let whole = rng.below(4) == 0;
            let coordinate = |rng: &mut Pcg32| {
                let x = rng.range_f64(-20.0, 1020.0);
                if whole { (x / 10.0).floor() * 10.0 } else { x }
            };
            let x = coordinate(rng);
            let y = coordinate(rng);
            boid(x, y)
        })
        .collect();
    let layers = (0..count)
        .map(|_| if rng.below(5) == 0 { DEER } else { BIRD })
        .collect();
    (boids, layers)
}

#[test]
fn the_k_nearest_equal_brute_force() {
    let mut rng = Pcg32::new(1621, 11);
    for case in 0..200 {
        let count = 2 + rng.below(120) as usize;
        let (boids, layers) = random_flock(&mut rng, count);
        let order: Vec<usize> = (0..count).collect();
        let grid = grid_of(&boids, &layers, &order);
        for _ in 0..10 {
            let me = rng.below(count as u32) as usize;
            let radius = rng.range_f64(0.0, 300.0);
            let k = rng.below(12) as usize;
            let mask = [BIRD, DEER, BIRD | DEER][rng.below(3) as usize];
            let got = nearest(&grid, mask, me as u32, boids[me].pos, radius, k, |key| {
                Some(boids[key as usize])
            });
            assert_eq!(
                keys_and_distances(&got),
                brute(&boids, &layers, mask, me, radius, k),
                "case {case}: boid {me} of {count}, radius {radius}, k {k}, mask {mask}"
            );
            for n in &got {
                assert_eq!(n.boid, boids[n.key as usize]);
            }
        }
    }
}

#[test]
fn inserting_in_a_shuffled_order_gives_identical_results() {
    let mut rng = Pcg32::new(1621, 12);
    for _ in 0..50 {
        let count = 2 + rng.below(80) as usize;
        let (boids, layers) = random_flock(&mut rng, count);
        let order: Vec<usize> = (0..count).collect();
        let mut shuffled = order.clone();
        for i in (1..count).rev() {
            shuffled.swap(i, rng.below(i as u32 + 1) as usize);
        }
        let a = grid_of(&boids, &layers, &order);
        let b = grid_of(&boids, &layers, &shuffled);
        for me in 0..count {
            let find = |grid: &ActorGrid<u32>| {
                nearest(
                    grid,
                    BIRD | DEER,
                    me as u32,
                    boids[me].pos,
                    150.0,
                    7,
                    |key| Some(boids[key as usize]),
                )
            };
            assert_eq!(find(&a), find(&b));
        }
    }
}

#[test]
fn equal_distances_go_to_the_smaller_key() {
    // Four neighbours all exactly 10 away, and one nearer.
    let boids = [
        boid(500.0, 500.0),
        boid(510.0, 500.0),
        boid(500.0, 510.0),
        boid(490.0, 500.0),
        boid(500.0, 490.0),
        boid(503.0, 504.0),
    ];
    let layers = [BIRD; 6];
    // Inserted backwards, to show the order isn't what decides.
    let grid = grid_of(&boids, &layers, &[5, 4, 3, 2, 1, 0]);
    let got = nearest(&grid, BIRD, 0, boids[0].pos, 10.0, 3, |key| {
        Some(boids[key as usize])
    });
    assert_eq!(keys_and_distances(&got), [(5, 5.0), (1, 10.0), (2, 10.0)]);
}

#[test]
fn the_radius_includes_its_edge_and_the_search_leaves_out_the_searcher() {
    let boids = [boid(100.0, 100.0), boid(130.0, 140.0), boid(131.0, 140.0)];
    let layers = [BIRD; 3];
    let grid = grid_of(&boids, &layers, &[0, 1, 2]);
    let find = |radius: f64, k: usize| {
        keys_and_distances(&nearest(&grid, BIRD, 0, boids[0].pos, radius, k, |key| {
            Some(boids[key as usize])
        }))
    };
    // Exactly 50 away is inside a radius of 50.
    assert_eq!(find(50.0, 7), [(1, 50.0)]);
    assert_eq!(find(49.9, 7), []);
    assert_eq!(find(60.0, 7).len(), 2);
    // k = 0 asks for nobody.
    assert_eq!(find(60.0, 0), []);
    // A radius that makes no sense finds nobody.
    assert_eq!(find(-1.0, 7), []);
    assert_eq!(find(f64::NAN, 7), []);
}

#[test]
fn a_neighbour_the_game_no_longer_knows_is_skipped() {
    let boids = [boid(100.0, 100.0), boid(110.0, 100.0), boid(120.0, 100.0)];
    let grid = grid_of(&boids, &[BIRD; 3], &[0, 1, 2]);
    let got = nearest(&grid, BIRD, 0, boids[0].pos, 50.0, 7, |key| {
        (key != 1).then(|| boids[key as usize])
    });
    assert_eq!(keys_and_distances(&got), [(2, 20.0)]);
}

#[test]
fn a_crowd_costs_no_more_than_k_neighbours() {
    // 400 birds in a 20 by 20 block, 3 apart: every bird has far more than 7 within reach.
    let boids: Vec<Boid> = (0..400)
        .map(|i| boid(300.0 + 3.0 * (i % 20) as f64, 300.0 + 3.0 * (i / 20) as f64))
        .collect();
    let layers = vec![BIRD; 400];
    let order: Vec<usize> = (0..400).collect();
    let grid = grid_of(&boids, &layers, &order);
    assert_eq!(STARLING_NEIGHBORS, 7);
    for me in [0usize, 137, 210, 399] {
        let got = nearest(
            &grid,
            BIRD,
            me as u32,
            boids[me].pos,
            40.0,
            STARLING_NEIGHBORS as usize,
            |key| Some(boids[key as usize]),
        );
        assert_eq!(got.len(), 7);
        assert_eq!(
            keys_and_distances(&got),
            brute(&boids, &layers, BIRD, me, 40.0, 7)
        );
    }
}

// Flocking steering.

fn settings() -> FlockSettings {
    FlockSettings {
        radius: 50.0,
        neighbors: STARLING_NEIGHBORS,
        personal_space: 50.0,
        separation: 1.0,
        alignment: 1.0,
        cohesion: 1.0,
        separation_fades: false,
    }
}

fn neighbor(key: u32, me: Vec2, pos: Vec2, velocity: Vec2) -> Neighbor<u32> {
    Neighbor {
        key,
        boid: Boid {
            pos,
            velocity,
            heading: v(1.0, 0.0),
        },
        distance: (pos - me).length(),
    }
}

fn bird(velocity: Vec2) -> Vehicle {
    let mut bird = Vehicle::new(v(1.0, 0.0), 10.0, 5.0);
    bird.velocity = velocity;
    bird
}

#[test]
fn alone_a_flock_member_steers_nowhere() {
    let f = flock::<u32>(v(3.0, 3.0), &bird(v(1.0, 0.0)), &[], &settings());
    assert_eq!(f.separation, Vec2::ZERO);
    assert_eq!(f.alignment, Vec2::ZERO);
    assert_eq!(f.cohesion, Vec2::ZERO);
    assert_eq!(f.together(), Vec2::ZERO);
}

#[test]
fn separation_pushes_away_from_each_neighbour_harder_the_nearer_it_is() {
    let me = Vec2::ZERO;
    let car = bird(Vec2::ZERO);
    let s = settings();
    // One neighbour 2 to the right: a unit push to the left, weighted 1/r.
    let one = [neighbor(1, me, v(2.0, 0.0), Vec2::ZERO)];
    assert_close(flock(me, &car, &one, &s).separation, v(-0.5, 0.0));
    // Twice as far: half the push.
    let far = [neighbor(1, me, v(4.0, 0.0), Vec2::ZERO)];
    assert_close(flock(me, &car, &far, &s).separation, v(-0.25, 0.0));
    // The pushes add up.
    let two = [
        neighbor(1, me, v(2.0, 0.0), Vec2::ZERO),
        neighbor(2, me, v(0.0, 4.0), Vec2::ZERO),
    ];
    assert_close(flock(me, &car, &two, &s).separation, v(-0.5, -0.25));
    // Neighbours on opposite sides cancel.
    let both = [
        neighbor(1, me, v(2.0, 0.0), Vec2::ZERO),
        neighbor(2, me, v(-2.0, 0.0), Vec2::ZERO),
    ];
    assert_close(flock(me, &car, &both, &s).separation, Vec2::ZERO);
    // The weight scales it.
    let strong = FlockSettings {
        separation: 6.0,
        ..settings()
    };
    assert_close(flock(me, &car, &one, &strong).separation, v(-3.0, 0.0));
    // A neighbour on the very same spot gives no direction to push in.
    let same = [neighbor(1, me, me, Vec2::ZERO)];
    assert_eq!(flock(me, &car, &same, &s).separation, Vec2::ZERO);
}

/// The jitter harvest-1621's motion log found (`DECISIONS.md`, 2026-11-15, "Track G, the
/// animals' jitter"): plain separation pushes `1/r` right up to the edge of personal space and
/// nothing past it, so a member on that edge is pushed off and pulled back every step.
#[test]
fn plain_separation_stops_dead_at_the_edge_of_personal_space() {
    let me = Vec2::ZERO;
    let car = bird(Vec2::ZERO);
    let s = settings();
    let inside = [neighbor(1, me, v(49.999, 0.0), Vec2::ZERO)];
    let edge = [neighbor(1, me, v(50.0, 0.0), Vec2::ZERO)];
    // Just inside: almost 1/50 of a push. On the edge: none.
    assert!(flock(me, &car, &inside, &s).separation.length() > 0.0199);
    assert_eq!(flock(me, &car, &edge, &s).separation, Vec2::ZERO);
}

#[test]
fn fading_separation_falls_to_nothing_at_the_edge_of_personal_space() {
    let me = Vec2::ZERO;
    let car = bird(Vec2::ZERO);
    let s = FlockSettings {
        separation_fades: true,
        ..settings()
    };
    // The push is the weight times (1/r - 1/personal space): from 2 away, 1/2 - 1/50.
    let one = [neighbor(1, me, v(2.0, 0.0), Vec2::ZERO)];
    assert_close(flock(me, &car, &one, &s).separation, v(-0.48, 0.0));
    // From 25 away, 1/25 - 1/50: half of plain separation's push there.
    let mid = [neighbor(1, me, v(0.0, 25.0), Vec2::ZERO)];
    assert_close(flock(me, &car, &mid, &s).separation, v(0.0, -0.02));
    // The weight scales it, and the pushes add up.
    let strong = FlockSettings {
        separation: 6.0,
        ..s
    };
    assert_close(
        flock(me, &car, &one, &strong).separation,
        v(-0.48 * 6.0, 0.0),
    );
    let two = [
        neighbor(1, me, v(2.0, 0.0), Vec2::ZERO),
        neighbor(2, me, v(0.0, 25.0), Vec2::ZERO),
    ];
    assert_close(flock(me, &car, &two, &s).separation, v(-0.48, -0.02));
    // Near the edge it is nearly nothing, on it nothing, so there is no step to sit on.
    let inside = [neighbor(1, me, v(49.999, 0.0), Vec2::ZERO)];
    let edge = [neighbor(1, me, v(50.0, 0.0), Vec2::ZERO)];
    assert!(flock(me, &car, &inside, &s).separation.length() < 1e-6);
    assert_eq!(flock(me, &car, &edge, &s).separation, Vec2::ZERO);
    // It still never pushes toward a neighbour, and the same spot still gives no direction.
    for step in 1..500 {
        let d = f64::from(step) * 0.1;
        let at = [neighbor(1, me, v(d, 0.0), Vec2::ZERO)];
        assert!(flock(me, &car, &at, &s).separation.x <= 0.0, "at {d}");
    }
    let same = [neighbor(1, me, me, Vec2::ZERO)];
    assert_eq!(flock(me, &car, &same, &s).separation, Vec2::ZERO);
}

#[test]
fn alignment_steers_toward_the_neighbours_average_velocity() {
    let me = Vec2::ZERO;
    let car = bird(v(1.0, 0.0));
    let two = [
        neighbor(1, me, v(5.0, 0.0), v(2.0, 2.0)),
        neighbor(2, me, v(0.0, 5.0), v(4.0, 0.0)),
    ];
    // The average is (3, 1); the steering is the difference from our (1, 0).
    assert_close(flock(me, &car, &two, &settings()).alignment, v(2.0, 1.0));
    let half = FlockSettings {
        alignment: 0.5,
        ..settings()
    };
    assert_close(flock(me, &car, &two, &half).alignment, v(1.0, 0.5));
}

#[test]
fn cohesion_steers_toward_the_neighbours_average_position() {
    let me = v(1.0, 1.0);
    let car = bird(v(1.0, 0.0));
    let two = [
        neighbor(1, me, v(10.0, 0.0), Vec2::ZERO),
        neighbor(2, me, v(0.0, 10.0), Vec2::ZERO),
    ];
    // The centre is (5, 5), which is (4, 4) from here.
    let f = flock(me, &car, &two, &settings());
    assert_close(f.cohesion, v(4.0, 4.0));
    let quarter = FlockSettings {
        cohesion: 0.25,
        ..settings()
    };
    assert_close(flock(me, &car, &two, &quarter).cohesion, v(1.0, 1.0));
    // Alignment and cohesion together are the "flock" entry of the priority order.
    assert_close(f.together(), f.alignment + f.cohesion);
}

#[test]
fn separation_counts_only_neighbours_inside_the_personal_space() {
    let me = Vec2::ZERO;
    let car = bird(Vec2::ZERO);
    let s = FlockSettings {
        personal_space: 3.0,
        ..settings()
    };
    let two = [
        neighbor(1, me, v(2.0, 0.0), v(4.0, 0.0)),
        neighbor(2, me, v(0.0, 4.0), v(4.0, 0.0)),
    ];
    let f = flock(me, &car, &two, &s);
    // Only the one 2 away pushes; the edge itself is outside.
    assert_close(f.separation, v(-0.5, 0.0));
    let edge = [neighbor(1, me, v(3.0, 0.0), Vec2::ZERO)];
    assert_eq!(flock(me, &car, &edge, &s).separation, Vec2::ZERO);
    // Both still count for alignment and cohesion.
    assert_close(f.alignment, v(4.0, 0.0));
    assert_close(f.cohesion, v(1.0, 2.0));
}

#[test]
fn the_settings_find_their_own_neighbours() {
    let boids: Vec<Boid> = (0..12)
        .map(|i| boid(500.0 + 10.0 * i as f64, 500.0))
        .collect();
    let layers = vec![BIRD; 12];
    let order: Vec<usize> = (0..12).collect();
    let grid = grid_of(&boids, &layers, &order);
    let s = settings();
    let got = s.nearest(&grid, BIRD, 0, boids[0].pos, |key| {
        Some(boids[key as usize])
    });
    // Within 50 there are five; with a radius of 500 the seven nearest.
    assert_eq!(
        keys_and_distances(&got),
        [(1, 10.0), (2, 20.0), (3, 30.0), (4, 40.0), (5, 50.0)]
    );
    let wide = FlockSettings {
        radius: 500.0,
        ..settings()
    };
    let got = wide.nearest(&grid, BIRD, 0, boids[0].pos, |key| {
        Some(boids[key as usize])
    });
    assert_eq!(got.len(), 7);
    assert_eq!(got[6].key, 7);
}

#[test]
fn with_alignment_a_scattered_flock_comes_to_fly_one_way() {
    // 30 birds with random velocities, each steering by alignment alone toward the average of
    // all the others as they were at the start of the step. Every new velocity then lies
    // between the bird's old one and that average, so the velocities can only close in.
    let mut rng = Pcg32::new(1621, 13);
    let s = FlockSettings {
        radius: 2_000.0,
        neighbors: 29,
        personal_space: 0.0,
        separation: 0.0,
        alignment: 1.0,
        cohesion: 0.0,
        separation_fades: false,
    };
    let mut birds: Vec<(Vec2, Vehicle)> = (0..30)
        .map(|_| {
            let pos = v(rng.range_f64(400.0, 600.0), rng.range_f64(400.0, 600.0));
            let mut car = Vehicle::new(v(1.0, 0.0), 40.0, 20.0);
            car.velocity = v(rng.range_f64(-10.0, 10.0), rng.range_f64(-10.0, 10.0));
            (pos, car)
        })
        .collect();
    let disorder = |birds: &[(Vec2, Vehicle)]| {
        let mut mean = Vec2::ZERO;
        for (_, car) in birds {
            mean += car.velocity;
        }
        mean = mean / birds.len() as f64;
        birds
            .iter()
            .map(|(_, car)| (car.velocity - mean).length())
            .fold(0.0, f64::max)
    };
    assert!(disorder(&birds) > 5.0);
    let dt = 1.0 / 60.0;
    for _ in 0..600 {
        let before: Vec<Boid> = birds.iter().map(|(pos, car)| Boid::of(*pos, car)).collect();
        let mut grid = ActorGrid::new(
            Aabb::new(IVec2::new(-1000, -1000), IVec2::new(3000, 3000)),
            100,
        );
        for (i, b) in before.iter().enumerate() {
            grid.insert(i as u32, body(b.pos), BIRD);
        }
        for (i, (pos, car)) in birds.iter_mut().enumerate() {
            let near = s.nearest(&grid, BIRD, i as u32, *pos, |key| {
                Some(before[key as usize])
            });
            assert_eq!(near.len(), 29);
            let f = flock(*pos, car, &near, &s);
            let mut budget = car.budget(dt);
            budget.add(f.separation);
            budget.add(f.together());
            *pos += car.steer(budget.total(), dt) * dt;
        }
    }
    assert!(disorder(&birds) < 1e-6, "disorder {}", disorder(&birds));
}

// Herds: leader and followers.

const HERD: LeaderSettings = LeaderSettings {
    behind: 10.0,
    slowing_distance: 20.0,
    clear_ahead: 30.0,
    clear_half_width: 5.0,
    gain: 1.0,
    swerve: Swerve::Full,
};

/// A lead doe at (100, 100) walking along +x.
fn doe() -> Boid {
    Boid {
        pos: v(100.0, 100.0),
        velocity: v(3.0, 0.0),
        heading: v(1.0, 0.0),
    }
}

#[test]
fn a_follower_arrives_at_a_point_behind_the_leader() {
    let car = bird(Vec2::ZERO);
    // The point is (90, 100). From far behind it is full speed toward it.
    assert_close(
        follow_leader(v(30.0, 20.0), &car, &doe(), &HERD),
        arrive(v(30.0, 20.0), &car, v(90.0, 100.0), 20.0),
    );
    assert_close(
        follow_leader(v(30.0, 20.0), &car, &doe(), &HERD),
        v(3.0, 4.0),
    );
    // Close to the point it slows, and on it it stops.
    assert_close(
        follow_leader(v(80.0, 100.0), &car, &doe(), &HERD),
        v(2.5, 0.0),
    );
    assert_close(
        follow_leader(v(90.0, 100.0), &bird(v(1.0, 1.0)), &doe(), &HERD),
        v(-1.0, -1.0),
    );
    // Beside the leader, outside the strip ahead of it, it still makes for the point behind.
    assert_close(
        follow_leader(v(110.0, 106.0), &car, &doe(), &HERD),
        arrive(v(110.0, 106.0), &car, v(90.0, 100.0), 20.0),
    );
}

#[test]
fn a_follower_in_the_leaders_way_steps_aside() {
    let car = bird(Vec2::ZERO);
    // In the strip ahead of the leader, left of its line: out to the left at top speed.
    assert_eq!(
        follow_leader(v(110.0, 102.0), &car, &doe(), &HERD),
        v(0.0, 5.0)
    );
    assert_eq!(
        follow_leader(v(110.0, 98.0), &car, &doe(), &HERD),
        v(0.0, -5.0)
    );
    // Exactly on its line: to the leader's side().
    assert_eq!(
        follow_leader(v(110.0, 100.0), &car, &doe(), &HERD),
        v(0.0, 5.0)
    );
    // It is sideways steering whatever the follower's own velocity, as with an obstacle.
    assert_eq!(
        follow_leader(v(110.0, 102.0), &bird(v(1.0, 1.0)), &doe(), &HERD),
        v(0.0, 5.0)
    );
    // Past the end of the strip it is a follower again.
    assert_close(
        follow_leader(v(131.0, 102.0), &car, &doe(), &HERD),
        arrive(v(131.0, 102.0), &car, v(90.0, 100.0), 20.0),
    );
}

#[test]
fn a_leader_with_no_heading_is_followed_to_where_it_stands() {
    let car = bird(Vec2::ZERO);
    let still = Boid {
        pos: v(100.0, 100.0),
        velocity: Vec2::ZERO,
        heading: Vec2::ZERO,
    };
    assert_close(
        follow_leader(v(100.0, 60.0), &car, &still, &HERD),
        arrive(v(100.0, 60.0), &car, v(100.0, 100.0), 20.0),
    );
}

#[test]
fn a_boid_is_a_vehicles_public_face() {
    let mut car = Vehicle::new(v(0.0, 1.0), 10.0, 5.0);
    car.velocity = v(0.0, 2.0);
    assert_eq!(
        Boid::of(v(7.0, 8.0), &car),
        Boid {
            pos: v(7.0, 8.0),
            velocity: v(0.0, 2.0),
            heading: v(0.0, 1.0),
        }
    );
}

// Fix 4 of the animals' jitter (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"):
// a follower that also wanders.

#[test]
fn a_gain_scales_arrival_but_not_the_step_aside() {
    let car = bird(Vec2::ZERO);
    let half = LeaderSettings { gain: 0.5, ..HERD };
    // Making for the point behind: half of arrival's steering.
    assert_close(
        follow_leader(v(30.0, 20.0), &car, &doe(), &half),
        arrive(v(30.0, 20.0), &car, v(90.0, 100.0), 20.0) * 0.5,
    );
    // In the leader's way it still steps aside in full.
    assert_eq!(
        follow_leader(v(110.0, 102.0), &car, &doe(), &half),
        follow_leader(v(110.0, 102.0), &car, &doe(), &HERD),
    );
    // A gain of 1 is arrival as it was.
    assert_eq!(
        follow_leader(v(30.0, 20.0), &car, &doe(), &HERD),
        arrive(v(30.0, 20.0), &car, v(90.0, 100.0), 20.0),
    );
}

/// A follower 80 behind a doe walking at 40 along +x, steered by the budget as a game's herd
/// member is (follow, then wander) with M13's hunt replay's force and wander: the share of the
/// budget left for wander each step, after a second to settle, over five seconds.
fn wander_shares(gain: f64) -> Vec<f64> {
    const DT: f64 = 1.0 / 60.0;
    let herd = LeaderSettings {
        behind: 80.0,
        slowing_distance: 150.0,
        clear_ahead: 200.0,
        clear_half_width: 50.0,
        gain,
        swerve: Swerve::Full,
    };
    let walk = WanderSettings {
        distance: 30.0,
        radius: 24.0,
        jitter: 0.3,
    };
    let mut lead = Boid {
        pos: v(500.0, 500.0),
        velocity: v(40.0, 0.0),
        heading: v(1.0, 0.0),
    };
    let mut pos = v(420.0, 500.0);
    let mut car = Vehicle::new(v(1.0, 0.0), 600.0, 60.0);
    car.velocity = v(40.0, 0.0);
    let mut state = Wander::new();
    let mut shares = Vec::new();
    for step in 0..360u32 {
        let mut budget = car.budget(DT);
        let full = budget.left();
        budget.add(follow_leader(pos, &car, &lead, &herd));
        let share = budget.left() / full;
        let dice = Dice {
            seed: 9,
            entity: 1,
            step,
        };
        budget.add(wander(&mut state, &car, &walk, dice));
        pos += car.steer(budget.total(), DT) * DT;
        lead.pos += lead.velocity * DT;
        if step >= 60 {
            shares.push(share);
        }
    }
    shares
}

/// How many steps the share left for wander swings by more than half the budget from the step
/// before.
fn swings(shares: &[f64]) -> usize {
    shares
        .windows(2)
        .filter(|w| (w[1] - w[0]).abs() > 0.5)
        .count()
}

/// The cause: with arrival taken in full, it cancels the last step's wander and takes the whole
/// budget, and the step after it asks for nothing, so wander gets all or nothing by turns.
#[test]
fn a_follower_taking_arrival_in_full_wanders_every_other_step() {
    let shares = wander_shares(1.0);
    let n = swings(&shares);
    assert!(n > shares.len() / 4, "{n} swings in {} steps", shares.len());
}

#[test]
fn with_a_gain_below_one_a_follower_wanders_a_little_every_step() {
    let shares = wander_shares(0.5);
    let n = swings(&shares);
    assert!(
        n < shares.len() / 20,
        "{n} swings in {} steps",
        shares.len()
    );
    // And it still keeps up: wander never takes the whole budget, nor arrival.
    assert!(shares.iter().all(|&s| s > 0.0 && s < 1.0), "{shares:?}");
}

// Fix 5 of the animals' jitter: the step out of the leader's way can be eased.

#[test]
fn an_eased_step_aside_clears_the_strip_by_the_time_the_leader_comes() {
    let car = bird(Vec2::ZERO);
    let eased = LeaderSettings {
        swerve: Swerve::Eased,
        ..HERD
    };
    // 10 ahead of a doe coming on at 3: it arrives in 10/3 seconds, and the follower is 3 from
    // the strip's edge, so 0.9 a second aside, to the side it is on.
    assert_close(
        follow_leader(v(110.0, 102.0), &car, &doe(), &eased),
        v(0.0, 0.9),
    );
    assert_close(
        follow_leader(v(110.0, 98.0), &car, &doe(), &eased),
        v(0.0, -0.9),
    );
    // On the strip's edge, hardly anything.
    assert!(follow_leader(v(110.0, 104.999), &car, &doe(), &eased).length() < 1e-3);
    // Right in front of it, more than top speed is wanted, and cut to it.
    assert_close(
        follow_leader(v(100.1, 100.0), &car, &doe(), &eased),
        v(0.0, 5.0),
    );
    // A leader standing still (heading, but no speed) isn't coming: the follower follows.
    let standing = Boid {
        velocity: Vec2::ZERO,
        ..doe()
    };
    assert_close(
        follow_leader(v(110.0, 102.0), &car, &standing, &eased),
        arrive(v(110.0, 102.0), &car, v(90.0, 100.0), 20.0),
    );
    // The full swerve steps aside from it at top speed, as before.
    assert_eq!(
        follow_leader(v(110.0, 102.0), &car, &standing, &HERD),
        v(0.0, 5.0)
    );
}
