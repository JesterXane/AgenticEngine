//! Wave 1's checks (M15-Q5 D): the bible's own validity, and text checks for subjects, the
//! never-do list and forbidden works over briefs, prompts and asset names.
//!
//! Only approved rules can fail a check; proposed and pending rules report without failing
//! (M15-Q10 A, Q11 B). A fault in the bible itself (a subject rule with no source, an approved
//! rule citing no decision) always fails.

use crate::bible::{fold, words, Bible, Record, Status, Term, TextKind, TextRule};

/// Whether a finding fails the check or only reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Fail,
    Report,
}

/// One finding, at the line of the rule it concerns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The rule's key, such as `palette.max_chroma` or `subjects.no-tepees`.
    pub rule: String,
    pub line: usize,
    pub outcome: Outcome,
    pub message: String,
}

/// Findings in rule line order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    /// Whether any finding fails.
    pub fn failed(&self) -> bool {
        self.findings.iter().any(|f| f.outcome == Outcome::Fail)
    }

    fn sorted(mut self) -> Report {
        // Stable, so one rule's findings keep their order.
        self.findings.sort_by_key(|f| f.line);
        self
    }
}

/// The outcome a check of `record` gives: only approved rules fail.
pub(crate) fn outcome(record: &Record) -> Outcome {
    if record.status == Status::Approved {
        Outcome::Fail
    } else {
        Outcome::Report
    }
}

/// A text to check, with the sources it cites. How a brief carries its citations is wave 2's
/// format; here the caller passes them.
#[derive(Clone, Copy, Debug)]
pub struct TextItem<'a> {
    pub kind: TextKind,
    pub text: &'a str,
    pub citations: &'a [&'a str],
}

/// The `terms` found in a text with these [`words`] and this [`fold`], in list order.
fn find<'t>(words: &[String], folded: &str, terms: &'t [Term]) -> Vec<&'t Term> {
    terms
        .iter()
        .filter(|term| term.found_in(words, folded))
        .collect()
}

impl Bible {
    /// The bible's own validity: every subject rule has a source, every approved rule cites a
    /// decision, and every pending rule is reported (it never fails).
    pub fn validate(&self) -> Report {
        let mut report = Report::default();
        self.each_record(|key, record| {
            let mut add = |outcome, message: String| {
                report.findings.push(Finding {
                    rule: key.to_string(),
                    line: record.line,
                    outcome,
                    message,
                })
            };
            if key.starts_with("subjects.") && record.source.trim().is_empty() {
                add(
                    Outcome::Fail,
                    format!("`{key}` is a subject rule with no source"),
                );
            }
            match record.status {
                Status::Approved if record.approval.is_none() => add(
                    Outcome::Fail,
                    format!(
                        "`{key}` is approved but cites no decision (`decided` and `decision`)"
                    ),
                ),
                Status::Pending => add(
                    Outcome::Report,
                    format!("`{key}` is pending: it reports and never fails"),
                ),
                _ => {}
            }
        });
        // A subjects rule's classes must be classes the bible has.
        for rule in self.text_rules() {
            for class in &rule.classes {
                if self.class(class).is_none() {
                    let key = format!("{}.{}", rule.domain.name(), rule.record.id);
                    report.findings.push(Finding {
                        message: format!(
                            "`{key}` lists the class `{class}`, which the bible doesn't have"
                        ),
                        rule: key,
                        line: rule.record.line,
                        outcome: Outcome::Fail,
                    });
                }
            }
        }
        report.sorted()
    }

    /// Checks that every approved rule's cited decision is a row of `decisions` (the game's
    /// `DECISIONS.md`): a line starting `| <decided> |` that contains the decision's title.
    pub fn check_decisions(&self, decisions: &str) -> Report {
        let mut report = Report::default();
        self.each_record(|key, record| {
            let Some(approval) = &record.approval else {
                return;
            };
            let date = format!("| {} |", approval.decided);
            let found = decisions.lines().any(|line| {
                line.trim_start().starts_with(&date) && line.contains(approval.decision.as_str())
            });
            if !found {
                report.findings.push(Finding {
                    rule: key.to_string(),
                    line: record.line,
                    outcome: Outcome::Fail,
                    message: format!(
                        "`{key}` cites the decision \"{}\" of {}, which isn't a row of the decisions file",
                        approval.decision, approval.decided
                    ),
                });
            }
        });
        report.sorted()
    }

    /// The first of a text rule's terms, forbidden ones first, that a text of this kind uses:
    /// none if the rule doesn't read that kind of text. Whether the text cites a source makes
    /// no difference here.
    pub fn mentions<'r>(&self, rule: &'r TextRule, kind: TextKind, text: &str) -> Option<&'r Term> {
        if !rule.applies_to.contains(&kind) {
            return None;
        }
        let (words, folded) = (words(text), fold(text));
        find(&words, &folded, &rule.forbid)
            .into_iter()
            .chain(find(&words, &folded, &rule.cite_when))
            .next()
    }

    /// Checks a brief, prompt or asset name against the text rules that apply to its kind and
    /// against every forbidden work. Terms are case-folded and match as [`Term`] says; each term is
    /// reported once.
    pub fn check_text(&self, item: &TextItem<'_>) -> Report {
        let words = words(item.text);
        let folded = fold(item.text);
        let cited = item.citations.iter().any(|c| !c.trim().is_empty());
        let mut report = Report::default();
        for rule in self.text_rules() {
            if !rule.applies_to.contains(&item.kind) {
                continue;
            }
            let key = format!("{}.{}", rule.domain.name(), rule.record.id);
            for term in find(&words, &folded, &rule.forbid) {
                report.findings.push(Finding {
                    rule: key.clone(),
                    line: rule.record.line,
                    outcome: outcome(&rule.record),
                    message: format!("the {} uses the forbidden term \"{}\"", item.kind.name(), term.text),
                });
            }
            if !cited && let Some(term) = find(&words, &folded, &rule.cite_when).first() {
                report.findings.push(Finding {
                    rule: key.clone(),
                    line: rule.record.line,
                    outcome: outcome(&rule.record),
                    message: format!(
                        "the {} mentions \"{}\" but cites no source",
                        item.kind.name(),
                        term.text
                    ),
                });
            }
        }
        for work in self.forbidden_works() {
            if let Some(name) = find(&words, &folded, &work.names).first() {
                report.findings.push(Finding {
                    rule: format!("forbidden_work.{}", work.record.id),
                    line: work.record.line,
                    outcome: outcome(&work.record),
                    message: format!(
                        "the {} names the forbidden work \"{}\"",
                        item.kind.name(),
                        name.text
                    ),
                });
            }
        }
        report.sorted()
    }
}
