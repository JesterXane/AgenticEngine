//! M15 wave 2, the contact sheet's logic (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the
//! asset pipeline", Q31 and Q32, and "Track G, M15 the model test's contact sheet, and the cut-out
//! choice put off"). No files and no network here: xtask's server does those.

use engine_agent::bible::Date;
use engine_agent::provenance::{
    Actor, CriticOutcome, Log, OwnerKind, OwnerMark, Shown, Verdict, append,
};
use engine_agent::sheet::{
    ColourTile, Group, IndexEntry, Mark, Marked, Page, Sheet, Subject, TallyRow, Tile, failed_last,
    groups, html, index_page, page, ranked, read_marks, stamp, tally, tally_json, tiles, unseen,
    waiting,
};

const SHEET: &str = "format = 1\nid = \"test-turkey\"\ntitle = \"Model test: turkey\"\nblind = true\nscore_only = true\nper_recipe = 3\nrecipes = [\n  \"test-turkey-klein-base\",\n  \"test-turkey-sd35-large\",\n]\n";

fn sheet() -> Sheet {
    match Sheet::parse(SHEET) {
        Ok(sheet) => sheet,
        Err(error) => panic!("{error}"),
    }
}

/// A sheet's page with no recipe groups, as a blind sheet's is.
fn plain_page(sheet: &Sheet, tiles: usize, token: &str, tally: Option<&[TallyRow]>) -> String {
    page(&Page {
        sheet,
        tiles,
        token,
        stamp: "0123456789abcdef",
        groups: &[],
        critics: &[],
        sounds: &[],
        styles: &[],
        colours: &[],
        subjects: &[],
        tally,
    })
}

fn refusal(text: &str) -> (usize, String) {
    match Sheet::parse(text) {
        Ok(sheet) => panic!("read as {sheet:?}"),
        Err(error) => (error.line, error.message),
    }
}

/// Variants 0 to `count - 1` of a recipe, as their first files.
fn variants(recipe: &str, count: u32) -> (String, Vec<(u32, String)>) {
    (
        recipe.to_owned(),
        (0..count).map(|n| (n, format!("v{n:03}.png"))).collect(),
    )
}

fn both(count: u32) -> Vec<(String, Vec<(u32, String)>)> {
    vec![
        variants("test-turkey-klein-base", count),
        variants("test-turkey-sd35-large", count),
    ]
}

// ---------------------------------------------------------------------------------------------
// The sheet's file
// ---------------------------------------------------------------------------------------------

#[test]
fn a_sheet_names_its_recipes_and_how_they_are_shown() {
    let sheet = sheet();
    assert_eq!(sheet.id, "test-turkey");
    assert_eq!(sheet.title, "Model test: turkey");
    assert_eq!(
        sheet.recipes,
        ["test-turkey-klein-base", "test-turkey-sd35-large"]
    );
    assert!(sheet.blind && sheet.score_only);
    assert_eq!(sheet.per_recipe, Some(3));
    assert_eq!(sheet.file_name(), "test-turkey.sheet.toml");

    // Left out, a sheet isn't blind, its keeps are real, and it shows every variant.
    let plain =
        Sheet::parse("format = 1\nid = \"props\"\ntitle = \"Props\"\nrecipes = [\"bottle\"]\n")
            .unwrap();
    assert!(!plain.blind && !plain.score_only);
    assert_eq!(plain.per_recipe, None);
}

#[test]
fn a_sheet_is_read_strictly() {
    assert_eq!(
        refusal(&SHEET.replacen("format = 1\n", "", 1)),
        (1, "a sheet starts with `format = 1`".to_owned())
    );
    assert_eq!(
        refusal(&SHEET.replace("format = 1", "format = 2")),
        (
            1,
            "format 2 isn't one this engine reads; it reads format 1".to_owned()
        )
    );
    assert_eq!(
        refusal(&SHEET.replace("blind = true", "blind = \"yes\"")),
        (4, "`blind` must be true or false".to_owned())
    );
    assert_eq!(
        refusal(&SHEET.replace("per_recipe = 3", "per_recipe = 0")),
        (6, "`per_recipe` must be 1 or more".to_owned())
    );
    assert_eq!(
        refusal(&SHEET.replace("per_recipe = 3", "per_recipe = 3\nshuffle = true")),
        (7, "unknown key `shuffle` in the top level".to_owned())
    );
    assert_eq!(
        refusal(&SHEET.replace("test-turkey-sd35-large", "test-turkey-klein-base")),
        (
            9,
            "`recipes` names `test-turkey-klein-base` twice".to_owned()
        )
    );
    let (line, message) = refusal(&SHEET.replace("\"test-turkey-sd35-large\"", "\"Turkey Large\""));
    assert_eq!(line, 9);
    assert!(
        message.starts_with("the recipe `Turkey Large` must be lowercase"),
        "{message}"
    );
    assert_eq!(
        refusal("format = 1\nid = \"empty\"\ntitle = \"Empty\"\nrecipes = []\n"),
        (4, "`recipes` must name at least one recipe".to_owned())
    );
    assert_eq!(
        refusal(&SHEET.replace("title = \"Model test: turkey\"\n", "")).1,
        "the top level needs `title`"
    );
}

// ---------------------------------------------------------------------------------------------
// Which tiles, in what order
// ---------------------------------------------------------------------------------------------

#[test]
fn each_recipe_gives_the_same_number_of_its_first_variants() {
    // One recipe has many more variants than the other; both show their first three.
    let all = vec![
        variants("test-turkey-klein-base", 15),
        variants("test-turkey-sd35-large", 4),
    ];
    let shown = tiles(&sheet(), &all);
    assert_eq!(shown.len(), 6);
    for recipe in ["test-turkey-klein-base", "test-turkey-sd35-large"] {
        let mut numbers: Vec<u32> = shown
            .iter()
            .filter(|t| t.recipe == recipe)
            .map(|t| t.variant)
            .collect();
        numbers.sort_unstable();
        assert_eq!(numbers, [0, 1, 2], "{recipe}");
    }
    assert!(
        shown
            .iter()
            .all(|t| t.file == format!("v{:03}.png", t.variant))
    );
}

