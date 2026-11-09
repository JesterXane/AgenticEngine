//! M12 step 3: string-pulling. Smoothed paths keep their ends, never cross a wall of the grid
//! they were smoothed on (an inflated grid keeps its clearance), and are never longer.

mod path_common;

use engine_behavior::path::{NavGrid, SizeClasses, astar, line_of_sight, smooth};
use engine_core::rng::Pcg32;
use engine_core::vec::Vec2;
use path_common::{grid, random_grid};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn centre(g: &NavGrid, n: u32) -> Vec2 {
    g.center(n, Vec2::ZERO, 1.0)
}

fn length(g: &NavGrid, nodes: &[u32]) -> f64 {
    nodes
        .windows(2)
        .map(|w| (centre(g, w[1]) - centre(g, w[0])).length())
        .sum()
}

/// Samples the segment finely and checks every sampled point's cell, independently of
/// `line_of_sight`'s grid walk.
fn sampled_clear(g: &NavGrid, a: u32, b: u32) -> bool {
    let (pa, pb) = (centre(g, a), centre(g, b));
    let samples = 1 + 64 * (pb - pa).length() as u32;
    (0..=samples).all(|k| {
        let p = pa + (pb - pa) * (k as f64 / samples as f64);
        g.passable_at(p.x.floor() as i64, p.y.floor() as i64)
    })
}

#[test]
fn smoothed_paths_keep_their_ends_their_clearance_and_never_grow() {
    let mut rng = Pcg32::new(93, 1);
    let mut smoothed_some = 0;
    for case in 0..3_000 {
        let classes = SizeClasses::new(random_grid(&mut rng), &[0, 1]);
        let class = case % 2;
        let g = classes.grid(class);
        let n = g.width() * g.height();
        let (start, goal) = (rng.below(n), rng.below(n));
        let Ok(path) = astar(g, start, goal, 100_000) else {
            continue;
        };
        let out = smooth(g, &path.nodes);
        assert_eq!(out.first(), path.nodes.first(), "case {case}");
        assert_eq!(out.last(), path.nodes.last(), "case {case}");
        let mut rest = path.nodes.iter();
        assert!(
            out.iter().all(|n| rest.any(|m| m == n)),
            "case {case}: in order, from the path"
        );
        for pair in out.windows(2) {
            assert!(line_of_sight(g, pair[0], pair[1]), "case {case}");
            assert!(sampled_clear(g, pair[0], pair[1]), "case {case}: {pair:?}");
        }
        assert!(
            length(g, &out) <= length(g, &path.nodes) + 1e-9,
            "case {case}"
        );
        if out.len() < path.nodes.len() {
            smoothed_some += 1;
        }
    }
    assert!(
        smoothed_some > 20,
        "smoothing did something: {smoothed_some}"
    );
}

#[test]
fn a_staircase_becomes_one_straight_line() {
    let g = grid(&["......", "......", "......"]);
    let path = astar(&g, g.index(0, 0), g.index(5, 2), 1000).unwrap();
    assert!(path.nodes.len() > 2);
    assert_eq!(smooth(&g, &path.nodes), [g.index(0, 0), g.index(5, 2)]);
}

#[test]
fn a_wall_keeps_its_corner_waypoint() {
    let g = grid(&["....", "###.", "....", "...."]);
    let path = astar(&g, g.index(0, 0), g.index(0, 3), 1000).unwrap();
    let out = smooth(&g, &path.nodes);
    assert!(out.len() >= 3, "{out:?}");
    for pair in out.windows(2) {
        assert!(sampled_clear(&g, pair[0], pair[1]));
    }
}

#[test]
fn lines_through_a_wall_corner_are_blocked() {
    let diagonal_walls = grid(&[".#", "#."]);
    assert!(!line_of_sight(&diagonal_walls, 0, 3));
    let one_wall = grid(&["..", "#."]);
    assert!(
        !line_of_sight(&one_wall, 0, 3),
        "as the search, no cut corners"
    );
    let open = grid(&["..", ".."]);
    assert!(line_of_sight(&open, 0, 3));
    assert!(line_of_sight(&open, 3, 0));
}

#[test]
fn lines_pass_beside_corners_they_dont_touch() {
    // From the centre of (0, 0) to that of (2, 1) the segment crosses y = 1 at x = 1.5, so it
    // passes (0, 0), (1, 0), (1, 1) and (2, 1) and never touches (2, 0) or (0, 1).
    let g = grid(&["..#", "#.."]);
    assert!(line_of_sight(&g, g.index(0, 0), g.index(2, 1)));
    let blocked = grid(&["...", ".#."]);
    assert!(!line_of_sight(
        &blocked,
        blocked.index(0, 0),
        blocked.index(2, 1)
    ));
    // From (0, 0) to (3, 1) it passes exactly through the corner at (2, 1), so the cells on
    // both sides of that corner count.
    let corner = grid(&["....", ".#.."]);
    assert!(!line_of_sight(
        &corner,
        corner.index(0, 0),
        corner.index(3, 1)
    ));
}

#[test]
fn short_paths_are_kept_as_they_are() {
    let g = grid(&["..."]);
    assert_eq!(smooth(&g, &[]), Vec::<u32>::new());
    assert_eq!(smooth(&g, &[1]), [1]);
    assert_eq!(smooth(&g, &[0, 1]), [0, 1]);
}
