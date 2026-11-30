//! Track D step 1, the search (`DECISIONS.md`, 2026-11-19, "Track D with Q's play tool" and "Track
//! D's crate, gates and steps"): from start spots, the real controller over a coarse grid of inputs
//! then seeded samples, to the standing spots it reaches; deterministic, within a step budget.

use engine_core::vec::IVec2;
use engine_physics::{Aabb, SolidBox, Solids};
use engine_platformer::{Powers, Tuning, reach, read_tuning};
use engine_reach::{Found, Setup, Side, Spot, search, search_until};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// lanternfold's tuning, the engine's test copy.
fn tuning() -> Tuning {
    read_tuning(include_str!("../../platformer/tests/data/movement.toml")).unwrap()
}

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

const FLOOR: i32 = 1000;

/// A floor from 0 to 3000 walled at both ends, with a ledge `rise` above the floor from x 1800 to
/// 2400 (a wall up to it from the floor, so it must be jumped onto).
fn room(rise: i32) -> Solids {
    Solids::new(
        vec![
            b(0, FLOOR, 3000, 200),
            b(-40, 0, 40, 1200),
            b(3000, 0, 40, 1200),
            b(1800, FLOOR - rise, 600, rise),
        ],
        None,
        64,
    )
}

fn setup<'a>(solids: &'a Solids, tuning: &'a Tuning, powers: Powers) -> Setup<'a> {
    Setup {
        solids,
        tuning,
        powers,
        body: (56.0, 120.0),
        bounds: (0.0, -2000.0, 3000.0, 3200.0),
        budget: 400_000,
        seed: 7,
        taps: false,
    }
}

/// Whether any reached spot stands on the ledge's top.
fn on_ledge(spots: &[Spot], rise: i32) -> bool {
    spots
        .iter()
        .any(|s| s.y == FLOOR - rise && (1800..2400).contains(&s.x))
}

#[test]
fn walking_reaches_the_whole_floor() {
    let t = tuning();
    let solids = room(0);
    let r = search(
        &setup(&solids, &t, Powers::default()),
        &[(300.0, FLOOR as f64)],
    );
    let floor: Vec<i32> = r
        .spots
        .iter()
        .filter(|s| s.y == FLOOR)
        .map(|s| s.x)
        .collect();
    assert!(
        floor.iter().any(|&x| x < 100),
        "to the left wall: {floor:?}"
    );
    assert!(
        floor.iter().any(|&x| x > 2900),
        "to the right wall: {floor:?}"
    );
    assert!(!r.capped);
}

#[test]
fn a_ledge_is_reached_only_within_the_moves_reach() {
    let t = tuning();
    let reach = reach(&t);
    let none = Powers::default();
    let double = Powers {
        double_jump: true,
        ..Powers::default()
    };
    let start = [(300.0, FLOOR as f64)];
    // Within a jump: reached.
    let low = (reach.jump * 0.8) as i32;
    let solids = room(low);
    assert!(on_ledge(
        &search(&setup(&solids, &t, none), &start).spots,
        low
    ));
    // Above a jump but within a double jump: not without it, and with it.
    let mid = ((reach.jump + reach.double_jump) / 2.0) as i32;
    let solids = room(mid);
    assert!(!on_ledge(
        &search(&setup(&solids, &t, none), &start).spots,
        mid
    ));
    assert!(on_ledge(
        &search(&setup(&solids, &t, double), &start).spots,
        mid
    ));
    // Above a double jump: never.
    let high = (reach.double_jump * 1.2) as i32;
    let solids = room(high);
    assert!(!on_ledge(
        &search(&setup(&solids, &t, double), &start).spots,
        high
    ));
}

#[test]
fn the_same_setup_reaches_the_same_spots() {
    let t = tuning();
    let solids = room(200);
    let s = setup(&solids, &t, Powers::ALL);
    let start = [(300.0, FLOOR as f64)];
    let (a, b) = (search(&s, &start), search(&s, &start));
    assert_eq!(a.spots, b.spots);
    assert_eq!(a.steps, b.steps);
}

#[test]
fn a_small_budget_stops_the_search_and_says_so() {
    let t = tuning();
    let solids = room(200);
    let mut s = setup(&solids, &t, Powers::ALL);
    s.budget = 2_000;
    let r = search(&s, &[(300.0, FLOOR as f64)]);
    assert!(r.capped);
    assert!(r.steps <= 2_000 + 400, "stops near its budget: {}", r.steps);
}

#[test]
fn reach_out_of_bounds_is_reported() {
    let t = tuning();
    let solids = room(0);
    let mut s = setup(&solids, &t, Powers::default());
    // A room 200 tall over the floor: a jump's top leaves it.
    s.bounds = (0.0, FLOOR as f64 - 200.0, 3000.0, 400.0);
    let r = search(&s, &[(300.0, FLOOR as f64)]);
    assert!(!r.escaped.is_empty());
    assert!(
        r.escaped
            .iter()
            .all(|e| e.side == Side::Top && e.at.1 < FLOOR as f64 - 200.0),
        "{:?}",
        r.escaped
    );
}

/// Track D, a crossing search stops when it crosses (`DECISIONS.md`, 2026-11-30, "Track D, the
/// checker's speed").
#[test]
fn a_search_can_stop_at_what_it_looks_for() {
    let t = tuning();
    let solids = room(0);
    let s = setup(&solids, &t, Powers::ALL);
    let start = [(300.0, FLOOR as f64)];
    let full = search(&s, &start);
    let far = |f: Found| matches!(f, Found::Spot(Spot { x, .. }) if x > 1200);
    let stopped = search_until(&s, &start, &far);
    assert!(
        stopped.steps < full.steps / 2,
        "{} of {}",
        stopped.steps,
        full.steps
    );
    assert!(
        stopped.spots.iter().any(|s| s.x > 1200),
        "it reached what it looked for"
    );
    assert!(!stopped.capped);
    // The same stop, the same search.
    assert_eq!(search_until(&s, &start, &far), stopped);
}
