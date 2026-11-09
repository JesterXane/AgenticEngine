//! M12 step 5: cost stamps for placed obstacles. After a stamp everything equals a fresh build;
//! removing it restores the costs byte for byte; the change log says which paths to replan.

mod path_common;

use engine_behavior::path::{CellRect, NavGrid, SizeClasses, StepCosts, WALL, astar};
use engine_core::rng::Pcg32;
use path_common::{grid, random_grid, rows};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn random_rect(rng: &mut Pcg32, g: &NavGrid) -> CellRect {
    CellRect {
        x: rng.below(g.width()),
        y: rng.below(g.height()),
        w: 1 + rng.below(4),
        h: 1 + rng.below(4),
    }
}

/// The grid a stamp should give, built from scratch.
fn fresh(g: &NavGrid) -> NavGrid {
    NavGrid::new(g.width(), g.height(), g.costs().to_vec(), g.steps()).unwrap()
}

#[test]
fn a_stamp_writes_its_cost_over_the_rect_clipped_to_the_grid() {
    let mut g = grid(&["....", "....", "...."]);
    g.stamp(
        CellRect {
            x: 2,
            y: 1,
            w: 10,
            h: 10,
        },
        WALL,
    );
    assert_eq!(rows(&g), ["....", "..##", "..##"]);
    assert_eq!(g.revision(), 1);
}

#[test]
fn removing_a_stamp_restores_the_costs_byte_for_byte() {
    let mut rng = Pcg32::new(94, 1);
    for case in 0..500 {
        let mut g = random_grid(&mut rng);
        let before = g.costs().to_vec();
        let ids: Vec<_> = (0..1 + rng.below(4))
            .map(|_| {
                let rect = random_rect(&mut rng, &g);
                g.stamp(rect, [WALL, 1, 7][rng.below(3) as usize])
            })
            .collect();
        for id in ids {
            assert!(g.unstamp(id), "case {case}");
            assert!(!g.unstamp(id), "case {case}: only once");
        }
        assert_eq!(g.costs(), before.as_slice(), "case {case}");
    }
}

#[test]
fn the_latest_live_stamp_wins_where_stamps_overlap() {
    let mut g = grid(&["....."]);
    let wall = g.stamp(
        CellRect {
            x: 0,
            y: 0,
            w: 3,
            h: 1,
        },
        WALL,
    );
    let mud = g.stamp(
        CellRect {
            x: 2,
            y: 0,
            w: 3,
            h: 1,
        },
        5,
    );
    assert_eq!(rows(&g), ["##555"]);
    g.unstamp(mud);
    assert_eq!(rows(&g), ["###.."]);
    let mud = g.stamp(
        CellRect {
            x: 2,
            y: 0,
            w: 3,
            h: 1,
        },
        5,
    );
    g.unstamp(wall);
    assert_eq!(rows(&g), ["..555"]);
    g.unstamp(mud);
    assert_eq!(rows(&g), ["....."]);
}

#[test]
fn searches_after_a_stamp_equal_searches_on_a_fresh_grid() {
    let mut rng = Pcg32::new(95, 1);
    for case in 0..1_000 {
        let mut g = random_grid(&mut rng);
        let rect = random_rect(&mut rng, &g);
        g.stamp(rect, if rng.below(2) == 0 { WALL } else { 3 });
        let n = g.width() * g.height();
        let (a, b) = (rng.below(n), rng.below(n));
        assert_eq!(
            astar(&g, a, b, 100_000),
            astar(&fresh(&g), a, b, 100_000),
            "case {case}"
        );
    }
}

#[test]
fn size_classes_follow_stamps_as_a_fresh_inflation_would() {
    let mut rng = Pcg32::new(96, 1);
    for case in 0..500 {
        let mut classes = SizeClasses::new(random_grid(&mut rng), &[0, 1, 2]);
        let mut ids = Vec::new();
        for _ in 0..3 {
            let rect = random_rect(&mut rng, classes.base());
            ids.push(classes.stamp(rect, if rng.below(2) == 0 { WALL } else { 2 }));
            for (class, c) in [0, 1, 2].into_iter().enumerate() {
                let expected = classes.base().inflated(c);
                assert_eq!(classes.grid(class).costs(), expected.costs(), "case {case}");
            }
        }
        for id in ids {
            assert!(classes.unstamp(id));
            for (class, c) in [0, 1, 2].into_iter().enumerate() {
                let expected = classes.base().inflated(c);
                assert_eq!(classes.grid(class).costs(), expected.costs(), "case {case}");
            }
        }
        assert!(!classes.unstamp(engine_behavior::path::StampId(99)));
    }
}

#[test]
fn the_change_log_names_paths_through_a_change() {
    let mut g = NavGrid::new(10, 3, vec![1; 30], StepCosts::default()).unwrap();
    let path = astar(&g, g.index(0, 1), g.index(9, 1), 1000).unwrap();
    let planned = g.revision();
    let door = g.stamp(
        CellRect {
            x: 5,
            y: 0,
            w: 1,
            h: 1,
        },
        WALL,
    );
    assert!(
        !g.changed_since(planned, &path.nodes),
        "the change is off the path"
    );
    g.unstamp(door);
    g.stamp(
        CellRect {
            x: 5,
            y: 1,
            w: 1,
            h: 1,
        },
        WALL,
    );
    assert!(g.changed_since(planned, &path.nodes));
    assert!(
        !g.changed_since(g.revision(), &path.nodes),
        "nothing since now"
    );
}

#[test]
#[should_panic(expected = "at least 1")]
fn a_stamp_of_cost_0_is_refused() {
    grid(&["."]).stamp(
        CellRect {
            x: 0,
            y: 0,
            w: 1,
            h: 1,
        },
        0,
    );
}
