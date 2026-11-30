//! Track D step 4, the reach report (`DECISIONS.md`, 2026-11-30, "Track D step 4, the reach
//! report"): each way's result, its problems, the escapes and the budget used, printed.

use engine_platformer::{Tuning, read_tuning};
use engine_reach::{ROOM_BUDGET, check, report};
use engine_rooms::{Room, solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn tuning() -> Tuning {
    read_tuning(include_str!("../../platformer/tests/data/movement.toml")).unwrap()
}

const ROOM: &str = r#"[room]
name = "test/report"
chapter = "test"
size = [3000, 1200]

[[solid]]
box = [0, 1000, 3000, 200]

[[solid]]
box = [-40, -400, 40, 1600]

[[solid]]
box = [3000, -400, 40, 1600]

[[solid]]
box = [1800, 900, 600, 100]

[[area]]
name = "floor"
box = [0, 700, 1700, 300]

[[area]]
name = "ledge"
box = [1800, 600, 600, 300]

[[way]]
from = "floor"
to = "ledge"
needs = []

[[way]]
from = "floor"
to = "ledge"
needs = ["double-jump"]

[[way]]
from = "floor"
to = "ledge"
needs = ["fly"]
"#;

#[test]
fn the_report_says_each_ways_result_and_the_budget_used() {
    let room = Room::read(ROOM).unwrap();
    let s = solids(&room, (0, 0));
    let bounds = (0.0, -400.0, 3000.0, 1600.0);
    let c = check(&room, &s, &tuning(), (56.0, 120.0), bounds, ROOM_BUDGET);
    assert!(c.steps > 0 && c.steps <= ROOM_BUDGET && c.budget == ROOM_BUDGET);
    let text = report(&room, &c);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "test/report: 3 ways, 2 with problems");
    // The first way, a 100 step needing nothing: proved.
    assert!(
        text.contains("line 26, floor -> ledge, needs nothing: proved"),
        "{text}"
    );
    // The second says it needs the double jump, but a plain jump clears the step: a break.
    assert!(
        text.contains("line 31, floor -> ledge, needs double-jump:")
            && text.contains("crossed without double-jump (a sequence break)"),
        "{text}"
    );
    assert!(text.contains("no move named fly"), "{text}");
    assert!(
        text.contains(&format!("steps: {} of {}", c.steps, ROOM_BUDGET)),
        "{text}"
    );
}
