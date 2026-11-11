//! Step 5 of `docs/design/g-style-bible.md`: the text checker for subjects, the never-do list
//! and forbidden works (M15-Q5 D, Q12 B), over briefs, prompts and asset names. Only approved
//! rules fail; the rest report (Q10).

use engine_agent::bible::{Bible, TextKind};
use engine_agent::check::{Outcome, Report, TextItem};

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n";
const APPROVED: &str =
    "status = \"approved\"\ndecided = \"2026-11-20\"\ndecision = \"Rule 8 terms\"\n";

fn bible(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(b) => b,
        Err(e) => panic!("{e}\n{body}"),
    }
}

fn subject(id: &str, applies_to: &str, forbid: &str, status: &str) -> String {
    format!(
        "[[subjects.rule]]\nid = \"{id}\"\napplies_to = {applies_to}\nforbid = {forbid}\nsource = \"harvest-1621 CLAUDE.md rule 8\"\n{status}\n"
    )
}

fn approved(id: &str, forbid: &str) -> Bible {
    bible(&subject(
        id,
        "[\"brief\", \"prompt\", \"asset-name\"]",
        forbid,
        APPROVED,
    ))
}

fn check(bible: &Bible, kind: TextKind, text: &str) -> Report {
    bible.check_text(&TextItem {
        kind,
        text,
        citations: &[],
    })
}

fn hits(report: &Report) -> Vec<(&str, Outcome)> {
    report
        .findings
        .iter()
        .map(|f| (f.rule.as_str(), f.outcome))
        .collect()
}

#[test]
fn a_forbidden_term_is_found_by_word_case_folded() {
    let b = approved("no-tepees", "[\"tepee\", \"teepee\", \"tipi\"]");
    let report = check(&b, TextKind::Brief, "A TePeE stands by the shore.");
    assert_eq!(hits(&report), [("subjects.no-tepees", Outcome::Fail)]);
    assert!(report.failed());
    assert!(report.findings[0].message.contains("tepee"));
    assert_eq!(report.findings[0].line, 4);
}

#[test]
fn plurals_match_only_when_listed() {
    let b = approved("no-tepees", "[\"tepee\"]");
    assert!(
        check(&b, TextKind::Prompt, "two tepees")
            .findings
            .is_empty()
    );
    let b = approved("no-tepees", "[\"tepee\", \"tepees\"]");
    assert_eq!(check(&b, TextKind::Prompt, "two tepees").findings.len(), 1);
}

#[test]
fn no_false_hit_on_a_substring() {
    let b = approved("no-chief", "[\"chief\"]");
    for clean in [
        "The harvest was chiefly corn.",
        "mischief at the feast",
        "kerchiefs drying",
        "",
    ] {
        assert!(
            check(&b, TextKind::Brief, clean).findings.is_empty(),
            "{clean:?}"
        );
    }
    // Punctuation and possessives still split words.
    for dirty in ["the chief's house", "(chief)", "CHIEF!", "chief"] {
        assert_eq!(
            check(&b, TextKind::Brief, dirty).findings.len(),
            1,
            "{dirty:?}"
        );
    }
}

#[test]
fn a_term_of_several_words_matches_them_in_a_row() {
    let b = approved("no-war-whooping", "[\"war whooping\"]");
    for dirty in ["war whooping", "War-whooping at dawn", "WAR\n  whooping"] {
        assert_eq!(
            check(&b, TextKind::Prompt, dirty).findings.len(),
            1,
            "{dirty:?}"
        );
    }
    for clean in ["war and whooping", "whooping war", "warwhooping", "war"] {
        assert!(
            check(&b, TextKind::Prompt, clean).findings.is_empty(),
            "{clean:?}"
        );
    }
}

// A term with punctuation matches only with that punctuation (the owner, Nov 9): "How!"
// matches "How!" but not a plain "how". Case still folds.
#[test]
fn a_punctuated_term_matches_only_with_its_punctuation() {
    let b = approved("no-how", "[\"How!\"]");
    for dirty in ["He said How! loudly", "HOW!", "how!", "(How!)", "\"How!\""] {
        assert_eq!(
            check(&b, TextKind::Brief, dirty).findings.len(),
            1,
            "{dirty:?}"
        );
    }
    for clean in [
        "how are you",
        "How did the harvest go?",
        "How ! with a space",
        "How.",
        "somehow!",
        "",
    ] {
        assert!(
            check(&b, TextKind::Brief, clean).findings.is_empty(),
            "{clean:?}"
        );
    }
}

