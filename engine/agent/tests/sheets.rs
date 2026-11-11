//! M15 wave 2, the contact sheet's logic (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the
//! asset pipeline", Q31 and Q32, and "Track G, M15 the model test's contact sheet, and the cut-out
//! choice put off"). No files and no network here: xtask's server does those.

use engine_agent::bible::Date;
use engine_agent::provenance::{Actor, Log, OwnerKind, OwnerMark, Shown, append};
use engine_agent::sheet::{
    IndexEntry, Mark, Marked, Sheet, TallyRow, Tile, html, index_page, page, read_marks, tally,
    tally_json, tiles,
};

const SHEET: &str = "format = 1\nid = \"test-turkey\"\ntitle = \"Model test: turkey\"\nblind = true\nscore_only = true\nper_recipe = 3\nrecipes = [\n  \"test-turkey-klein-base\",\n  \"test-turkey-sd35-large\",\n]\n";

fn sheet() -> Sheet {
    match Sheet::parse(SHEET) {
        Ok(sheet) => sheet,
        Err(error) => panic!("{error}"),
    }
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
    let body = r#"{"token": "abc", "marks": [
        {"tile": 4, "mark": "reject", "note": "  feet are wrong  "},
        {"tile": 0, "mark": "keep", "note": ""},
        {"tile": 2, "mark": "", "note": "odd tail"},
        {"tile": 3, "mark": "", "note": "   "},
        {"tile": 1, "mark": "keep"}
    ]}"#;
    assert_eq!(
        read_marks(body, "abc", 6),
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
        read_marks(r#"{"token": "abc", "marks": []}"#, "abc", 6),
        Ok(vec![])
    );
}

#[test]
fn marks_that_are_not_this_pages_or_do_not_fit_are_refused() {
    let one = |entry: &str| format!("{{\"token\": \"abc\", \"marks\": [{entry}]}}");
    let refused = |body: &str| read_marks(body, "abc", 6).unwrap_err();
    assert_eq!(
        read_marks(&one(r#"{"tile": 0, "mark": "keep"}"#), "other", 6).unwrap_err(),
        "this page is out of date: reload it and mark the sheet again"
    );
    assert_eq!(
        refused(r#"{"marks": []}"#),
        "this page is out of date: reload it and mark the sheet again"
    );
    assert!(refused("not json").starts_with("the marks aren't JSON: "));
    assert_eq!(refused(r#"{"token": "abc"}"#), "the marks are missing");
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
    let text = page(&sheet, 6, "tok123", None);
    assert!(text.starts_with("<!doctype html>"), "a whole page");
    assert!(text.contains("<title>Model test: turkey</title>"));
    assert!(text.contains("const sheet = \"test-turkey\";"));
    assert!(text.contains("const tiles = 6;"));
    assert!(text.contains("const token = \"tok123\";"));
    assert!(text.contains("const scoreOnly = true;"));
    assert!(text.contains("const blind = true;"));
    assert!(text.contains("const done = null;"));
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
    let text = page(&sheet(), 6, "tok", Some(&rows));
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
    let text = page(&odd, 1, "t", None);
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
            finished: false,
        },
        IndexEntry {
            id: "test-deer".to_owned(),
            title: "Model test: deer".to_owned(),
            tiles: 45,
            finished: true,
        },
        IndexEntry {
            id: "props".to_owned(),
            title: "Props & pots".to_owned(),
            tiles: 0,
            finished: false,
        },
    ];
    let text = index_page(&entries, "tok");
    assert!(text.contains("<a href=\"sheet/test-turkey/\">Model test: turkey</a><span class=\"n\">48 tiles</span><span class=\"todo\">to score</span>"));
    assert!(text.contains("<a href=\"sheet/test-deer/\">Model test: deer</a><span class=\"n\">45 tiles</span><span class=\"done\">scored</span>"));
    assert!(text.contains("<a href=\"sheet/props/\">Props &amp; pots</a><span class=\"n\">0 tiles</span><span class=\"none\">no variants yet</span>"));
    assert!(text.contains("const token = \"tok\";"));
    assert!(!text.contains("{{"));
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
    }
    .event();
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
        note: Some("best \"feet\""),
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
        note: None,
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
        note: None,
    }
    .event();
    assert!(real.contains("\nmaster = \"bottle-1.png\"\n"));
    let noted = OwnerMark {
        date,
        kind: OwnerKind::Note,
        variant: 6,
        sheet: "test-turkey",
        master: None,
        note: Some("odd tail"),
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