#[test]
fn a_recipe_with_few_variants_shows_what_it_has_and_others_are_ignored() {
    let all = vec![
        variants("test-turkey-klein-base", 2),
        variants("some-other-recipe", 9),
    ];
    let shown = tiles(&sheet(), &all);
    assert_eq!(shown.len(), 2, "the second recipe has no variants yet");
    assert!(shown.iter().all(|t| t.recipe == "test-turkey-klein-base"));
    assert!(tiles(&sheet(), &[]).is_empty());
}

#[test]
fn a_variants_extra_files_and_unordered_lists_make_one_tile_each() {
    let messy = vec![(
        "test-turkey-klein-base".to_owned(),
        vec![
            (2, "v002.png".to_owned()),
            (0, "v000-1.png".to_owned()),
            (0, "v000.png".to_owned()),
            (1, "v001.png".to_owned()),
        ],
    )];
    let mut shown = tiles(&sheet(), &messy);
    shown.sort_by_key(|t| t.variant);
    let files: Vec<&str> = shown.iter().map(|t| t.file.as_str()).collect();
    assert_eq!(
        files,
        ["v000.png", "v001.png", "v002.png"],
        "one file a variant, its first"
    );
}

#[test]
fn a_blind_sheets_order_is_fixed_and_mixes_the_recipes() {
    let mut blind = sheet();
    blind.per_recipe = Some(12);
    let first = tiles(&blind, &both(12));
    assert_eq!(first, tiles(&blind, &both(12)), "the same every time");
    assert_eq!(first.len(), 24);

    // Mixed: not one recipe's block after the other's, and not strict alternation either.
    let order: Vec<bool> = first
        .iter()
        .map(|t| t.recipe == "test-turkey-klein-base")
        .collect();
    let switches = order.windows(2).filter(|pair| pair[0] != pair[1]).count();
    assert!(
        switches > 3 && switches < 23,
        "{switches} switches in {order:?}"
    );
    // And a recipe's variants aren't in number order.
    let numbers: Vec<u32> = first
        .iter()
        .filter(|t| t.recipe == "test-turkey-klein-base")
        .map(|t| t.variant)
        .collect();
    let mut sorted = numbers.clone();
    sorted.sort_unstable();
    assert_ne!(numbers, sorted);

    // Another sheet of the same recipes has another order.
    let mut other = blind.clone();
    other.id = "test-turkey-again".to_owned();
    assert_ne!(tiles(&other, &both(12)), first);
}

#[test]
fn a_sheet_that_is_not_blind_keeps_recipe_and_number_order() {
    let mut open = sheet();
    open.blind = false;
    let shown: Vec<(String, u32)> = tiles(&open, &both(5))
        .into_iter()
        .map(|t| (t.recipe, t.variant))
        .collect();
    let expected: Vec<(String, u32)> = ["test-turkey-klein-base", "test-turkey-sd35-large"]
        .iter()
        .flat_map(|r| (0..3).map(move |n| ((*r).to_owned(), n)))
        .collect();
    assert_eq!(shown, expected);
}

// ---------------------------------------------------------------------------------------------
// Marks and the tally
// ---------------------------------------------------------------------------------------------

#[test]
fn the_pages_marks_are_read_in_tile_order() {
    let body = r#"{"token": "abc", "stamp": "s1", "marks": [
        {"tile": 4, "mark": "reject", "note": "  feet are wrong  "},
        {"tile": 0, "mark": "keep", "note": ""},
        {"tile": 2, "mark": "", "note": "odd tail"},
        {"tile": 3, "mark": "", "note": "   "},
        {"tile": 1, "mark": "keep"}
    ]}"#;
    assert_eq!(
        read_marks(body, "abc", "s1", 6),
        Ok(vec![
            Marked {
                tile: 0,
                mark: Some(Mark::Keep),
                note: String::new()
            },
            Marked {
                tile: 1,
                mark: Some(Mark::Keep),
                note: String::new()
            },
            Marked {
                tile: 2,
                mark: None,
                note: "odd tail".to_owned()
            },
            Marked {
                tile: 4,
                mark: Some(Mark::Reject),
                note: "feet are wrong".to_owned()
            },
        ]),
        "a tile with no mark and a blank note is left out"
    );
    assert_eq!(
        read_marks(
            r#"{"token": "abc", "stamp": "s1", "marks": []}"#,
            "abc",
            "s1",
            6
        ),
        Ok(vec![])
    );
}