#[test]
fn a_hyphenated_term_needs_its_hyphen() {
    let b = approved("no-war-whoop", "[\"war-whoop\"]");
    assert_eq!(
        check(&b, TextKind::Prompt, "a War-Whoop at dawn")
            .findings
            .len(),
        1
    );
    assert!(
        check(&b, TextKind::Prompt, "a war whoop at dawn")
            .findings
            .is_empty()
    );
    assert!(
        check(&b, TextKind::Prompt, "a war-whooping")
            .findings
            .is_empty()
    );
    assert!(
        check(&b, TextKind::Prompt, "prewar-whoop")
            .findings
            .is_empty()
    );
}

#[test]
fn spaces_in_a_punctuated_term_match_any_run_of_whitespace() {
    let b = approved("no-how-how", "[\"How, how!\"]");
    assert_eq!(
        check(&b, TextKind::Brief, "how,\n   how!").findings.len(),
        1
    );
    assert!(check(&b, TextKind::Brief, "how,how!").findings.is_empty());
}

#[test]
fn punctuated_and_plain_terms_mix_in_one_rule() {
    let b = approved("rule-8", "[\"How!\", \"squaw\"]");
    let report = check(&b, TextKind::Brief, "Squaw. How");
    assert_eq!(report.findings.len(), 1);
    assert!(report.findings[0].message.contains("squaw"));
    assert_eq!(check(&b, TextKind::Brief, "squaw, How!").findings.len(), 2);
}

#[test]
fn asset_names_split_on_punctuation() {
    let b = approved("no-tepees", "[\"tepee\"]");
    assert_eq!(
        check(&b, TextKind::AssetName, "props/tepee_01.png")
            .findings
            .len(),
        1
    );
    assert!(
        check(&b, TextKind::AssetName, "props/tepeeish_01.png")
            .findings
            .is_empty()
    );
}

#[test]
fn a_rule_checks_only_the_kinds_it_applies_to() {
    let b = bible(&subject("no-gore", "[\"prompt\"]", "[\"gore\"]", APPROVED));
    assert!(check(&b, TextKind::Brief, "gore").findings.is_empty());
    assert!(check(&b, TextKind::AssetName, "gore").findings.is_empty());
    assert_eq!(check(&b, TextKind::Prompt, "gore").findings.len(), 1);
}

#[test]
fn each_term_is_reported_once() {
    let b = approved("no-tepees", "[\"tepee\", \"tipi\"]");
    let report = check(&b, TextKind::Brief, "tepee, tepee, tipi and tepee");
    assert_eq!(report.findings.len(), 2);
}

#[test]
fn only_approved_rules_fail() {
    let proposed = bible(&subject(
        "no-tepees",
        "[\"brief\"]",
        "[\"tepee\"]",
        "status = \"proposed\"",
    ));
    let report = check(&proposed, TextKind::Brief, "a tepee");
    assert_eq!(hits(&report), [("subjects.no-tepees", Outcome::Report)]);
    assert!(!report.failed());

    let pending = bible(&subject(
        "no-tepees",
        "[\"brief\"]",
        "[\"tepee\"]",
        "status = \"pending\"",
    ));
    assert!(!check(&pending, TextKind::Brief, "a tepee").failed());
}

#[test]
fn the_never_do_list_is_checked_too() {
    let b = bible(&format!(
        "[[never_do.rule]]\nid = \"no-pure-black\"\napplies_to = [\"prompt\"]\nforbid = [\"pure black\"]\n{APPROVED}"
    ));
    assert_eq!(
        hits(&check(&b, TextKind::Prompt, "outlines in pure black")),
        [("never_do.no-pure-black", Outcome::Fail)]
    );
}

const CITE: &str = "[[subjects.rule]]\nid = \"cite-wampanoag\"\napplies_to = [\"brief\"]\ncite_when = [\"wampanoag\", \"wetu\"]\nsource = \"harvest-1621 CLAUDE.md rules 7 and 8\"\nstatus = \"approved\"\ndecided = \"2026-11-20\"\ndecision = \"Rule 8 terms\"\n";

#[test]
fn a_required_citation_that_is_missing_fails() {
    let b = bible(CITE);
    let report = check(&b, TextKind::Brief, "A Wampanoag wetu at the field's edge.");
    assert_eq!(hits(&report), [("subjects.cite-wampanoag", Outcome::Fail)]);
    assert!(report.findings[0].message.contains("source"));
}

#[test]
fn a_citation_satisfies_the_rule() {
    let b = bible(CITE);
    let report = b.check_text(&TextItem {
        kind: TextKind::Brief,
        text: "A Wampanoag wetu at the field's edge.",
        citations: &["Plimoth Patuxet, Wampanoag Homesite guide"],
    });
    assert!(report.findings.is_empty(), "{report:?}");
}

