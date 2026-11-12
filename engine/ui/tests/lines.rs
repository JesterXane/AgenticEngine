//! The line table (3d step 7; `DECISIONS.md`, "3d's remaining parts, the design questions",
//! Q8, and "3d step 7, the line table's format and budget"; checklist trait 26: "a text
//! pipeline test loading a 20,000-line script with per-line audio ids under the first-load
//! budget").

use engine_testkit::clock::now_ms;
use engine_ui::lines::{Line, LineTable, LinesError};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn lines_have_an_id_a_speaker_an_optional_audio_id_and_text() {
    let table = LineTable::parse(
        "# The elder, at the harvest.\n\
         \n\
         elder.greet.1 | Elder | elder_greet_1 | Welcome to the harvest, friend.\n\
         elder.greet.2 |Elder|| Mind the fire \\| it bites, and the \\\\ too.\n",
    )
    .unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(
        table.get("elder.greet.1"),
        Some(&Line {
            id: "elder.greet.1".into(),
            speaker: "Elder".into(),
            audio: Some("elder_greet_1".into()),
            text: "Welcome to the harvest, friend.".into(),
        })
    );
    let second = table.get("elder.greet.2").unwrap();
    assert_eq!(second.audio, None, "an empty audio field");
    assert_eq!(second.text, "Mind the fire | it bites, and the \\ too.");
    assert_eq!(table.lines()[1].id, "elder.greet.2", "file order");
    assert!(table.get("nobody").is_none());
}

#[test]
fn the_text_keeps_bars_after_the_third() {
    // Only the first three unescaped bars split; the text is the rest, escapes undone.
    let table = LineTable::parse("a | B | | one | two \\| three").unwrap();
    assert_eq!(table.get("a").unwrap().text, "one | two | three");
}

#[test]
fn errors_name_the_line() {
    let error = |s: &str| LineTable::parse(s).unwrap_err();
    assert_eq!(
        error("ok | A | | fine\nbroken | A | no text field"),
        LinesError::MissingField { line: 2 }
    );
    assert_eq!(error(" | A | | x"), LinesError::BadId { line: 1 });
    assert_eq!(error("two words | A | | x"), LinesError::BadId { line: 1 });
    assert_eq!(error("a |  | | x"), LinesError::EmptySpeaker { line: 1 });
    assert_eq!(
        error("a | A | | x\n# note\nb | A | | y\na | B | | z"),
        LinesError::DuplicateId { line: 4, first: 1 }
    );
    assert_eq!(error("a | A | | bad \\n"), LinesError::BadEscape { line: 1 });
}

#[test]
fn a_lines_key_comes_from_its_id_alone() {
    let a = LineTable::parse("x | A | | one\ny | A | | two").unwrap();
    let b = LineTable::parse("# moved\ny | B | | other\nx | C | | changed").unwrap();
    assert_eq!(a.get("x").unwrap().key(), b.get("x").unwrap().key());
    assert_ne!(a.get("x").unwrap().key(), a.get("y").unwrap().key());
}

/// A script of `n` lines, each with an audio id, about the length of real dialogue.
fn script(n: usize) -> String {
    let speakers = ["Elder", "Cook", "Hunter", "Child"];
    let mut s = String::from("# A generated script for the load test.\n");
    for i in 0..n {
        let speaker = speakers[i % speakers.len()];
        s.push_str(&format!(
            "scene{}.line{} | {speaker} | vo_{i:05} | Line {i}: the turkey's nearly done, \
             so mind the fire.\n",
            i / 40,
            i % 40
        ));
    }
    s
}

#[test]
fn twenty_thousand_lines_load_under_the_first_load_budget() {
    const LINES: usize = 20_000;
    let source = script(LINES);
    // Size: a tenth of the decided 20 MB first load.
    let bytes = source.len();
    assert!(bytes < 2_000_000, "the script is {bytes} bytes");
    // Time: under 50 ms; the best of three, so one stall on a shared machine doesn't fail
    // it.
    let mut best = f64::INFINITY;
    let mut table = LineTable::default();
    for _ in 0..3 {
        let start = now_ms();
        table = LineTable::parse(&source).unwrap();
        best = best.min(now_ms() - start);
    }
    assert!(best < 50.0, "parsing took {best:.1} ms");
    assert_eq!(table.len(), LINES);
    assert!(table.lines().iter().all(|line| line.audio.is_some()));
    let last = table.get("scene499.line39").unwrap();
    assert_eq!(last.audio.as_deref(), Some("vo_19999"));
}
