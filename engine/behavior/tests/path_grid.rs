//! M12 step 1: the cost grid, size classes by inflation, walls at the bounds, `StateHash`.

mod path_common;

use engine_behavior::path::{Graph, GridError, NavGrid, StepCosts, WALL};
use engine_core::state_hash::{StateHasher, state_hash};
use engine_core::vec::Vec2;
use path_common::{grid, rows};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_inflation_table() {
    let base = grid(&[".......", ".......", "...#...", ".......", "......."]);
    assert_eq!(rows(&base.inflated(0)), rows(&base));
    assert_eq!(
        rows(&base.inflated(1)),
        ["#######", "#.###.#", "#.###.#", "#.###.#", "#######"]
    );
    assert_eq!(rows(&base.inflated(2)), ["#######"; 5]);
}

#[test]
fn inflation_keeps_the_costs_it_doesnt_wall() {
    let base = grid(&["......", ".5..9.", ".3....", "......"]);
    assert_eq!(
        rows(&base.inflated(1)),
        ["######", "#5..9#", "#3...#", "######"]
    );
}

#[test]
fn outside_the_grid_is_wall() {
    let g = grid(&["...", "..."]);
    for (x, y) in [(-1, 0), (3, 0), (0, -1), (0, 2), (i64::MIN, 0)] {
        assert_eq!(g.cost(x, y), WALL);
        assert!(!g.passable_at(x, y));
    }
    let mut out = Vec::new();
    g.neighbors(0, &mut out);
    assert_eq!(
        out,
        [(1, 10), (3, 10), (4, 14)],
        "a corner cell has three neighbours"
    );
    assert!(!g.passable(6), "past the last node");
}

#[test]
fn neighbours_cost_their_step_times_the_entered_cell() {
    let g = grid(&["...", ".2.", "..3"]);
    let mut out = Vec::new();
    g.neighbors(g.index(1, 1), &mut out);
    assert_eq!(
        out,
        [
            (5, 10),
            (3, 10),
            (7, 10),
            (1, 10),
            (8, 42),
            (6, 14),
            (2, 14),
            (0, 14)
        ]
    );
}

#[test]
fn the_octile_heuristic() {
    let g = NavGrid::new(
        10,
        10,
        vec![1; 100],
        StepCosts {
            straight: 3,
            diagonal: 4,
        },
    )
    .unwrap();
    assert_eq!(g.heuristic(g.index(0, 0), g.index(7, 2)), 4 * 2 + 3 * 5);
    assert_eq!(g.heuristic(g.index(7, 2), g.index(0, 0)), 23);
    assert_eq!(g.heuristic(g.index(4, 4), g.index(4, 4)), 0);
}

#[test]
fn cells_index_row_by_row_and_have_centres() {
    let g = grid(&["....", "...."]);
    assert_eq!(g.index(3, 1), 7);
    assert_eq!(g.cell(7), (3, 1));
    assert_eq!(
        g.center(7, Vec2::new(100.0, -50.0), 16.0),
        Vec2::new(156.0, -26.0)
    );
}

#[test]
fn bad_grids_are_refused() {
    let steps = StepCosts::default();
    assert_eq!(
        NavGrid::new(3, 2, vec![1; 5], steps),
        Err(GridError::WrongLength {
            expected: 6,
            got: 5
        })
    );
    assert_eq!(
        NavGrid::new(2, 1, vec![1, 0], steps),
        Err(GridError::ZeroCost { cell: 1 })
    );
    for (straight, diagonal) in [(0, 0), (10, 9), (10, 21)] {
        assert_eq!(
            NavGrid::new(1, 1, vec![1], StepCosts { straight, diagonal }),
            Err(GridError::BadStepCosts)
        );
    }
    assert_eq!(
        NavGrid::from_rows(&["..", "."], steps),
        Err(GridError::BadRow { row: 1 })
    );
    assert_eq!(
        NavGrid::from_rows(&["x."], steps),
        Err(GridError::BadRow { row: 0 })
    );
}

#[test]
fn a_grid_hashes_its_size_steps_costs_stamps_and_revision() {
    let g = grid(&["#.", "2."]);
    let mut expected = StateHasher::new();
    expected.write_bytes(&2u32.to_le_bytes());
    expected.write_bytes(&2u32.to_le_bytes());
    expected.write_bytes(&10u32.to_le_bytes());
    expected.write_bytes(&14u32.to_le_bytes());
    expected.write_bytes(&4u64.to_le_bytes());
    expected.write_bytes(&[255, 1, 2, 1]);
    expected.write_bytes(&0u64.to_le_bytes()); // no stamps
    expected.write_bytes(&0u32.to_le_bytes()); // revision
    assert_eq!(state_hash(&g), expected.finish());
    assert_ne!(state_hash(&g), state_hash(&grid(&["#.", "3."])));
}