#[test]
fn marks_that_are_not_this_pages_or_do_not_fit_are_refused() {
    let one =
        |entry: &str| format!("{{\"token\": \"abc\", \"stamp\": \"s1\", \"marks\": [{entry}]}}");
    let refused = |body: &str| read_marks(body, "abc", "s1", 6).unwrap_err();
    assert_eq!(
        read_marks(&one(r#"{"tile": 0, "mark": "keep"}"#), "other", "s1", 6).unwrap_err(),
        "this page is out of date: reload it and mark the sheet again"
    );
    // Marks made on another set of tiles are refused: they are by place.
    assert_eq!(
        read_marks(&one(r#"{"tile": 0, "mark": "keep"}"#), "abc", "s2", 6).unwrap_err(),
        "the sheet's tiles have changed since this page was loaded: reload it and mark the sheet again"
    );
    assert_eq!(
        refused(r#"{"marks": []}"#),
        "this page is out of date: reload it and mark the sheet again"
    );
    assert!(refused("not json").starts_with("the marks aren't JSON: "));
    assert_eq!(
        refused(r#"{"token": "abc", "stamp": "s1"}"#),
        "the marks are missing"
    );
    assert_eq!(
        refused(&one(r#"{"tile": 6, "mark": "keep"}"#)),
        r#"a mark names a tile the sheet doesn't have: {"tile":6,"mark":"keep"}"#
    );
    assert!(refused(&one(r#"{"mark": "keep"}"#)).starts_with("a mark names a tile"));
    assert!(refused(&one(r#"{"tile": -1, "mark": "keep"}"#)).starts_with("a mark names a tile"));
    assert_eq!(
        refused(&one(
            r#"{"tile": 2, "mark": "keep"}, {"tile": 2, "mark": "reject"}"#
        )),
        "tile 3 is marked twice"
    );
    assert_eq!(
        refused(&one(r#"{"tile": 2, "mark": "love"}"#)),
        "unknown mark `love` on tile 3"
    );
    let long = "x".repeat(501);
    assert_eq!(
        refused(&one(&format!(
            "{{\"tile\": 2, \"mark\": \"keep\", \"note\": \"{long}\"}}"
        ))),
        "the note on tile 3 is over 500 characters"
    );
    let fits = "x".repeat(500);
    assert!(
        read_marks(
            &one(&format!(
                "{{\"tile\": 2, \"mark\": \"\", \"note\": \"{fits}\"}}"
            )),
            "abc",
            "s1",
            6
        )
        .is_ok()
    );
}

#[test]
fn the_tally_counts_each_recipes_keeps_and_rejects() {
    let sheet = sheet();
    let tile = |recipe: &str, variant: u32| Tile {
        recipe: recipe.to_owned(),
        variant,
        file: format!("v{variant:03}.png"),
    };
    let shown = [
        tile("test-turkey-sd35-large", 1),
        tile("test-turkey-klein-base", 0),
        tile("test-turkey-klein-base", 2),
        tile("test-turkey-sd35-large", 0),
        tile("test-turkey-klein-base", 1),
    ];
    let mark = |tile: usize, mark: Option<Mark>| Marked {
        tile,
        mark,
        note: String::new(),
    };
    let marks = [
        mark(0, Some(Mark::Keep)),
        mark(1, Some(Mark::Reject)),
        mark(2, Some(Mark::Keep)),
        mark(3, None),
        mark(4, Some(Mark::Keep)),
    ];
    let rows = tally(&sheet, &shown, &marks);
    assert_eq!(
        rows,
        [
            TallyRow {
                recipe: "test-turkey-klein-base".to_owned(),
                shown: 3,
                kept: 2,
                rejected: 1
            },
            TallyRow {
                recipe: "test-turkey-sd35-large".to_owned(),
                shown: 2,
                kept: 1,
                rejected: 0
            },
        ],
        "in the sheet's order of recipes; a note alone is neither"
    );
    assert_eq!(
        tally_json(&rows),
        r#"[{"recipe":"test-turkey-klein-base","shown":3,"kept":2,"rejected":1},{"recipe":"test-turkey-sd35-large","shown":2,"kept":1,"rejected":0}]"#
    );
    assert_eq!(tally_json(&[]), "[]");
}

// ---------------------------------------------------------------------------------------------
// The page
// ---------------------------------------------------------------------------------------------

#[test]
fn a_blind_sheets_page_never_names_a_recipe() {
    let sheet = sheet();
    let text = plain_page(&sheet, 6, "tok123", None);
    assert!(text.starts_with("<!doctype html>"), "a whole page");
    assert!(text.contains("<title>Model test: turkey</title>"));
    assert!(text.contains("const sheet = \"test-turkey\";"));
    assert!(text.contains("const tiles = 6;"));
    assert!(text.contains("const token = \"tok123\";"));
    assert!(text.contains("const scoreOnly = true;"));
    assert!(text.contains("const blind = true;"));
    assert!(text.contains("const done = null;"));
    assert!(text.contains("const stamp = \"0123456789abcdef\";"));
    assert!(text.contains("const groups = [];"));
    for recipe in &sheet.recipes {
        assert!(!text.contains(recipe.as_str()), "the page names {recipe}");
    }
    for word in ["klein", "sd35", "flux", "stable"] {
        assert!(
            !text.to_lowercase().contains(word),
            "the page says `{word}`"
        );
    }
    assert!(!text.contains("{{"), "every placeholder is filled");
}

#[test]
fn a_finished_sheets_page_carries_its_tally() {
    let rows = [TallyRow {
        recipe: "test-turkey-klein-base".to_owned(),
        shown: 3,
        kept: 2,
        rejected: 1,
    }];
    // While tiles wait, the tally stays off the page, so a blind sheet names nothing.
    let waiting = plain_page(&sheet(), 6, "tok", Some(&rows));
    assert!(waiting.contains("const done = null;"));
    assert!(!waiting.contains("test-turkey-klein-base"));
    let text = plain_page(&sheet(), 0, "tok", Some(&rows));
    assert!(
        text.contains(
            r#"const done = [{"recipe":"test-turkey-klein-base","shown":3,"kept":2,"rejected":1}];"#
        ),
        "the tally is the one place a recipe is named"
    );
}

#[test]
fn a_title_cannot_break_the_page() {
    let mut odd = sheet();
    odd.title = "Props <b> & \"jars\"".to_owned();
    let text = plain_page(&odd, 1, "t", None);
    assert!(text.contains("<title>Props &lt;b&gt; &amp; &quot;jars&quot;</title>"));
    assert!(text.contains("<h1>Props &lt;b&gt; &amp; &quot;jars&quot;</h1>"));
    assert_eq!(
        html("a < b > c & 'd' \"e\""),
        "a &lt; b &gt; c &amp; &#39;d&#39; &quot;e&quot;"
    );
}

#[test]
fn the_index_lists_every_sheet_and_its_state() {
    let entries = [
        IndexEntry {
            id: "test-turkey".to_owned(),
            title: "Model test: turkey".to_owned(),
            tiles: 48,
            scored: 0,
        },
        IndexEntry {
            id: "test-deer".to_owned(),
            title: "Model test: deer".to_owned(),
            tiles: 0,
            scored: 45,
        },
        IndexEntry {
            id: "props".to_owned(),
            title: "Props & pots".to_owned(),
            tiles: 0,
            scored: 0,
        },
        IndexEntry {
            id: "birds".to_owned(),
            title: "Birds".to_owned(),
            tiles: 4,
            scored: 12,
        },
    ];
    let text = index_page(&entries, "tok");
    assert!(text.contains("<a href=\"sheet/test-turkey/\">Model test: turkey</a><span class=\"n\">48 tiles</span><span class=\"todo\">to score</span>"));
    assert!(text.contains("<a href=\"sheet/test-deer/\">Model test: deer</a><span class=\"n\">45 tiles</span><span class=\"done\">scored</span>"));
    assert!(text.contains("<a href=\"sheet/props/\">Props &amp; pots</a><span class=\"n\">0 tiles</span><span class=\"none\">no variants yet</span>"));
    assert!(text.contains("<a href=\"sheet/birds/\">Birds</a><span class=\"n\">4 new, 12 scored before</span><span class=\"todo\">to score</span>"));
    assert!(text.contains("const token = \"tok\";"));
    assert!(!text.contains("{{"));
}

// ---------------------------------------------------------------------------------------------
// Rounds, stamps and recipe groups
// ---------------------------------------------------------------------------------------------

#[test]
fn variants_already_shown_on_a_sheet_are_left_out_of_its_next_round() {
    let mut open = sheet();
    open.blind = false;
    open.per_recipe = None;
    let all = tiles(&open, &both(4));
    assert_eq!(all.len(), 8);
    let seen = [
        ("test-turkey-klein-base".to_owned(), 0),
        ("test-turkey-klein-base".to_owned(), 1),
        ("test-turkey-sd35-large".to_owned(), 0),
        // A variant of some other recipe with the same number changes nothing.
        ("some-other-recipe".to_owned(), 3),
    ];
    let left: Vec<(String, u32)> = unseen(all.clone(), &seen)
        .into_iter()
        .map(|t| (t.recipe, t.variant))
        .collect();
    let expected: Vec<(String, u32)> = [
        ("test-turkey-klein-base", 2),
        ("test-turkey-klein-base", 3),
        ("test-turkey-sd35-large", 1),
        ("test-turkey-sd35-large", 2),
        ("test-turkey-sd35-large", 3),
    ]
    .iter()
    .map(|(r, n)| ((*r).to_owned(), *n))
    .collect();
    assert_eq!(left, expected, "the rest keep their order");
    assert_eq!(unseen(all.clone(), &[]), all);
}

#[test]
fn a_stamp_changes_with_the_tiles_and_their_order() {
    let sheet = sheet();
    let first = tiles(&sheet, &both(3));
    let one = stamp(&sheet, &first);
    assert_eq!(one.len(), 16);
    assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(
        one,
        stamp(&sheet, &tiles(&sheet, &both(3))),
        "the same tiles, the same stamp"
    );
    let mut fewer = first.clone();
    fewer.pop();
    assert_ne!(stamp(&sheet, &fewer), one);
    let mut swapped = first.clone();
    swapped.swap(0, 1);
    assert_ne!(stamp(&sheet, &swapped), one);
    let mut other = sheet.clone();
    other.id = "another".to_owned();
    assert_ne!(stamp(&other, &first), one);
}

#[test]
fn an_open_sheets_tiles_are_grouped_by_recipe() {
    let mut open = sheet();
    open.blind = false;
    let shown = tiles(&open, &both(3));
    let about = |recipe: &str| {
        (
            format!("brief of {recipe}"),
            vec![format!("source for {recipe}")],
        )
    };
    assert_eq!(
        groups(&shown, about),
        [
            Group {
                recipe: "test-turkey-klein-base".to_owned(),
                brief: "brief of test-turkey-klein-base".to_owned(),
                citations: vec!["source for test-turkey-klein-base".to_owned()],
                first: 0,
                count: 3,
                subjects: Vec::new(),
                code: false,
            },
            Group {
                recipe: "test-turkey-sd35-large".to_owned(),
                brief: "brief of test-turkey-sd35-large".to_owned(),
                citations: vec!["source for test-turkey-sd35-large".to_owned()],
                first: 3,
                count: 3,
                subjects: Vec::new(),
                code: false,
            },
        ]
    );
    assert_eq!(groups(&[], about), []);
}

#[test]
fn an_open_sheets_page_says_what_each_recipe_is_for_and_a_blind_one_never_does() {
    let mut open = sheet();
    open.blind = false;
    open.score_only = false;
    let said = [Group {
        recipe: "bottle".to_owned(),
        brief: "A glass bottle </script><b>".to_owned(),
        citations: vec!["Winslow, \"Mourt's Relation\"".to_owned()],
        first: 0,
        count: 2,
        subjects: Vec::new(),
        code: false,
    }];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 2,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &said,
            critics: &[],
            sounds: &[],
            styles: &[],
            colours: &[],
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(
        text.contains(concat!(
            r#"const groups = [{"recipe":"bottle","brief":"A glass bottle "#,
            "\\u003c/script>\\u003cb>",
            r#"","citations":["Winslow, \"Mourt's Relation\""],"first":0,"count":2}];"#
        )),
        "the brief can't close the page's script"
    );
    assert_eq!(text.matches("</script>").count(), 1, "only the page's own");
    assert!(text.contains("const scoreOnly = false;"));
    assert!(text.contains("const stamp = \"feedfacefeedface\";"));
    // The same groups given to a blind sheet's page are dropped.
    let blind = make(&sheet());
    assert!(blind.contains("const groups = [];"));
    assert!(!blind.contains("bottle"));
}

// ---------------------------------------------------------------------------------------------
// The events a sheet writes
// ---------------------------------------------------------------------------------------------

#[test]
fn a_shown_variant_and_the_owners_marks_are_events_a_log_reads() {
    let date = Date::parse("2026-11-11").unwrap();
    let shown = Shown {
        date,
        variant: 4,
        tile: 17,
        sheet: "test-turkey",
        round: 1,
    }
    .event();
    // A later round says which.
    let again = Shown {
        date,
        variant: 9,
        tile: 0,
        sheet: "test-turkey",
        round: 2,
    }
    .event();
    assert!(
        again.ends_with("sheet = \"test-turkey\"\nround = 2\n"),
        "{again}"
    );
    assert_eq!(
        shown,
        "[[event]]\nkind = \"shown\"\nactor = \"tool\"\ndate = \"2026-11-11\"\nvariant = 4\ntile = 17\nsheet = \"test-turkey\"\n"
    );
    let kept = OwnerMark {
        date,
        kind: OwnerKind::Selected,
        variant: 4,
        sheet: "test-turkey",
        master: None,
        seed: None,
        note: Some("best \"feet\""),
        over: None,
        subjects: &[],
    }
    .event();
    assert_eq!(
        kept,
        "[[event]]\nkind = \"selected\"\nactor = \"owner\"\ndate = \"2026-11-11\"\nvariant = 4\nsheet = \"test-turkey\"\nnote = \"best \\\"feet\\\"\"\n"
    );
    let rejected = OwnerMark {
        date,
        kind: OwnerKind::Rejected,
        variant: 5,
        sheet: "test-turkey",
        master: None,
        seed: None,
        note: None,
        over: None,
        subjects: &[],
    }
    .event();
    assert!(rejected.contains("kind = \"rejected\"\nactor = \"owner\""));
    assert!(!rejected.contains("note") && !rejected.contains("master"));
    let real = OwnerMark {
        date,
        kind: OwnerKind::Selected,
        variant: 1,
        sheet: "props",
        master: Some("bottle-1.png"),
        seed: None,
        note: None,
        over: None,
        subjects: &[],
    }
    .event();
    assert!(real.contains("\nmaster = \"bottle-1.png\"\n"));
    let noted = OwnerMark {
        date,
        kind: OwnerKind::Note,
        variant: 6,
        sheet: "test-turkey",
        master: None,
        seed: None,
        note: Some("odd tail"),
        over: None,
        subjects: &[],
    }
    .event();
    assert!(noted.contains("kind = \"note\"\nactor = \"owner\""));

    // A log holding them reads back, each kind under its own actor.
    let start = "format = 1\nasset = \"test-turkey-klein-base\"\nrecipe_hash = \"00\"\nroute = \"model\"\nsource_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"graphics\"\n\n[bible]\nname = \"b\"\nformat = 1\nhash = \"00\"\n";
    let mut log = start.to_owned();
    for event in [&shown, &kept, &rejected, &real, &noted] {
        log = append(&log, event);
    }
    let read = Log::parse(&log).unwrap();
    let who: Vec<(&str, Actor)> = read
        .events
        .iter()
        .map(|e| (e.kind.as_str(), e.actor))
        .collect();
    assert_eq!(
        who,
        [
            ("shown", Actor::Tool),
            ("selected", Actor::Owner),
            ("rejected", Actor::Owner),
            ("selected", Actor::Owner),
            ("note", Actor::Owner),
        ]
    );
    assert_eq!(read.events[0].integer("tile"), Some(17));
    assert_eq!(read.events[1].text("note"), Some("best \"feet\""));
    assert_eq!(read.events[1].text("sheet"), Some("test-turkey"));
}

// ---------------------------------------------------------------------------------------------
// The critics' results on a sheet
// ---------------------------------------------------------------------------------------------

const FAILS: &str = "fail palette.no_pure_black: 0.50% of the image is \"pure\" black";
const REPORTS: &str =
    "report palette.max_chroma: `palette.max_chroma` is pending: this image measures 0.258";

fn failed() -> Verdict {
    Verdict {
        outcome: CriticOutcome::Fail,
        findings: vec![REPORTS.to_owned(), FAILS.to_owned()],
        failed: vec!["pixel".to_owned()],
    }
}

fn reported() -> Verdict {
    Verdict {
        outcome: CriticOutcome::Report,
        findings: vec![REPORTS.to_owned()],
        failed: Vec::new(),
    }
}

#[test]
fn tiles_the_critics_failed_go_last_within_their_recipe() {
    let mut open = sheet();
    open.blind = false;
    open.per_recipe = None;
    let all = tiles(&open, &both(4));
    let is_failed = |tile: &Tile| {
        (tile.recipe == "test-turkey-klein-base" && (tile.variant == 0 || tile.variant == 2))
            || (tile.recipe == "test-turkey-sd35-large" && tile.variant == 1)
    };
    let order: Vec<(String, u32)> = failed_last(&open, all.clone(), is_failed)
        .into_iter()
        .map(|tile| (tile.recipe, tile.variant))
        .collect();
    let base = |n: u32| ("test-turkey-klein-base".to_owned(), n);
    let large = |n: u32| ("test-turkey-sd35-large".to_owned(), n);
    assert_eq!(
        order,
        [
            base(1),
            base(3),
            base(0),
            base(2),
            large(0),
            large(2),
            large(3),
            large(1)
        ],
        "each recipe's tiles stay together, the failed ones after the rest, both in number order"
    );
    // With nothing failed the order is as it was.
    assert_eq!(failed_last(&open, all.clone(), |_| false), all);
    // A blind sheet's order says nothing, so it is never changed.
    let blind = sheet();
    let shuffled = tiles(&blind, &both(3));
    assert_eq!(failed_last(&blind, shuffled.clone(), is_failed), shuffled);
}

#[test]
fn an_open_sheets_page_says_what_the_critics_made_of_each_tile() {
    let mut open = sheet();
    open.blind = false;
    let critics = [Some(reported()), None, Some(failed())];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 3,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &[],
            critics: &critics,
            sounds: &[],
            styles: &[],
            colours: &[],
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(
        text.contains(concat!(
            r#"const critics = [{"outcome":"report","findings":["report palette.max_chroma: `palette.max_chroma` is pending: this image measures 0.258"]},"#,
            r#"null,"#,
            r#"{"outcome":"fail","findings":["report palette.max_chroma: `palette.max_chroma` is pending: this image measures 0.258","fail palette.no_pure_black: 0.50% of the image is \"pure\" black"]}];"#
        )),
        "{text}"
    );
    // A blind sheet's page is given the same and shows none of it.
    let blind = make(&sheet());
    assert!(blind.contains("const critics = [];"));
    assert!(!blind.contains("no_pure_black") && !blind.contains("max_chroma"));
}

#[test]
fn a_finding_cannot_break_the_page() {
    let mut open = sheet();
    open.blind = false;
    let critics = [Some(Verdict {
        outcome: CriticOutcome::Report,
        findings: vec!["report x: </script><b>".to_owned()],
        failed: Vec::new(),
    })];
    let text = page(&Page {
        sheet: &open,
        tiles: 1,
        token: "tok",
        stamp: "feedfacefeedface",
        groups: &[],
        critics: &critics,
        sounds: &[],
        styles: &[],
        colours: &[],
        subjects: &[],
        tally: None,
    });
    assert_eq!(text.matches("</script>").count(), 1, "only the page's own");
    // Each `<` is written as its character code, as the groups' are.
    let escaped = format!("report x: {0}u003c/script>{0}u003cb>", '\\');
    assert!(text.contains(&escaped), "{text}");
}

#[test]
fn a_keep_over_the_critics_says_which_and_what_it_overrode() {
    let date = Date::parse("2026-11-11").unwrap();
    let verdict = failed();
    let rescued = OwnerMark {
        date,
        kind: OwnerKind::Selected,
        variant: 2,
        sheet: "props",
        master: Some("bottle-2.png"),
        seed: None,
        note: None,
        over: Some(&verdict),
        subjects: &[],
    }
    .event();
    assert!(
        rescued.ends_with(
            "master = \"bottle-2.png\"\nover_critics = [\"pixel\"]\noverrode = [\"fail palette.no_pure_black: 0.50% of the image is \\\"pure\\\" black\"]\n"
        ),
        "{rescued}"
    );
    let start = "format = 1\nasset = \"bottle\"\nrecipe_hash = \"00\"\nroute = \"model\"\nsource_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"graphics\"\n\n[bible]\nname = \"b\"\nformat = 1\nhash = \"00\"\n";
    let read = Log::parse(&append(start, &rescued)).unwrap();
    assert_eq!(read.events[0].texts("over_critics"), Some(vec!["pixel"]));
    assert_eq!(read.events[0].texts("overrode"), Some(vec![FAILS]));

    // A verdict that didn't fail is nothing to override, and neither is a reject.
    let report = reported();
    let plain = OwnerMark {
        date,
        kind: OwnerKind::Selected,
        variant: 3,
        sheet: "props",
        master: Some("bottle-3.png"),
        seed: None,
        note: None,
        over: Some(&report),
        subjects: &[],
    }
    .event();
    assert!(!plain.contains("over"), "{plain}");
    let rejected = OwnerMark {
        date,
        kind: OwnerKind::Rejected,
        variant: 2,
        sheet: "props",
        master: None,
        seed: None,
        note: None,
        over: Some(&verdict),
        subjects: &[],
    }
    .event();
    assert!(!rejected.contains("over"), "{rejected}");
}

#[test]
fn an_open_sheets_page_says_in_plain_sight_when_a_tile_is_nearly_a_master() {
    // `DECISIONS.md`, 2026-11-11, "Track G, M15 the near-duplicate check": a tile nearly the same
    // as a kept master says so, with the master's name, before the owner decides.
    let mut open = sheet();
    open.blind = false;
    let twin = "report near_duplicate: nearly the same as `deer-1.png`: similarity 0.981, at or above 0.950, a starting line that is the builder's guess";
    let critics = [Some(Verdict {
        outcome: CriticOutcome::Report,
        findings: vec![twin.to_owned()],
        failed: Vec::new(),
    })];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 1,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &[],
            critics: &critics,
            sounds: &[],
            styles: &[],
            colours: &[],
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(text.contains("nearly the same as `deer-1.png`"));
    // The page's script pulls that line out of the folded list and shows it on the tile.
    assert!(text.contains("const TWIN = \"report near_duplicate: \";"));
    assert!(text.contains("note.className = \"twin\";"));
    // A blind sheet says nothing of it.
    assert!(!make(&sheet()).contains("deer-1.png"));
}

// ---------------------------------------------------------------------------------------------
// Subject rules on a sheet
// ---------------------------------------------------------------------------------------------

fn people() -> Subject {
    Subject {
        rule: "subjects.plimoth-avoid-list".to_owned(),
        source: "Plimoth Patuxet, Historic Patuxet: https://plimoth.org/explore/historic-patuxet"
            .to_owned(),
        rationale: "Plimoth Patuxet's guidance </script>".to_owned(),
        why: "its class is `person`".to_owned(),
    }
}

#[test]
fn a_sheets_page_shows_the_sources_of_the_subject_rules_its_recipes_touch() {
    // `DECISIONS.md`, 2026-11-10, Q33: the rule's cited sources are shown beside the tiles.
    let mut open = sheet();
    open.blind = false;
    let said = [Group {
        recipe: "wampanoag-man".to_owned(),
        brief: "A man.".to_owned(),
        citations: Vec::new(),
        first: 0,
        count: 2,
        subjects: vec![people()],
        code: false,
    }];
    let all = [people()];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 2,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &said,
            critics: &[],
            sounds: &[],
            styles: &[],
            colours: &[],
            subjects: &all,
            tally: None,
        })
    };
    let text = make(&open);
    // The group carries its rules, and nothing in them can close the page's script.
    assert!(text.contains("\"subjects\":[{\"rule\":\"subjects.plimoth-avoid-list\",\"source\":\"Plimoth Patuxet, Historic Patuxet: https://plimoth.org/explore/historic-patuxet\""));
    assert!(text.contains("\"why\":\"its class is `person`\""));
    assert_eq!(text.matches("</script>").count(), 1, "only the page's own");
    // A blind sheet drops its groups, so it shows the rules once for the whole sheet, with
    // their sources and without saying which recipe touched them or why.
    let blind = make(&sheet());
    assert!(blind.contains("const groups = [];"));
    assert!(blind.contains("https://plimoth.org/explore/historic-patuxet"));
    assert!(!blind.contains("wampanoag-man"));
    assert!(!blind.contains("its class is"));
    // A sheet with no such rules says nothing.
    let none = page(&Page {
        sheet: &open,
        tiles: 2,
        token: "tok",
        stamp: "feedfacefeedface",
        groups: &[],
        critics: &[],
        sounds: &[],
        styles: &[],
        colours: &[],
        subjects: &[],
        tally: None,
    });
    assert!(none.contains("const subjects = [];"));
}

#[test]
fn a_keep_records_the_subject_rules_that_were_shown() {
    let date = Date::parse("2026-11-11").unwrap();
    let shown = [
        "subjects.plimoth-avoid-list".to_owned(),
        "subjects.wampanoag-needs-a-source".to_owned(),
    ];
    let kept = OwnerMark {
        date,
        kind: OwnerKind::Selected,
        variant: 2,
        sheet: "people",
        master: Some("wampanoag-man-1.png"),
        seed: None,
        note: None,
        over: None,
        subjects: &shown,
    }
    .event();
    assert!(
        kept.ends_with("master = \"wampanoag-man-1.png\"\nsubjects = [\"subjects.plimoth-avoid-list\", \"subjects.wampanoag-needs-a-source\"]\n"),
        "{kept}"
    );
    let start = "format = 1\nasset = \"wampanoag-man\"\nrecipe_hash = \"00\"\nroute = \"model\"\nsource_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"graphics\"\n\n[bible]\nname = \"b\"\nformat = 1\nhash = \"00\"\n";
    let read = Log::parse(&append(start, &kept)).unwrap();
    assert_eq!(
        read.events[0].texts("subjects"),
        Some(vec![
            "subjects.plimoth-avoid-list",
            "subjects.wampanoag-needs-a-source"
        ])
    );
    // A reject and a note record them too: the rules were in front of the owner either way.
    let rejected = OwnerMark {
        date,
        kind: OwnerKind::Rejected,
        variant: 3,
        sheet: "people",
        master: None,
        seed: None,
        note: None,
        over: None,
        subjects: &shown,
    }
    .event();
    assert!(rejected.contains("subjects = ["), "{rejected}");
}

// ---------------------------------------------------------------------------------------------
// Sounds on a sheet (`DECISIONS.md`, 2026-11-11, "Track G, M15 sound on the contact sheet")
// ---------------------------------------------------------------------------------------------

#[test]
fn a_page_is_told_which_tiles_are_sounds_with_their_length_and_loudness() {
    use engine_agent::sheet::SoundTile;
    let mut open = sheet();
    open.blind = false;
    let sounds = [
        None,
        Some(SoundTile {
            seconds: Some(1.5),
            loudness: Some(-18.25),
        }),
        // A sound the level critic found nothing to measure in.
        Some(SoundTile {
            seconds: Some(2.0),
            loudness: None,
        }),
    ];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 3,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &[],
            critics: &[],
            sounds: &sounds,
            styles: &[],
            colours: &[],
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(
        text.contains(
            "const sounds = [null,{\"seconds\":1.5,\"loudness\":-18.25},{\"seconds\":2,\"loudness\":null}];"
        ),
        "the page's script is given each tile's sound"
    );
    // A sound is fetched from `sound/<n>` beside the page, and the page has the switch that
    // plays every sound at one loudness.
    assert!(text.contains("\"sound/\" + i"));
    assert!(text.contains("id=\"match\""));
    assert!(text.contains("Match loudness"));
    // The switch starts hidden and is shown only when a tile is a sound. Its own style gives
    // it a display, which would show it on every sheet unless hidden is said to win (seen on a
    // real sheet of pictures, 2026-11-11).
    assert!(text.contains("id=\"matchbox\" hidden"));
    assert!(text.contains(".match[hidden] { display: none; }"));
    // A blind sheet's page is told too: it must play them, and the switch needs the figures.
    let blind = make(&sheet());
    assert!(blind.contains("const sounds = [null,{\"seconds\":1.5,\"loudness\":-18.25},"));
    // A sheet of pictures has none.
    assert!(plain_page(&sheet(), 6, "tok", None).contains("const sounds = [];"));
}

#[test]
fn a_code_recipes_group_says_a_keep_chooses_its_seed() {
    // `DECISIONS.md`, 2026-11-11, "Track G, M15 code-drawn assets, and what comes next": a keep
    // of a code render is a score-only choice of seed.
    let mut open = sheet();
    open.blind = false;
    let said = [Group {
        recipe: "lamp".to_owned(),
        brief: "A lamp.".to_owned(),
        citations: Vec::new(),
        first: 0,
        count: 2,
        subjects: Vec::new(),
        code: true,
    }];
    let text = page(&Page {
        sheet: &open,
        tiles: 2,
        token: "tok",
        stamp: "feedfacefeedface",
        groups: &said,
        critics: &[],
        sounds: &[],
        styles: &[],
        colours: &[],
        subjects: &[],
        tally: None,
    });
    assert!(
        text.contains("\"count\":2,\"code\":true"),
        "the group says it is drawn in code"
    );
    assert!(text.contains("Drawn in code: a keep chooses this render's seed for the recipe. Nothing is copied to the masters."));
    // A model recipe's group reads as it always has.
    let plain = Group {
        code: false,
        ..said[0].clone()
    };
    let text = page(&Page {
        sheet: &open,
        tiles: 2,
        token: "tok",
        stamp: "feedfacefeedface",
        groups: &[plain],
        critics: &[],
        sounds: &[],
        styles: &[],
        colours: &[],
        subjects: &[],
        tally: None,
    });
    assert!(!text.contains("\"code\":"));
}

#[test]
fn a_tile_shows_its_style_score_except_on_a_blind_sheet() {
    use engine_agent::sheet::StyleTile;
    // The style critic is report-only (`DECISIONS.md`, 2026-11-10, Q23 B): its score is shown,
    // and fails nothing.
    let mut open = sheet();
    open.blind = false;
    let styles = [
        Some(StyleTile {
            score: 0.875,
            nearest: "deer-v000.png".to_owned(),
        }),
        None,
    ];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 2,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &[],
            critics: &[],
            sounds: &[],
            styles: &styles,
            colours: &[],
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(
        text.contains("const styles = [{\"score\":0.875,\"nearest\":\"deer-v000.png\"},null];"),
        "the page's script is given each tile's score"
    );
    assert!(text.contains("\"Style \" + "), "and draws it");
    // A blind sheet shows nothing that could steer the scoring.
    assert!(make(&sheet()).contains("const styles = [];"));
}

// ---------------------------------------------------------------------------------------------
// A colour target ranks a recipe's tiles (`DECISIONS.md`, 2026-11-15, "Track G, M15: a colour
// target on a recipe, and contact sheets ranked by it", and "Track G, M15's colour target: the
// details")
// ---------------------------------------------------------------------------------------------

/// The klein-base recipe's colour scores: variant 1 and 3 tie best, 0 is worse, 2 unscored.
fn scores() -> Vec<(String, Vec<(u32, f64)>)> {
    vec![(
        "test-turkey-klein-base".to_owned(),
        vec![(0, 0.2), (1, 0.9), (3, 0.9)],
    )]
}

fn order(tiles: Vec<Tile>) -> Vec<(String, u32)> {
    tiles
        .into_iter()
        .map(|tile| (tile.recipe, tile.variant))
        .collect()
}

#[test]
fn a_colour_target_ranks_its_recipes_tiles_best_first() {
    let mut open = sheet();
    open.blind = false;
    open.per_recipe = None;
    let base = |n: u32| ("test-turkey-klein-base".to_owned(), n);
    let large = |n: u32| ("test-turkey-sd35-large".to_owned(), n);
    // Best first, ties by variant number, the unscored last; a recipe with no target keeps its
    // number order.
    let ranked_tiles = ranked(&open, &both(4), &[], &scores());
    assert_eq!(
        order(ranked_tiles.clone()),
        [
            base(1),
            base(3),
            base(0),
            base(2),
            large(0),
            large(1),
            large(2),
            large(3)
        ]
    );
    // Failed tiles still go last, each half keeping the ranking.
    let failed = failed_last(&open, ranked_tiles, |tile| {
        tile.recipe == "test-turkey-klein-base" && tile.variant == 1
    });
    assert_eq!(
        order(failed)[..4],
        [base(3), base(0), base(2), base(1)],
        "the unscored tile stays last of its half"
    );
    // With a cap, the best-scoring tiles are the ones shown.
    open.per_recipe = Some(2);
    assert_eq!(
        order(ranked(&open, &both(4), &[], &scores())),
        [base(1), base(3), large(0), large(1)]
    );
    // What a sheet has shown is left out before choosing.
    let seen = [("test-turkey-klein-base".to_owned(), 1)];
    assert_eq!(
        order(ranked(&open, &both(4), &seen, &scores())),
        [base(3), base(0), large(0), large(1)]
    );
    // With no scores, it is the sheet's waiting tiles as they always were.
    assert_eq!(
        ranked(&open, &both(4), &seen, &[]),
        waiting(&open, &both(4), &seen)
    );
    // A blind sheet shows no ranking: its order says nothing.
    let blind = sheet();
    assert_eq!(
        ranked(&blind, &both(4), &[], &scores()),
        waiting(&blind, &both(4), &[])
    );
}

#[test]
fn an_open_sheets_page_shows_each_tiles_colour_and_a_blind_one_never_does() {
    let mut open = sheet();
    open.blind = false;
    let colours = [
        Some(ColourTile {
            share: 0.72,
            target: 0.6,
            avoided: Some(0.03),
        }),
        None,
        Some(ColourTile {
            share: 0.5,
            target: 0.6,
            avoided: None,
        }),
        Some(ColourTile {
            share: f64::NAN,
            target: 0.6,
            avoided: None,
        }),
    ];
    let make = |sheet: &Sheet| {
        page(&Page {
            sheet,
            tiles: 4,
            token: "tok",
            stamp: "feedfacefeedface",
            groups: &[],
            critics: &[],
            sounds: &[],
            styles: &[],
            colours: &colours,
            subjects: &[],
            tally: None,
        })
    };
    let text = make(&open);
    assert!(
        text.contains(concat!(
            r#"const colours = [{"share":0.72,"target":0.6,"avoided":0.03},"#,
            r#"null,{"share":0.5,"target":0.6,"avoided":null},null];"#
        )),
        "{text}"
    );
    // The tile reads like "Colour 72% (target 60%) · avoid 3%".
    assert!(
        text.contains("\"Colour \" + percent(colour.share)"),
        "{text}"
    );
    assert!(text.contains("\" (target \" + percent(colour.target) + \")\""));
    assert!(text.contains("\" · avoid \" + percent(colour.avoided)"));
    let blind = make(&sheet());
    assert!(blind.contains("const colours = [];"), "{blind}");
    assert!(!blind.contains("0.72"));
}
