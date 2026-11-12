//! The benchmark's report. Times differ on every run, so these check what the report holds, not
//! the numbers in it.

use engine_minds_nn::dialogue::DialogueShape;
use engine_minds_nn::tokenizer::VOCABULARY;
use minds_bench::village::SYSTEMS;
use minds_bench::{Options, Report, run};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A dialogue model small enough for a test, with the baseline's positions.
const SMALL_LINE: DialogueShape = DialogueShape {
    vocabulary: VOCABULARY,
    positions: 64,
    layers: 1,
    width: 16,
    heads: 2,
    feed_forward: 32,
};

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
        line: Some(SMALL_LINE),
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

/// R12's other bar: a line in half a second or less.
#[test]
fn a_report_times_a_line_against_r12() {
    let report = quick(&[1]);
    assert!(line(&report, "line cpu 24") > 0.0);
    assert!(report.text.contains("24 tokens after a prefix of 24"));
    assert!(report.text.contains("R12's 0.5 s"));
    // The default run times the 20M baseline.
    assert_eq!(Options::default().line, Some(DialogueShape::BASELINE));
}

#[test]
fn a_run_can_leave_the_line_out() {
    let report = run(&Options {
        line: None,
        villages: Vec::new(),
        batches: vec![1],
        rounds: 1,
        gpu: false,
        ..Options::default()
    });
    assert!(
        !report
            .lines
            .iter()
            .any(|(name, _)| name.starts_with("line "))
    );
}
