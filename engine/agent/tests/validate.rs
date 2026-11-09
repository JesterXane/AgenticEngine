//! Step 3 of `docs/design/g-style-bible.md`: the validation report (M15-Q5 A, Q10, Q11). Subject
//! rules need a source, approved rules cite a decision, pending rules report and never fail.

use engine_agent::bible::Bible;
use engine_agent::check::{Outcome, Report};

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"vector\"]\n";

fn load(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(b) => b,
        Err(e) => panic!("{e}\n{body}"),
    }
}

fn fails(report: &Report) -> Vec<(&str, usize)> {
    report
        .findings
        .iter()
        .filter(|f| f.outcome == Outcome::Fail)
        .map(|f| (f.rule.as_str(), f.line))
        .collect()
}

fn reports(report: &Report) -> Vec<&str> {
    report
        .findings
        .iter()
        .filter(|f| f.outcome == Outcome::Report)
        .map(|f| f.rule.as_str())
        .collect()
}

#[test]
fn a_clean_fixture_passes() {
    let bible = Bible::parse(include_str!("fixtures/minimal.toml")).unwrap();
    let report = bible.validate();
    assert!(!report.failed(), "{report:?}");
    assert!(fails(&report).is_empty());
}

#[test]
fn a_subject_rule_without_a_source_fails() {
    let report = load(
        "[[subjects.rule]]\nid = \"no-tepees\"\napplies_to = [\"prompt\"]\nforbid = [\"tepee\"]\nstatus = \"proposed\"\n",
    )
    .validate();
    assert_eq!(fails(&report), [("subjects.no-tepees", 4)]);
    assert!(report.failed());
    assert!(report.findings[0].message.contains("source"));
}

#[test]
fn a_blank_source_counts_as_none() {
    let report = load(
        "[[subjects.rule]]\nid = \"no-tepees\"\napplies_to = [\"prompt\"]\nforbid = [\"tepee\"]\nsource = \"   \"\nstatus = \"proposed\"\n",
    )
    .validate();
    assert_eq!(fails(&report), [("subjects.no-tepees", 4)]);
}

#[test]
fn a_subject_note_without_a_source_fails() {
    let report = load(
        "[[subjects.note]]\nid = \"nation-names\"\ntext = \"Name the specific Nation.\"\nstatus = \"proposed\"\ncheck = \"owner\"\n",
    )
    .validate();
    assert_eq!(fails(&report), [("subjects.nation-names", 4)]);
}

#[test]
fn other_domains_need_no_source() {
    let report = load(
        "[[never_do.rule]]\nid = \"no-gore\"\napplies_to = [\"prompt\"]\nforbid = [\"gore\"]\nstatus = \"proposed\"\n",
    )
    .validate();
    assert!(!report.failed(), "{report:?}");
}

#[test]
fn an_approved_rule_without_a_decision_fails() {
    let report = load(
        "[palette]\nmax_chroma = { value = 0.2, status = \"approved\", check = \"pixel\" }\n",
    )
    .validate();
    assert_eq!(fails(&report), [("palette.max_chroma", 5)]);
    assert!(report.findings[0].message.contains("decision"));
}

#[test]
fn an_approved_rule_citing_a_decision_passes() {
    let report = load(
        "[palette]\nmax_chroma = { value = 0.2, status = \"approved\", check = \"pixel\", decided = \"2026-11-20\", decision = \"Palette after the 5090 test\" }\n",
    )
    .validate();
    assert!(!report.failed(), "{report:?}");
}

#[test]
fn a_decision_goes_with_its_date_and_only_on_approved_rules() {
    let only_date = format!(
        "{HEAD}[palette]\nmax_chroma = {{ value = 0.2, status = \"approved\", check = \"pixel\", decided = \"2026-11-20\" }}\n"
    );
    let e = Bible::parse(&only_date).err().unwrap();
    assert!(e.message.contains("decision"), "{e}");
    let only_title = format!(
        "{HEAD}[palette]\nmax_chroma = {{ value = 0.2, status = \"approved\", check = \"pixel\", decision = \"x\" }}\n"
    );
    let e = Bible::parse(&only_title).err().unwrap();
    assert!(e.message.contains("decided"), "{e}");
    let proposed = format!(
        "{HEAD}[palette]\nmax_chroma = {{ value = 0.2, status = \"proposed\", check = \"pixel\", decided = \"2026-11-20\", decision = \"x\" }}\n"
    );
    let e = Bible::parse(&proposed).err().unwrap();
    assert!(e.message.contains("approved"), "{e}");
    let bad_date = format!(
        "{HEAD}[palette]\nmax_chroma = {{ value = 0.2, status = \"approved\", check = \"pixel\", decided = \"2026-11-31\", decision = \"x\" }}\n"
    );
    assert!(Bible::parse(&bad_date).is_err());
}

#[test]
fn pending_rules_report_and_never_fail() {
    let report = load(
        r#"[palette]
share_within = { status = "pending", check = "pixel" }
max_chroma = { value = 0.2, status = "pending", check = "pixel" }

[places.cistern]
script = { status = "pending", check = "pixel" }

[[motion.note]]
id = "weight"
text = "Heavy things settle slowly."
status = "pending"
check = "owner"
"#,
    )
    .validate();
    assert!(!report.failed(), "{report:?}");
    assert_eq!(
        reports(&report),
        [
            "palette.share_within",
            "palette.max_chroma",
            "places.cistern.script",
            "motion.weight"
        ]
    );
}

#[test]
fn findings_come_in_line_order() {
    let report = load(
        r#"[[subjects.rule]]
id = "b"
applies_to = ["prompt"]
forbid = ["x"]
status = "proposed"

[palette]
max_chroma = { value = 0.2, status = "approved", check = "pixel" }

[[subjects.rule]]
id = "a"
applies_to = ["prompt"]
forbid = ["y"]
status = "proposed"
"#,
    )
    .validate();
    let lines: Vec<usize> = report.findings.iter().map(|f| f.line).collect();
    let mut sorted = lines.clone();
    sorted.sort();
    assert_eq!(lines, sorted);
    assert_eq!(report.findings.len(), 3);
}

const DECISIONS: &str = "\
| Date | Decision |
| --- | --- |
| 2026-11-20 | **Palette after the 5090 test.** The owner approved the chroma ceiling. |
| 2026-11-09 | **Track G, M15 style bible, wave 1.** Accepted. |
";

#[test]
fn a_cited_decision_must_be_a_row_of_the_decisions_file() {
    let cites = |date: &str, title: &str| {
        load(&format!(
            "[palette]\nmax_chroma = {{ value = 0.2, status = \"approved\", check = \"pixel\", decided = \"{date}\", decision = \"{title}\" }}\n"
        ))
    };
    let ok = cites("2026-11-20", "Palette after the 5090 test");
    assert!(!ok.check_decisions(DECISIONS).failed());

    let missing = cites("2026-11-20", "Palette before the test");
    let report = missing.check_decisions(DECISIONS);
    assert_eq!(fails(&report), [("palette.max_chroma", 5)]);

    // The title is in the file, but on another date's row.
    let wrong_date = cites("2026-11-09", "Palette after the 5090 test");
    assert!(wrong_date.check_decisions(DECISIONS).failed());

    // Unapproved rules cite nothing, so they need no row.
    let proposed = load("[palette]\nmax_chroma = { value = 0.2, status = \"proposed\", check = \"pixel\" }\n");
    assert!(proposed.check_decisions(DECISIONS).findings.is_empty());
}
