//! M12 step 2: A* with 8 neighbours, no corner cutting, integer costs, the (f, h, node) tie
//! order and a node cap.

mod path_common;

use engine_behavior::path::{
    CellRect, Key, NavGrid, OpenList, PathError, SizeClasses, StepCosts, astar, astar_with,
};
use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use path_common::{check_path, dijkstra, grid, random_grid};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const CAP: u32 = 100_000;

/// A second, deliberately different queue: a vector kept sorted, largest first.
#[derive(Default)]
struct SortedList(Vec<Key>);

impl OpenList for SortedList {
    fn clear(&mut self) {
        self.0.clear();
    }

    fn push(&mut self, key: Key) {
        let at = self.0.partition_point(|k| *k > key);
        self.0.insert(at, key);
    }

    fn pop(&mut self) -> Option<Key> {
        self.0.pop()
    }
}

#[test]
fn costs_equal_brute_force_dijkstra_on_5000_seeded_grids() {
    let mut rng = Pcg32::new(91, 1);
    for case in 0..5_000 {
        let g = random_grid(&mut rng);
        let n = g.width() * g.height();
        let start = rng.below(n);
        let goal = rng.below(n);
        let expected = dijkstra(&g, start, goal);
        match astar(&g, start, goal, CAP) {
            Ok(path) => {
                assert_eq!(Some(path.cost), expected, "case {case}");
                check_path(&g, &path, start, goal);
            }
            Err(e) => {
                assert_eq!(e, PathError::Unreachable, "case {case}");
                assert_eq!(expected, None, "case {case}");
            }
        }
    }
}

#[test]
fn any_correct_queue_gives_the_same_path() {
    let mut rng = Pcg32::new(92, 1);
    for case in 0..2_000 {
        let g = random_grid(&mut rng);
        let n = g.width() * g.height();
        let (start, goal) = (rng.below(n), rng.below(n));
        let heap = astar(&g, start, goal, CAP);
        let sorted = astar_with(&g, start, goal, CAP, &mut SortedList::default());
        assert_eq!(heap, sorted, "case {case}");
    }
}

#[test]
fn small_paths_by_hand() {
    let g = grid(&[".....", ".###.", "....."]);
    let path = astar(&g, 0, 4, CAP).unwrap();
    assert_eq!((path.nodes, path.cost), (vec![0, 1, 2, 3, 4], 40));

    let open = grid(&["...", "...", "..."]);
    let path = astar(&open, 0, 8, CAP).unwrap();
    assert_eq!((path.nodes, path.cost), (vec![0, 4, 8], 28));

    let corner = grid(&[".#", ".."]);
    let path = astar(&corner, 0, 3, CAP).unwrap();
    assert_eq!(
        (path.nodes, path.cost),
        (vec![0, 2, 3], 20),
        "no cutting past the wall"
    );

    let same = astar(&open, 4, 4, CAP).unwrap();
    assert_eq!((same.nodes, same.cost), (vec![4], 0));
}

#[test]
fn costly_cells_are_walked_around() {
    let g = grid(&["...", ".9.", "..."]);
    let path = astar(&g, g.index(0, 1), g.index(2, 1), CAP).unwrap();
    // Through the 9 costs 90 + 10; around it costs 14 + 14.
    assert_eq!(path.cost, 28);
    assert!(!path.nodes.contains(&g.index(1, 1)));
}

#[test]
fn unreachable_goals_and_walls_give_unreachable() {
    let g = grid(&["..#..", "..#..", "..#.."]);
    assert_eq!(astar(&g, 0, 4, CAP), Err(PathError::Unreachable));
    assert_eq!(
        astar(&g, 0, 2, CAP),
        Err(PathError::Unreachable),
        "the goal is a wall"
    );
    assert_eq!(
        astar(&g, 2, 0, CAP),
        Err(PathError::Unreachable),
        "the start is a wall"
    );
    assert_eq!(astar(&g, 0, 15, CAP), Err(PathError::OutOfRange));
}

#[test]
fn the_node_cap_gives_too_far() {
    let g = NavGrid::new(60, 60, vec![1; 3600], StepCosts::default()).unwrap();
    let far = g.index(59, 59);
    assert_eq!(astar(&g, 0, far, 10), Err(PathError::TooFar));
    assert_eq!(astar(&g, 0, far, 0), Err(PathError::TooFar));
    assert_eq!(
        astar(&g, 0, 0, 0).map(|p| p.cost),
        Ok(0),
        "no expansion needed"
    );
    let path = astar(&g, 0, far, CAP).unwrap();
    assert_eq!(path.cost, 59 * 14);
    // A straight diagonal expands exactly the nodes before the goal on it.
    assert!(astar(&g, 0, far, 59).is_ok());
    assert_eq!(astar(&g, 0, far, 58), Err(PathError::TooFar));
}

#[test]
fn size_classes_keep_big_agents_out_of_narrow_gaps() {
    let base = grid(&[
        ".........",
        ".........",
        ".........",
        ".........",
        "####.####",
        ".........",
        ".........",
        ".........",
    ]);
    let classes = SizeClasses::new(base, &[0, 1]);
    let (from, to) = (classes.base().index(4, 1), classes.base().index(4, 6));
    assert!(astar(classes.grid(0), from, to, CAP).is_ok());
    assert_eq!(
        astar(classes.grid(1), from, to, CAP),
        Err(PathError::Unreachable)
    );
}

#[test]
fn a_fixed_grid_finds_its_golden_path() {
    let mut rng = Pcg32::new(1621, 12);
    let costs = (0..48 * 32)
        .map(|_| {
            if rng.below(4) == 0 {
                255
            } else {
                1 + rng.below(3) as u8
            }
        })
        .collect();
    let mut g = NavGrid::new(48, 32, costs, StepCosts::default()).unwrap();
    let (start, goal) = (g.index(1, 1), g.index(46, 30));
    // A clear corridor along row 1 and down column 46, so a path always exists.
    g.stamp(
        CellRect {
            x: 0,
            y: 1,
            w: 48,
            h: 1,
        },
        1,
    );
    g.stamp(
        CellRect {
            x: 46,
            y: 0,
            w: 1,
            h: 32,
        },
        1,
    );
    let path = astar(&g, start, goal, CAP).expect("the corridor is clear");
    check_path(&g, &path, start, goal);
    assert_eq!(Some(path.cost), dijkstra(&g, start, goal));
    // Recorded natively on its first run, 2026-11-13; the WebAssembly build matches. The path
    // runs along the row-1 corridor to column 46, then down it (75 cells, cost 740).
    const GOLDEN: u64 = 0x684def3547cf0b0b;
    assert_eq!(
        state_hash(&path),
        GOLDEN,
        "got {:#018x}: {path:?}",
        state_hash(&path)
    );
}