#[test]
fn a_blank_citation_is_no_citation() {
    let b = bible(CITE);
    let report = b.check_text(&TextItem {
        kind: TextKind::Brief,
        text: "a wetu",
        citations: &["", "  "],
    });
    assert!(report.failed());
}

#[test]
fn no_citation_is_needed_when_the_subject_is_absent() {
    let b = bible(CITE);
    assert!(
        check(&b, TextKind::Brief, "A cornfield at dusk.")
            .findings
            .is_empty()
    );
}

const WORK: &str = "[[forbidden_work]]\nid = \"a-reference-game\"\nnames = [\"Reference Quest\", \"RefQuest\"]\nsource = \"DECISIONS.md, 2026-11-04\"\nstatus = \"approved\"\ndecided = \"2026-11-04\"\ndecision = \"Image and audio models, after the research\"\n";

#[test]
fn a_named_forbidden_work_in_a_prompt_fails() {
    let b = bible(WORK);
    let report = check(
        &b,
        TextKind::Prompt,
        "in the style of reference quest, painterly",
    );
    assert_eq!(
        hits(&report),
        [("forbidden_work.a-reference-game", Outcome::Fail)]
    );
    // Forbidden works are checked in every kind of text.
    assert!(check(&b, TextKind::Brief, "like RefQuest").failed());
    assert!(check(&b, TextKind::AssetName, "refquest_tree.png").failed());
    assert!(!check(&b, TextKind::Prompt, "a reference to questing").failed());
}

#[test]
fn findings_come_in_rule_line_order() {
    let b = bible(&format!(
        "{WORK}\n{}\n{}",
        subject("b", "[\"prompt\"]", "[\"tepee\"]", APPROVED),
        subject("a", "[\"prompt\"]", "[\"tipi\"]", APPROVED)
    ));
    let report = check(&b, TextKind::Prompt, "tipi tepee RefQuest");
    let rules: Vec<&str> = report.findings.iter().map(|f| f.rule.as_str()).collect();
    assert_eq!(
        rules,
        [
            "forbidden_work.a-reference-game",
            "subjects.b",
            "subjects.a"
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// Subject rules by asset class
// ---------------------------------------------------------------------------------------------

#[test]
fn a_subjects_rule_may_list_asset_classes() {
    // `DECISIONS.md`, 2026-11-11, "Track G, M15 sensitive subjects on the contact sheet".
    let people = "[classes.person]\nstyle = \"hand_painted\"\n[[subjects.rule]]\nid = \"people\"\napplies_to = [\"brief\"]\nclasses = [\"person\"]\nsource = \"A test source\"\nstatus = \"proposed\"\n";
    let read = bible(people);
    let rule = &read.text_rules()[0];
    assert_eq!(rule.classes, ["person"]);
    assert!(
        rule.forbid.is_empty() && rule.cite_when.is_empty(),
        "classes alone are enough"
    );
    assert!(
        read.validate()
            .findings
            .iter()
            .all(|f| f.outcome != Outcome::Fail)
    );
    // A rule with terms and no classes reads as before, with none.
    let words = bible(&subject(
        "w",
        "[\"brief\"]",
        "[\"tepee\"]",
        "status = \"proposed\"",
    ));
    assert!(words.text_rules()[0].classes.is_empty());

    let refused = |body: &str| match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(_) => panic!("read:\n{body}"),
        Err(e) => e.message,
    };
    // Neither terms nor classes.
    assert!(
        refused("[[subjects.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nsource = \"s\"\nstatus = \"proposed\"\n")
            .contains("classes")
    );
    // Only a subjects rule lists classes.
    assert!(
        refused("[classes.person]\nstyle = \"hand_painted\"\n[[never_do.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nforbid = [\"a\"]\nclasses = [\"person\"]\nstatus = \"proposed\"\n")
            .contains("only a subjects rule")
    );
    // A class named twice.
    assert!(refused(&people.replace("[\"person\"]", "[\"person\", \"person\"]")).contains("twice"));
    // A class the bible doesn't have fails the bible's own check, at the rule.
    let stray = bible(&people.replace("classes = [\"person\"]", "classes = [\"fish\"]"));
    let report = stray.validate();
    assert!(
        report.findings.iter().any(|f| f.outcome == Outcome::Fail
            && f.rule == "subjects.people"
            && f.message.contains("`fish`")),
        "{report:?}"
    );
}
