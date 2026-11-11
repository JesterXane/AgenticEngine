//! The benchmark's report. Times differ on every run, so these check what the report holds, not
//! the numbers in it.

use minds_bench::village::SYSTEMS;
use minds_bench::{Options, Report, run};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A run small enough for a test.
fn quick(batches: &[usize]) -> Report {
    run(&Options {
        rounds: 2,
        warm_steps: 10,
        steps: 30,
        villages: vec![50],
        batches: batches.to_vec(),
        seed: 1,
        gpu: false,
    })
}

fn line(report: &Report, name: &str) -> f64 {
    report
        .lines
        .iter()
        .find(|(line, _)| line == name)
        .unwrap_or_else(|| panic!("no line {name:?} among {:?}", report.lines))
        .1
}

#[test]
fn the_default_run_is_the_one_decided() {
    let options = Options::default();
    assert_eq!(options.villages, [50, 1_000], "50 and 1,000 NPCs");
    assert!(options.batches.contains(&50) && options.batches.contains(&750));
    assert!(options.gpu);
}

#[test]
fn a_report_has_a_line_for_the_frame_and_for_each_system() {
    let report = quick(&[1, 8]);
    assert!(line(&report, "systems 50 frame") > 0.0);
    for system in SYSTEMS {
        assert!(line(&report, &format!("systems 50 {system}")) >= 0.0);
        assert!(report.text.contains(system), "{system} is not in the text");
    }
    assert!(report.text.contains("village of 50"));
}

#[test]
fn a_report_has_a_line_for_each_batch_and_for_the_salience_net() {
    let report = quick(&[1, 8]);
    assert!(line(&report, "tick cpu 1") > 0.0);
    assert!(line(&report, "tick cpu 8") > 0.0);
    assert!(line(&report, "salience cpu 50") > 0.0);
    assert!(!report.lines.iter().any(|(name, _)| name.contains("gpu")));
    assert!(report.text.contains("GPU: not timed"));
}

/// The tier table of the spec needs its three batch sizes; without them the report says so and
/// does not make the figure up.
#[test]
fn the_tier_table_is_worked_out_only_from_its_own_batches() {
    let without = quick(&[1, 8]);
    assert!(without.text.contains("tier table: not worked out"));
    let with = quick(&[50, 200, 750]);
    assert!(with.text.contains("a frame at 60 fps"));
    assert!(with.text.contains("a frame at 30 fps"));
    assert!(!with.text.contains("tier table: not worked out"));
}

/// The web page reads these back.
#[test]
fn the_text_carries_each_line_for_a_reader() {
    let report = quick(&[1]);
    for (name, ns) in &report.lines {
        assert!(report.text.contains(&format!("LINE {name} {ns:.3}")));
    }
}
