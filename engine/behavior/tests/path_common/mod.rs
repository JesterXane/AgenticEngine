//! Helpers for the pathfinding tests: random grids, a brute-force Dijkstra and path checks.

#![allow(dead_code)]

use engine_behavior::path::{Graph, NavGrid, Path, StepCosts, WALL};
use engine_core::rng::Pcg32;

/// A random grid of 2 to 13 by 2 to 11 cells: about 30% walls, the rest costing 1 to 4.
pub fn random_grid(rng: &mut Pcg32) -> NavGrid {
    let w = 2 + rng.below(12);
    let h = 2 + rng.below(10);
    let costs = (0..w * h)
        .map(|_| {
            if rng.below(10) < 3 {
                WALL
            } else {
                1 + rng.below(4) as u8
            }
        })
        .collect();
    NavGrid::new(w, h, costs, StepCosts::default()).unwrap()
}

/// The cheapest cost from `start` to `goal` by plain O(n^2) Dijkstra, or `None`.
pub fn dijkstra<G: Graph>(graph: &G, start: u32, goal: u32) -> Option<u64> {
    let n = graph.node_count() as usize;
    if !graph.passable(start) || !graph.passable(goal) {
        return None;
    }
    let mut dist = vec![u64::MAX; n];
    let mut done = vec![false; n];
    dist[start as usize] = 0;
    let mut out = Vec::new();
    loop {
        let i = (0..n)
            .filter(|&i| !done[i] && dist[i] != u64::MAX)
            .min_by_key(|&i| dist[i])?;
        if i == goal as usize {
            return Some(dist[i]);
        }
        done[i] = true;
        out.clear();
        graph.neighbors(i as u32, &mut out);
        for &(j, c) in &out {
            let d = dist[i] + c as u64;
            if d < dist[j as usize] {
                dist[j as usize] = d;
            }
        }
    }
}

/// Panics unless every step is to one of the 8 neighbours, no node is a wall, no diagonal
/// cuts a corner, the ends are right and the cost adds up.
pub fn check_path(grid: &NavGrid, path: &Path, start: u32, goal: u32) {
    assert_eq!(path.nodes.first(), Some(&start));
    assert_eq!(path.nodes.last(), Some(&goal));
    let mut cost = 0u64;
    for pair in path.nodes.windows(2) {
        let (ax, ay) = grid.cell(pair[0]);
        let (bx, by) = grid.cell(pair[1]);
        let (dx, dy) = (bx as i64 - ax as i64, by as i64 - ay as i64);
        assert!(
            dx.abs() <= 1 && dy.abs() <= 1 && (dx, dy) != (0, 0),
            "{pair:?} not adjacent"
        );
        let c = grid.cost(bx as i64, by as i64);
        assert_ne!(c, WALL, "{pair:?} enters a wall");
        let diagonal = dx != 0 && dy != 0;
        if diagonal {
            assert!(
                grid.passable_at(ax as i64 + dx, ay as i64),
                "{pair:?} cuts a corner"
            );
            assert!(
                grid.passable_at(ax as i64, ay as i64 + dy),
                "{pair:?} cuts a corner"
            );
        }
        let steps = grid.steps();
        cost += (if diagonal {
            steps.diagonal
        } else {
            steps.straight
        }) as u64
            * c as u64;
    }
    assert_eq!(cost, path.cost);
}

/// The grid as text rows: `#` for walls, `.` for cost 1, digits for the rest.
pub fn rows(grid: &NavGrid) -> Vec<String> {
    (0..grid.height())
        .map(|y| {
            (0..grid.width())
                .map(|x| match grid.cost(x as i64, y as i64) {
                    WALL => '#',
                    1 => '.',
                    c => char::from_digit(c as u32, 10).unwrap_or('?'),
                })
                .collect()
        })
        .collect()
}

pub fn grid(text: &[&str]) -> NavGrid {
    NavGrid::from_rows(text, StepCosts::default()).unwrap()
}
