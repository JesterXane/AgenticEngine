//! The tuning file and the reach report (track C step 1; `DECISIONS.md`, "Track C step 1, the
//! port"): lanternfold's flat keys, read with `engine_agent::doc`; an unknown or missing key is an
//! error naming it; the reach report in closed form.

use engine_platformer::{reach, read_tuning};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TUNING: &str = include_str!("data/movement.toml");

#[test]
fn lanternfolds_file_reads_unchanged() {
    let t = read_tuning(TUNING).unwrap();
    assert_eq!((t.run, t.jump_height, t.dash_time), (430.0, 270.0, 0.17));
    // 2 × 270 / 0.36² and 2 × 270 / 0.36.
    assert!((t.gravity() - 4_166.666_666_666_667).abs() < 1e-9);
    assert!((t.jump_speed() - 1500.0).abs() < 1e-9);
}

#[test]
fn an_unknown_or_missing_key_is_named() {
    let unknown = read_tuning(&format!("{TUNING}\nswim_speed = 3.0\n")).unwrap_err();
    assert!(unknown.contains("swim_speed"), "{unknown}");
    let missing = read_tuning(&TUNING.replace("coyote = 0.08", "")).unwrap_err();
    assert!(missing.contains("coyote"), "{missing}");
    let wrong = read_tuning(&TUNING.replace("coyote = 0.08", "coyote = \"soon\"")).unwrap_err();
    assert!(wrong.contains("coyote"), "{wrong}");
}

#[test]
fn the_reach_report_matches_its_closed_form() {
    let t = read_tuning(TUNING).unwrap();
    let r = reach(&t);
    assert_eq!(r.jump, 270.0);
    assert_eq!(r.double_jump, 470.0);
    // Rise 0.36 s, then a fall of 270 at 1.6 × gravity: run 430 × (0.36 + 0.284...).
    let fall = (2.0 * 270.0 / (t.gravity() * 1.6)).sqrt();
    assert!((r.jump_gap - 430.0 * (0.36 + fall)).abs() < 1e-9);
    assert!((r.dash_gap - r.jump_gap - 1550.0 * 0.17).abs() < 1e-9);
}
